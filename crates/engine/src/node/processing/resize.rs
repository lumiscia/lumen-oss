use bytemuck::{Pod, Zeroable};

use crate::node::{
    Deferred, DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams, OutputRef,
    processing::{
        RasterSampling,
        minify::{self, Minification},
    },
};

use lumen_gpu::Size;

use super::crop::{pixel_extent, pixel_origin};
use crate::gpu::frame_graph::{ComputeProgram, CropParams, dispatch_for};
use crate::gpu::render_scale::device_rect;

pub(crate) const SHADER: &str = concat!(
    include_str!("resize.wgsl"),
    include_str!("../../gpu/shaders/minify.wgsl")
);

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum")]
pub enum ResizeMode {
    #[default]
    Stretch = 0,
    Fit = 1,
    Fill = 2,
}

/// Resamples a raster into a rectangle placed on the composition canvas.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct ResizeParams {
    /// Left edge of the output rectangle in pixels.
    #[meta(step = 1)]
    pub x: i64,
    /// Top edge of the output rectangle in pixels.
    #[meta(step = 1)]
    pub y: i64,
    /// Output width in pixels.
    #[meta(min = 1, step = 1)]
    pub width: i64,
    /// Output height in pixels.
    #[meta(min = 1, step = 1)]
    pub height: i64,
    /// How the source raster should fit the output bounds.
    #[meta()]
    pub mode: ResizeMode,
    /// Sampling filter used when resizing.
    #[meta()]
    pub sampling: RasterSampling,
}

impl Default for ResizeParams {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            mode: ResizeMode::Stretch,
            sampling: RasterSampling::Linear,
        }
    }
}

/// Resamples a raster into a rectangle placed on the composition canvas.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "resize", name = "Resize", category = "processing")]
pub struct Resize {
    pub id: NodeId,
    #[params]
    pub params: ResizeParamsDelegate,

    #[input()]
    pub source: Option<OutputRef>,
}

const RECORD_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(1, lumen_gpu::LayoutKind::Uniform),
    lumen_gpu::LayoutEntry::compute(2, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
    lumen_gpu::LayoutEntry::compute(3, lumen_gpu::LayoutKind::Uniform),
];
const RESIZE: ComputeProgram = ComputeProgram {
    label: "resize",
    shader: SHADER,
    entry: "cs_main",
    layout: RECORD_LAYOUT,
};

/// Texels of a source of `source` size that one pixel of the `output` size covers along the
/// source's axes.
fn footprint(mode: ResizeMode, source: [u32; 2], output: [u32; 2]) -> [f32; 2] {
    let ratio = [0, 1].map(|axis| source[axis] as f32 / output[axis].max(1) as f32);
    match mode {
        ResizeMode::Stretch => ratio,
        // Each axis is as much as the one that sets the scale.
        ResizeMode::Fit => [ratio[0].max(ratio[1]); 2],
        ResizeMode::Fill => [ratio[0].min(ratio[1]); 2],
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "ResizeParams", source = SHADER)]
struct ResizeUniforms {
    origin: [i32; 2],
    size: [u32; 2],
    mode: u32,
    sampling: u32,
    /// Texels of the source a pixel covers along its axes when the source is minified, else 0.
    footprint: [f32; 2],
    /// The mip level that a filtered minification reads.
    lod: f32,
    _pad: u32,
    /// The source's size in pixels, which its texels cover at a density of their own.
    shown: [f32; 2],
}

impl crate::gpu::frame_graph::RecordNode for Resize {
    fn reads_reduced(&self) -> Option<crate::gpu::image_size::ReducedRead> {
        use crate::gpu::image_size::ReducedRead;
        let (Deferred::Value(width), Deferred::Value(height)) =
            (&self.params.width, &self.params.height)
        else {
            return Some(ReducedRead::Unknown);
        };
        let mode = match self.params.mode {
            ResizeModeDelegate::Stretch => ResizeMode::Stretch,
            ResizeModeDelegate::Fit => ResizeMode::Fit,
            ResizeModeDelegate::Fill => ResizeMode::Fill,
        };
        Some(ReducedRead::Fitted {
            width: (*width).max(1) as f64,
            height: (*height).max(1) as f64,
            mode,
        })
    }

    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        crate::gpu::mips::programs(programs)?;
        programs.compute(&RESIZE)
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let params = &self.params;
        super::crop::literal_rect_errors([&params.x, &params.y, &params.width, &params.height])
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let source = cx.required_full_reduced(self.id, "source", self.source)?;
        let evaluated = self.params.eval(&DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        })?;
        let [x, y, width, height] = device_rect(
            [
                evaluated.x,
                evaluated.y,
                evaluated.width.max(1),
                evaluated.height.max(1),
            ],
            cx.pixel_scale(),
        );
        let mut params = ResizeUniforms {
            origin: [
                pixel_origin(self.id, "x", x)?,
                pixel_origin(self.id, "y", y)?,
            ],
            size: [
                pixel_extent(self.id, "width", width, 1)?,
                pixel_extent(self.id, "height", height, 1)?,
            ],
            mode: evaluated.mode as u32,
            sampling: evaluated.sampling as u32,
            ..bytemuck::Zeroable::zeroed()
        };
        // Sources that don't publish bounds fill their whole storage texture.
        let mut bounds = source.bounds.unwrap_or(CropParams {
            origin: [0, 0],
            size: [
                source.domain.storage_size.width,
                source.domain.storage_size.height,
            ],
        });
        let shown = match source.reduced {
            Some(shown) => [shown.width, shown.height],
            None => bounds.size,
        };
        params.shown = shown.map(|side| side as f32);
        let size = cx.canvas_size();
        let tex = cx.storage_target(size);
        let mut input = source.tex;
        let image = Size::new(bounds.size[0], bounds.size[1]);
        if evaluated.sampling == RasterSampling::Linear && image.width > 0 && image.height > 0 {
            let density = source.density();
            let footprint = footprint(evaluated.mode, shown, params.size);
            let footprint = [0, 1].map(|axis| footprint[axis] * density[axis]);
            let mips = Minification::mips_fit(cx, image);
            if let Some(minification) = Minification::new(footprint, image, mips) {
                params.footprint = minification.footprint;
                params.lod = minification.lod;
                // A chain holds the image alone, from its first texel.
                input =
                    minify::source(cx, self.source, source, Some(bounds), minification.levels())?;
                if input != source.tex {
                    bounds.origin = [0, 0];
                }
            }
        }
        let program = cx.program(&RESIZE)?;
        let uniform = cx.rec.uniform(&params);
        let bounds = cx.rec.uniform(&bounds);
        cx.dispatch(
            program,
            &[
                (0, lumen_gpu::Res::Tex(input)),
                (1, uniform),
                (2, lumen_gpu::Res::Tex(tex)),
                (3, bounds),
            ],
            dispatch_for(size),
        );
        Ok(crate::gpu::frame_graph::Raster {
            tex,
            domain: lumen_gpu::TextureDomain::full_frame(size),
            bounds: None,
            reduced: None,
        })
    }
}
