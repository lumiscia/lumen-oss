use crate::gpu::frame_graph::RenderProgram;
use crate::node::{NodeId, OutputRef};

const SHADER: &str = concat!(
    include_str!("../gpu/shaders/alpha.wgsl"),
    include_str!("../gpu/shaders/color.wgsl"),
    include_str!("../gpu/shaders/dither.wgsl"),
    include_str!("media_output.wgsl")
);

/// Converts its source into the final composition output: sRGB-encoded and quantised once to the
/// output's format. In a template it may read a scene instead, which the clips playing the
/// template output.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "media_output", name = "Media Output", category = "output")]
pub struct MediaOutput {
    pub id: NodeId,
    #[input()]
    pub source: Option<OutputRef>,
}

const RECORD_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::staged(
        0,
        lumen_gpu::wgpu::ShaderStages::FRAGMENT,
        lumen_gpu::LayoutKind::Texture,
    ),
    lumen_gpu::LayoutEntry::staged(
        1,
        lumen_gpu::wgpu::ShaderStages::FRAGMENT,
        lumen_gpu::LayoutKind::Uniform,
    ),
];
const MEDIA_OUTPUT: RenderProgram = RenderProgram {
    label: "media-output",
    shader: SHADER,
    vertex: "vs_main",
    fragment: "fs_main",
    layout: RECORD_LAYOUT,
};

/// `media_output.wgsl`'s `Output`.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "Output", source = SHADER)]
pub(crate) struct OutputParams {
    pub(crate) origin: [i32; 2],
    /// 0 premultiplied, 1 straight, 2 opaque.
    pub(crate) alpha: u32,
    pub(crate) dither: u32,
    pub(crate) levels: f32,
    pub(crate) srgb_target: u32,
    pub(crate) _pad: [u32; 2],
}

/// The highest code of a format's colour channels, or 0 for a float format, which takes the output
/// unquantised.
fn levels(format: lumen_gpu::wgpu::TextureFormat) -> f32 {
    use lumen_gpu::wgpu::TextureFormat;
    match format {
        TextureFormat::Rgba8Unorm
        | TextureFormat::Rgba8UnormSrgb
        | TextureFormat::Bgra8Unorm
        | TextureFormat::Bgra8UnormSrgb => 255.0,
        _ => 0.0,
    }
}

fn target(format: lumen_gpu::wgpu::TextureFormat) -> lumen_gpu::RenderTargetSpec {
    lumen_gpu::RenderTargetSpec::flat(format, lumen_gpu::wgpu::BlendState::REPLACE)
}

impl crate::gpu::frame_graph::RecordNode for MediaOutput {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        let format = programs.output_format();
        programs.render(&MEDIA_OUTPUT, target(format), 0)
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let source = cx.required(self.id, "source", self.source)?;
        let settings = cx.composition().render_settings();
        let size = cx.device_size(lumen_gpu::Size::new(settings.width, settings.height));
        let format = cx.output_format();
        let encoding = cx.output_encoding();
        // A float output takes premultiplied linear light, so a linear source that fills the
        // frame is the output unless it goes over black.
        let written = cx.rec.usage(source.tex).intersects(
            lumen_gpu::wgpu::TextureUsages::STORAGE_BINDING
                | lumen_gpu::wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        if format == crate::gpu::WORKING_COLOR_FORMAT
            && encoding.alpha != crate::gpu::OutputAlpha::Opaque
            && cx.composition().blend_space() == crate::composition::BlendSpace::Linear
            && source.domain == lumen_gpu::TextureDomain::full_frame(size)
            && written
        {
            return Ok(source);
        }
        let tex = cx.output_target(size, format);
        let program = cx.render_program(&MEDIA_OUTPUT, target(format), 0)?;
        let output = cx.rec.uniform(&OutputParams {
            origin: source.origin(),
            alpha: match encoding.alpha {
                crate::gpu::OutputAlpha::Premultiplied => 0,
                crate::gpu::OutputAlpha::Straight => 1,
                crate::gpu::OutputAlpha::Opaque => 2,
            },
            dither: u32::from(encoding.dither),
            levels: levels(format),
            srgb_target: u32::from(format.is_srgb()),
            _pad: [0; 2],
        });
        cx.rec.draw(
            program,
            &[(0, lumen_gpu::Res::Tex(source.tex)), (1, output)],
            tex,
            lumen_gpu::TargetLoad::Clear,
            3,
            1,
            None,
        );
        Ok(crate::gpu::frame_graph::Raster {
            tex,
            domain: lumen_gpu::TextureDomain::full_frame(size),
            bounds: None,
            reduced: None,
        })
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}
