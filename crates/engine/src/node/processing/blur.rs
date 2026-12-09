use crate::gpu::frame_graph::{FrameCx, Raster};
use crate::node::{DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams, OutputRef};

use super::gaussian;

#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct BlurParams {
    /// Blur radius in pixels. Fractional radii blend smoothly. Radii above about 588 look the same.
    #[meta(min = 0, step = 0.5)]
    pub radius: f64,
}

impl Default for BlurParams {
    fn default() -> Self {
        Self { radius: 4.0 }
    }
}

/// Applies a separable Gaussian blur to a raster. It averages colour in the composition's
/// `blend_space`: in the default `linear`, detailed or high-contrast content comes out lighter
/// than the same blur in a browser, while `srgb` keeps its mean sRGB-encoded brightness.
///
/// A blur spreads past the source's pixels but not past its size, so a source smaller than the
/// canvas, such as an image or a `background` with a `width` and `height`, is cut off at its own
/// edges. Put it through a `transform` first to give it the canvas's size, and the blur spreads
/// over the canvas. `shadow`, `glow`, `lens_blur`, `directional_blur` and `erode_dilate` stop at
/// the source's size the same way.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "blur", name = "Blur", category = "processing")]
pub struct Blur {
    pub id: NodeId,
    #[params]
    pub params: BlurParamsDelegate,
    #[input()]
    pub source: Option<OutputRef>,
}

impl crate::gpu::frame_graph::RecordNode for Blur {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        gaussian::programs(programs, false)
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let source = cx.required(self.id, "source", self.source)?;
        let params = self.params.eval(&DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        })?;
        blurred(cx, source, params.radius)
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}

/// `source` under a Gaussian blur of `radius`, grown to hold what the blur spreads.
pub(super) fn blurred(cx: &mut FrameCx<'_>, source: Raster, radius: f64) -> crate::Result<Raster> {
    let bounds = cx.bounds_of(gaussian::blur_bounds(
        source.domain.data_rect,
        [0.0; 2],
        radius,
        cx.pixel_scale(),
    ));
    let domain = cx.domain_within(source.domain.display_size(), bounds);
    let tex = gaussian::record_passes(
        cx,
        source,
        domain,
        false,
        &gaussian::GaussianSettings {
            radius,
            transparent_edge: false,
            offset: [0.0; 2],
        },
    )?;
    Ok(Raster {
        tex,
        domain,
        bounds: None,
        reduced: None,
    })
}
