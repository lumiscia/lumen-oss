//! Timing params are static: the params that place a `media_in`, a `clip` or an audio clip of a
//! composition in time take literals and values known before the first frame. A timing param may
//! read a prop of its template; then each clip and audio clip placing the template binds that
//! prop to such a value.

use std::collections::{BTreeMap, BTreeSet};

use super::CompositionBuilder;
use crate::{
    audio::AudioContent,
    error::{At, GraphValidationError, LumenError},
    expr::{BuiltinFn, ExprNode, Expression, ExpressionValue, functions::visit},
    json::timing::frame_dependent_read,
    node::{
        ClipPropValue, ClipProps, Deferred, Node, NodeId, NodeKind, PropertyEval, PropertyRead,
        compositing::clip::{Clip, unknown_length},
        playback::{PlaybackEnd, PlaybackEndDelegate, needs_length},
        source::media_in::MediaIn,
    },
};

impl CompositionBuilder {
    /// An error for each timing param, and each clip prop feeding one, that isn't static, and for
    /// each clip that reverses or loops content of unknown length.
    pub(super) fn timing_problems<'a>(&'a self) -> Vec<LumenError> {
        let mut errors = Vec::new();
        let mut timing_props: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut scenes_with_bindings = Vec::new();
        for part in self.scenes() {
            let template = part.name();
            let mut nodes = part.scene.graph.nodes.values().collect::<Vec<_>>();
            NodeKind::sort_by_id(&mut nodes);
            let mut bindings = Vec::new();
            let mut check = |at: Location, key: &str, expression: &'a Expression| {
                if let Some(read) = dynamic_read(expression) {
                    errors.push(at.error(template, key, None, format!(
                    "timing params take literals and values known before the first frame, and `={}` {read}",
                    expression.source
                )));
                } else if let Some(template) = template {
                    timing_props
                        .entry(template)
                        .or_default()
                        .extend(props_read(expression));
                }
            };
            if let Some(audio) = part.audio {
                for (index, clip) in audio.clips.iter().enumerate() {
                    let AudioContent::Composition(placement) = &clip.content else {
                        continue;
                    };
                    let at = Location::Audio(index);
                    for (key, value) in placement.timing() {
                        if let Some(Deferred::Expr(expression)) = value {
                            check(at, key, expression);
                        }
                    }
                    bindings.extend(at.bindings(&placement.composition, &placement.props));
                }
            }
            for &node in &nodes {
                let at = Location::Node(node.id());
                for &param in timing_params(node) {
                    if let Some(PropertyRead::Expr(expression)) = node.get_property(param) {
                        check(at, param, expression);
                    }
                }
                if let NodeKind::Clip(clip) = node
                    && let Some(name) = clip.template_name()
                {
                    bindings.extend(at.bindings(name, clip.props()));
                }
            }
            scenes_with_bindings.push((template, nodes, bindings));
        }

        // A template can forward a timing prop through either kind of placement.
        loop {
            let mut grew = false;
            for (template, _, bindings) in &scenes_with_bindings {
                let Some(template) = template else { continue };
                for binding in bindings {
                    if binding.sets_timing(&timing_props) {
                        for prop in props_read(binding.expression) {
                            grew |= timing_props.entry(template).or_default().insert(prop);
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
        for (template, nodes, bindings) in scenes_with_bindings {
            for binding in bindings {
                if binding.sets_timing(&timing_props)
                    && let Some(read) = dynamic_read(binding.expression)
                {
                    let Binding {
                        at,
                        target,
                        prop,
                        expression,
                    } = binding;
                    errors.push(at.error(template, "props", Some(prop), format!(
                    "prop `{prop}` of `{target}` sets its timing, so it is bound to a value known before the first frame, and `={}` {read}",
                    expression.source
                )));
                }
            }
            for node in nodes {
                let NodeKind::Clip(clip) = node else { continue };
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
                        (self.compositions.get(name)).is_none_or(|played| played.has_duration)
                    });
                if !has_length {
                    errors.push(
                        GraphValidationError::UnknownLength {
                            at: At::param(clip.id, param).in_template(template),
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
}

fn timing_params(node: &NodeKind) -> &'static [&'static str] {
    match node {
        NodeKind::MediaIn(_) => MediaIn::TIMING_PARAMS,
        NodeKind::Clip(_) => Clip::TIMING_PARAMS,
        _ => &[],
    }
}

#[derive(Clone, Copy)]
enum Location {
    Node(NodeId),
    Audio(usize),
}

struct Binding<'a> {
    at: Location,
    target: &'a str,
    prop: &'a str,
    expression: &'a Expression,
}

impl Binding<'_> {
    fn sets_timing(&self, timing_props: &BTreeMap<&str, BTreeSet<&str>>) -> bool {
        timing_props
            .get(self.target)
            .is_some_and(|props| props.contains(self.prop))
    }
}

impl Location {
    fn bindings<'a>(
        self,
        target: &'a str,
        props: &'a ClipProps,
    ) -> impl Iterator<Item = Binding<'a>> {
        props.0.iter().filter_map(move |(prop, value)| match value {
            ClipPropValue::Expr(expression) => Some(Binding {
                at: self,
                target,
                prop,
                expression,
            }),
            ClipPropValue::Literal(_) => None,
        })
    }

    fn error(
        self,
        template: Option<&str>,
        key: &str,
        prop: Option<&str>,
        details: String,
    ) -> LumenError {
        let (at, field) = match self {
            Self::Node(id) => {
                let param = prop.map_or_else(|| key.to_owned(), |prop| format!("{key}.{prop}"));
                (At::param(id, param), String::new())
            }
            Self::Audio(index) => {
                let mut field = format!("/audio/clips/{index}/{key}");
                if let Some(prop) = prop {
                    field.push('/');
                    field.push_str(&crate::diagnostic::escape(prop));
                }
                (At::default(), field)
            }
        };
        GraphValidationError::NotStaticTiming {
            at: at.in_template(template),
            field: field.into(),
            details,
        }
        .into()
    }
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
fn props_read(expression: &Expression) -> Vec<&str> {
    let mut names = Vec::new();
    visit(expression.ast(), &mut |part| {
        if let ExprNode::Builtin(BuiltinFn::Prop, args) = part
            && let [ExprNode::Literal(ExpressionValue::String(name))] = args.as_slice()
        {
            names.push(name.as_ref());
        }
    });
    names
}
