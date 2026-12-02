use bytemuck::{Pod, Zeroable};

use crate::node::{DelegateEvaluable, NodeId, NodeParams, OutputRef};

use crate::gpu::frame_graph::{ComputeProgram, dispatch_for};

pub(crate) const SHADER: &str = concat!(
    include_str!("../../gpu/shaders/alpha.wgsl"),
    include_str!("../../gpu/shaders/color.wgsl"),
    include_str!("../../gpu/shaders/sampling.wgsl"),
    include_str!("boolean.wgsl")
);

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, lumen_macros::NodeEnum, lumen_macros::Delegate,
)]
#[repr(i64)]
#[delegate(kind = "enum", expressions)]
pub enum BooleanOperation {
    #[default]
    Union = 0,
    Intersect = 1,
    Subtract = 2,
    Xor = 3,
}

/// Combines two raster alpha masks with boolean operations.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct BooleanParams {
    /// Boolean operation used to combine the two input masks.
    #[meta()]
    pub operation: BooleanOperation,
    /// Alpha above this cutoff counts as opaque; 0 applies no cutoff and keeps antialiased edges.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub threshold: f64,
}

impl Default for BooleanParams {
    fn default() -> Self {
        Self {
            operation: BooleanOperation::Union,
            threshold: 0.0,
        }
    }
}

/// Combines two raster alpha masks with boolean operations. The output covers the larger width and
/// the larger height of `a` and `b` for `union` and `xor`, the smaller of each for `intersect`, and
/// the area of `a` for `subtract`; a mask is transparent outside its own area.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "boolean", name = "Boolean", category = "compositing")]
pub struct Boolean {
    pub id: NodeId,
    #[params]
    pub params: BooleanParamsDelegate,

    #[input()]
    pub a: Option<OutputRef>,
    #[input()]
    pub b: Option<OutputRef>,
}

const RECORD_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(1, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(2, lumen_gpu::LayoutKind::Uniform),
    lumen_gpu::LayoutEntry::compute(3, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
];
const BOOLEAN: ComputeProgram = ComputeProgram {
    label: "boolean",
    shader: SHADER,
    entry: "cs_main",
    layout: RECORD_LAYOUT,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "BooleanParams", source = SHADER)]
struct BooleanUniforms {
    values: [f32; 2],
}

impl crate::gpu::frame_graph::RecordNode for Boolean {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.compute(&BOOLEAN)
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let a = cx.required_full(self.id, "a", self.a)?;
        let b = cx.required_full(self.id, "b", self.b)?;
        let params = self.params.eval(&crate::node::DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        })?;
        let gpu_params = BooleanUniforms {
            values: [params.operation as u32 as f32, params.threshold as f32],
        };
        let (a_size, b_size) = (a.domain.storage_size, b.domain.storage_size);
        let size = match params.operation {
            BooleanOperation::Union | BooleanOperation::Xor => lumen_gpu::Size::new(
                a_size.width.max(b_size.width),
                a_size.height.max(b_size.height),
            ),
            BooleanOperation::Intersect => lumen_gpu::Size::new(
                a_size.width.min(b_size.width),
                a_size.height.min(b_size.height),
            ),
            BooleanOperation::Subtract => a_size,
        };
        let tex = cx.storage_target(size);
        let program = cx.program(&BOOLEAN)?;
        let uniform = cx.rec.uniform(&gpu_params);
        cx.dispatch(
            program,
            &[
                (0, lumen_gpu::Res::Tex(a.tex)),
                (1, lumen_gpu::Res::Tex(b.tex)),
                (2, uniform),
                (3, lumen_gpu::Res::Tex(tex)),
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
