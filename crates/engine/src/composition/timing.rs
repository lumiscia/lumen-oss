//! Timing params are static: the params that place a `media_in`, a `clip` or an audio clip of a
//! composition in time take literals and values known before the first frame. A timing param may
//! read a prop of its template; then each clip and audio clip placing the template binds that
//! prop to such a value.

use std::collections::{BTreeMap, BTreeSet};

use super::{CompositionTemplate, Scene};
use crate::{
    audio::{AudioContent, AudioTimeline, CompositionAudio},
    error::{At, GraphValidationError, LumenError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionValue, functions::visit},
    json::timing::frame_dependent_read,
    node::{
        ClipPropValue, Deferred, Node, NodeKind, PropertyEval, PropertyRead,
        compositing::clip::{Clip, unknown_length},
        playback::{PlaybackEnd, PlaybackEndDelegate, needs_length},
        source::media_in::MediaIn,
    },
};

/// An error for each timing param, and each clip prop feeding one, that isn't static, and for
/// each clip that reverses or loops content of unknown length.
pub(super) fn timing_problems(
    root: &Scene,
    root_audio: Option<&AudioTimeline>,
    compositions: &BTreeMap<String, CompositionTemplate>,
) -> Vec<LumenError> {
    let scenes = std::iter::once((None, root, root_audio)).chain(compositions.iter().map(
        |(name, template)| {
            (
                Some(name.as_str()),
                &template.scene,
                template.audio.as_ref(),
            )
        },
    ));
    let scenes = scenes
        .map(|(template, scene, audio)| {
            let mut nodes = scene.graph.nodes.values().collect::<Vec<_>>();
            NodeKind::sort_by_id(&mut nodes);
            (template, nodes, placements(audio))
        })
        .collect::<Vec<_>>();
    let mut errors = Vec::new();
    // The props of each template that its timing params read.
    let mut timing_props: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (template, nodes, placements) in &scenes {
        for (index, _, placement) in placements {
            for (key, value) in placement.timing() {
                let Some(Deferred::Expr(expression)) = value else {
                    continue;
                };
                if let Some(read) = dynamic_read(expression) {
                    errors.push(not_static_audio(
                        *template,
                        format!("/audio/clips/{index}/{key}"),
                        format!(
                            "timing params take literals and values known before the first frame, and `={}` {read}",
                            expression.source
                        ),
                    ));
                } else if let Some(template) = template {
                    timing_props
                        .entry(template)
                        .or_default()
                        .extend(props_read(expression));
                }
            }
        }
        for node in nodes {
            for &param in timing_params(node) {
                let Some(PropertyRead::Expr(expression)) = node.get_property(param) else {
                    continue;
                };
                if let Some(read) = dynamic_read(expression) {
                    errors.push(not_static(
                        At::param(node.id(), param).in_template(*template),
                        format!(
                            "timing params take literals and values known before the first frame, and `={}` {read}",
                            expression.source
                        ),
                    ));
                } else if let Some(template) = template {
                    timing_props
                        .entry(template)
                        .or_default()
                        .extend(props_read(expression));
                }
            }
        }
    }
    // A clip prop bound to a read of its own template's prop passes the timing on to that prop.
    loop {
        let mut grew = false;
        for (template, nodes, placements) in &scenes {
            let Some(template) = template else {
                continue;
            };
            let expressions = (timing_bindings(nodes, &timing_props).into_iter())
                .map(|(_, _, expression)| expression)
                .chain(
                    audio_timing_bindings(placements, &timing_props)
                        .into_iter()
                        .map(|(_, _, _, expression)| expression),
                )
                .collect::<Vec<_>>();
            for expression in expressions {
                for prop in props_read(expression) {
                    grew |= timing_props.entry(template).or_default().insert(prop);
                }
            }
        }
        if !grew {
            break;
        }
    }
    for (template, nodes, placements) in &scenes {
        for (index, placement, prop, expression) in audio_timing_bindings(placements, &timing_props)
        {
            if let Some(read) = dynamic_read(expression) {
                errors.push(not_static_audio(
                    *template,
                    format!("/audio/clips/{index}/props/{}", crate::diagnostic::escape(prop)),
                    format!(
                        "prop `{prop}` of `{}` sets its timing, so it is bound to a value known before the first frame, and `={}` {read}",
                        placement.composition, expression.source
                    ),
                ));
            }
        }
        for (clip, prop, expression) in timing_bindings(nodes, &timing_props) {
            if let Some(read) = dynamic_read(expression) {
                let placed = clip.template_name().unwrap_or_default();
                errors.push(not_static(
                    At::param(clip.id, format!("props.{prop}")).in_template(*template),
                    format!(
                        "prop `{prop}` of `{placed}` sets its timing, so it is bound to a value known before the first frame, and `={}` {read}",
                        expression.source
                    ),
                ));
            }
        }
        for clip in nodes.iter().filter_map(|node| as_clip(node)) {
            let on_end = match clip.params.on_end {
                PlaybackEndDelegate::Hide => PlaybackEnd::Hide,
                PlaybackEndDelegate::Hold => PlaybackEnd::Hold,
                PlaybackEndDelegate::Loop => PlaybackEnd::Loop,
                PlaybackEndDelegate::PingPong => PlaybackEnd::PingPong,
            };
            let reverse = matches!(clip.params.reverse, Deferred::Value(true));
            let Some(param) = needs_length(reverse, on_end) else {
                continue;
            };
            let has_length = clip.params.range_end_frame.is_some()
                || clip.template_name().is_some_and(|name| {
                    compositions
                        .get(name)
                        .is_none_or(|played| played.has_duration)
                });
            if !has_length {
                errors.push(
                    GraphValidationError::UnknownLength {
                        at: At::param(clip.id, param).in_template(*template),
                        field: "".into(),
                        details: unknown_length(clip.template_name().is_some()),
                    }
                    .into(),
                );
            }
        }
    }
    errors
}

fn timing_params(node: &NodeKind) -> &'static [&'static str] {
    match node {
        NodeKind::MediaIn(_) => MediaIn::TIMING_PARAMS,
        NodeKind::Clip(_) => Clip::TIMING_PARAMS,
        _ => &[],
    }
}

fn as_clip(node: &NodeKind) -> Option<&Clip> {
    match node {
        NodeKind::Clip(clip) => Some(clip),
        _ => None,
    }
}

/// The clips among `nodes` that bind a prop the template they place reads in its timing to an
/// expression, with the prop and the expression.
fn timing_bindings<'a>(
    nodes: &[&'a NodeKind],
    timing_props: &BTreeMap<&str, BTreeSet<String>>,
) -> Vec<(&'a Clip, &'a str, &'a Expression)> {
    let mut bindings = Vec::new();
    for clip in nodes.iter().filter_map(|node| as_clip(node)) {
        let Some(props) = clip.template_name().and_then(|name| timing_props.get(name)) else {
            continue;
        };
        for (prop, value) in &clip.props().0 {
            if let ClipPropValue::Expr(expression) = value
                && props.contains(prop.as_str())
            {
                bindings.push((clip, prop.as_str(), expression));
            }
        }
    }
    bindings
}

/// The clips of `audio` that place a composition, with their index and id.
fn placements(audio: Option<&AudioTimeline>) -> Vec<(usize, &str, &CompositionAudio)> {
    (audio
        .into_iter()
        .flat_map(|audio| audio.clips.iter().enumerate()))
    .filter_map(|(index, clip)| match &clip.content {
        AudioContent::Composition(placement) => Some((index, clip.id.as_str(), placement)),
        AudioContent::Media(_) => None,
    })
    .collect()
}

/// The audio clips among `placements` that bind a prop the template they place reads in its
/// timing to an expression, with the clip's index, the prop and the expression.
fn audio_timing_bindings<'a>(
    placements: &[(usize, &'a str, &'a CompositionAudio)],
    timing_props: &BTreeMap<&str, BTreeSet<String>>,
) -> Vec<(usize, &'a CompositionAudio, &'a str, &'a Expression)> {
    let mut bindings = Vec::new();
    for &(index, _, placement) in placements {
        let Some(props) = timing_props.get(placement.composition.as_str()) else {
            continue;
        };
        for (prop, value) in &placement.props.0 {
            if let ClipPropValue::Expr(expression) = value
                && props.contains(prop.as_str())
            {
                bindings.push((index, placement, prop.as_str(), expression));
            }
        }
    }
    bindings
}

fn not_static_audio(template: Option<&str>, field: String, details: String) -> LumenError {
    GraphValidationError::NotStaticTiming {
        at: At::default().in_template(template),
        field: field.into(),
        details,
    }
    .into()
}

/// What `expression` reads that has no value until a frame is evaluated.
fn dynamic_read(expression: &Expression) -> Option<String> {
    let mut read = None;
    visit(expression.ast(), &mut |part| {
        if read.is_none() {
            read = frame_dependent_read(part);
        }
    });
    read
}

/// The props `expression` reads by name.
fn props_read(expression: &Expression) -> Vec<String> {
    let mut names = Vec::new();
    visit(expression.ast(), &mut |part| {
        if let ExprNode::Builtin(BuiltinFn::Prop, args) = part
            && let [ExprNode::Literal(ExpressionValue::String(name))] = args.as_slice()
        {
            names.push(name.to_string());
        }
    });
    names
}

fn not_static(at: At, details: String) -> LumenError {
    GraphValidationError::NotStaticTiming {
        at,
        field: "".into(),
        details,
    }
    .into()
}
