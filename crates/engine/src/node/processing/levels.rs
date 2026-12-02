use bytemuck::{Pod, Zeroable};

use crate::node::{DelegateEvalContext, DelegateEvaluable};
use crate::node::{NodeId, NodeParams, OutputRef};

use crate::gpu::frame_graph::ComputeProgram;

pub(crate) const SHADER: &str = concat!(
    include_str!("../../gpu/shaders/alpha.wgsl"),
    include_str!("../../gpu/shaders/color.wgsl"),
    include_str!("levels.wgsl")
);
const LEVELS: ComputeProgram = ComputeProgram::spatial("levels", SHADER);

/// Remaps raster black, white, gamma, and output range of the sRGB-encoded colour.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct LevelsParams {
    /// Input black point.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub black_point: f64,
    /// Input white point.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub white_point: f64,
    /// Midtone gamma adjustment.
    #[meta(min = 0.01, step = 0.01)]
    pub gamma: f64,
    /// Output black level.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub output_black: f64,
    /// Output white level.
    #[meta(min = 0, max = 1, step = 0.01)]
    pub output_white: f64,
}

impl Default for LevelsParams {
    fn default() -> Self {
        Self {
            black_point: 0.0,
            white_point: 1.0,
            gamma: 1.0,
            output_black: 0.0,
            output_white: 1.0,
        }
    }
}

/// Remaps raster black, white, gamma, and output range of the sRGB-encoded colour. It works on SDR
/// colour, so colour brighter than white or below black is clipped, and at neutral settings the
/// raster passes through unchanged.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "levels", name = "Levels", category = "processing")]
pub struct Levels {
    pub id: NodeId,
    #[params]
    pub params: LevelsParamsDelegate,

    #[input()]
    pub source: Option<OutputRef>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "LevelsParams", source = SHADER)]
struct LevelsUniforms {
    black_point: f32,
    white_point: f32,
    gamma: f32,
    output_black: f32,
    output_white: f32,
}

impl crate::gpu::frame_graph::RecordNode for Levels {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.compute(&LEVELS)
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
        let defaults = LevelsParams::default();
        let neutral = params.black_point == defaults.black_point
            && params.white_point == defaults.white_point
            && params.gamma == defaults.gamma
            && params.output_black == defaults.output_black
            && params.output_white == defaults.output_white;
        if neutral {
            return Ok(source);
        }
        let gpu_params = LevelsUniforms {
            black_point: params.black_point as f32,
            white_point: params.white_point as f32,
            gamma: params.gamma as f32,
            output_black: params.output_black as f32,
            output_white: params.output_white as f32,
        };
        cx.filter(&LEVELS, source, &gpu_params)
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}
