//! Timing params are static: the params that place a `media_in` or `clip` in time take literals
//! and values known before the first frame. A timing param may read a prop of its template; then
//! each clip placing the template binds that prop to such a value.

use std::collections::{BTreeMap, BTreeSet};

use super::{CompositionTemplate, Scene};
use crate::{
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
    compositions: &BTreeMap<String, CompositionTemplate>,
) -> Vec<LumenError> {
    let scenes = std::iter::once((None, root)).chain(
        compositions
            .iter()
            .map(|(name, template)| (Some(name.as_str()), &template.scene)),
    );
    let scenes = scenes
        .map(|(template, scene)| {
            let mut nodes = scene.graph.nodes.values().collect::<Vec<_>>();
            NodeKind::sort_by_id(&mut nodes);
            (template, nodes)
        })
        .collect::<Vec<_>>();
    let mut errors = Vec::new();
    // The props of each template that its timing params read.
    let mut timing_props: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (template, nodes) in &scenes {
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
        for (template, nodes) in &scenes {
            let Some(template) = template else {
                continue;
            };
            for (_, _, expression) in timing_bindings(nodes, &timing_props) {
                for prop in props_read(expression) {
                    grew |= timing_props.entry(template).or_default().insert(prop);
                }
            }
        }
        if !grew {
            break;
        }
    }
    for (template, nodes) in &scenes {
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
    GraphValidationError::NotStaticTiming { at, details }.into()
}
