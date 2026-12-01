use crate::node::{
    Deferred, DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams, OutputRef,
};

/// Selects one raster input according to a controlled layer index.
#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct SwitchParams {
    /// Zero-based input index to route to the output.
    #[meta(name = "Selected layer", min = 0, step = 1)]
    pub selected_layer: i64,
}

/// Selects one raster input according to a controlled layer index.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "switch", name = "Switch", category = "compositing")]
pub struct Switch {
    pub id: NodeId,
    #[params]
    pub params: SwitchParamsDelegate,

    #[input(optional, variadic)]
    pub layers: Vec<OutputRef>,
}

pub fn selected_layer_for_frame(
    node: &Switch,
    ctx: &crate::expr::ExpressionContext<'_>,
) -> crate::Result<Option<usize>> {
    selected_layer(&node.params, &DelegateEvalContext::new(node.id, ctx))
}

/// The input index `params` select, if it isn't negative.
pub(crate) fn selected_layer(
    params: &SwitchParamsDelegate,
    ctx: &DelegateEvalContext<'_>,
) -> crate::Result<Option<usize>> {
    let params = params.eval(ctx)?;
    Ok((params.selected_layer >= 0).then_some(params.selected_layer as usize))
}

/// The inputs among `layers` that a switch with `params` can select at some frame: the one a
/// literal selects, or every input when it is an expression.
pub(crate) fn selectable_layers<'a>(
    params: &SwitchParamsDelegate,
    layers: &'a [OutputRef],
) -> &'a [OutputRef] {
    match &params.selected_layer {
        Deferred::Value(layer) => usize::try_from(*layer)
            .ok()
            .and_then(|layer| layers.get(layer..=layer))
            .unwrap_or_default(),
        Deferred::Expr(_) => layers,
    }
}

impl crate::gpu::frame_graph::RecordNode for Switch {
    fn programs(&self, _: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let selected = selected_layer_for_frame(self, &cx.expr())?;
        match selected.and_then(|index| self.layers.get(index)) {
            Some(&layer) => cx.input(layer),
            None => Ok(cx.transparent(cx.canvas_size())),
        }
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}
