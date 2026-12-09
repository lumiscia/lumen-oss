//! How the frame graph records the nodes that output a scene or a material. `render_3d` reads its
//! scene without recording it, and validation keeps a scene or a material out of every raster
//! input, so recording one fails. Each builds the programs that drawing it adds to its scene's.

#[cfg(not(feature = "3d"))]
use super::Render3d;
#[cfg(feature = "3d")]
use super::collect::particles_programs;
#[cfg(feature = "3d")]
use super::render::{catcher_programs, lens_programs, light_programs};
use super::text_3d::check_length;
use super::{
    Camera3d, Extrude3d, ImagePlane3d, Instance3d, Lathe3d, Light3d, MASKED_CATCHER, Material3d,
    MaterialAlphaModeDelegate, Merge3d, Model3d, PROJECTOR_WITHOUT_TEXTURE, Particles3d, Shape3d,
    TEXTURE_WITHOUT_MATERIAL, Text3d, Text3dParams,
};
use crate::{
    error::{LumenError, RenderError},
    gpu::frame_graph::{FrameCx, Programs, Raster, RecordNode, Staticness, held},
    node::{Deferred, NodeId, OutputRef, vector::drawing::literal_text_errors},
};

fn not_a_raster<N: crate::node::JsonNode>(node_id: NodeId) -> LumenError {
    RenderError::evaluating::<N>(
        node_id,
        "a scene node outputs a scene, not a raster; draw it through a render_3d",
    )
    .into()
}

/// Without the `3d` feature nothing draws a scene, so no light builds programs.
#[cfg(not(feature = "3d"))]
fn light_programs(_: &Light3d, _: &mut Programs<'_>) -> crate::Result<()> {
    Ok(())
}

/// Without the `3d` feature nothing draws a scene, so no camera builds programs.
#[cfg(not(feature = "3d"))]
fn lens_programs(_: &Camera3d, _: &mut Programs<'_>) -> crate::Result<()> {
    Ok(())
}

/// Without the `3d` feature nothing draws a scene, so no shadow catcher builds programs.
#[cfg(not(feature = "3d"))]
fn catcher_programs(_: &crate::node::Deferred<bool>, _: &mut Programs<'_>) -> crate::Result<()> {
    Ok(())
}

impl RecordNode for Material3d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        catcher_programs(&self.params.shadow_catcher, programs)
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Material3d>(self.id))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        match (&self.params.alpha_mode, &self.params.shadow_catcher) {
            (MaterialAlphaModeDelegate::Mask, Deferred::Value(true)) => {
                vec![("alpha_mode", MASKED_CATCHER.to_string())]
            }
            _ => Vec::new(),
        }
    }

    fn unwired_input_param_errors(&self) -> Vec<(&'static str, String)> {
        projector_errors(self.projector, self.texture)
    }
}

/// What is wrong with a node wired to a `projector` but not a `texture` to project.
fn projector_errors(
    projector: Option<OutputRef>,
    texture: Option<OutputRef>,
) -> Vec<(&'static str, String)> {
    match (projector, texture) {
        (Some(_), None) => vec![("projector", PROJECTOR_WITHOUT_TEXTURE.to_string())],
        _ => Vec::new(),
    }
}

impl RecordNode for Shape3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Shape3d>(self.id))
    }

    fn unwired_input_param_errors(&self) -> Vec<(&'static str, String)> {
        let shape = self.params.shape.clone().into_evaluated().ok();
        shape
            .and_then(|shape| self.face_input_error(shape))
            .into_iter()
            .collect()
    }
}

impl RecordNode for ImagePlane3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<ImagePlane3d>(self.id))
    }

    // A plane takes its shape from its source's pixels and samples it by its texture coordinates.
    fn reads_reduced(&self) -> Option<crate::gpu::image_size::ReducedRead> {
        Some(crate::gpu::image_size::ReducedRead::Unknown)
    }
}

impl RecordNode for Text3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Text3d>(self.id))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let params = &self.params;
        let lengths = [
            ("font_size", &params.font_size, false),
            ("max_width", &params.max_width, false),
            ("letter_spacing", &params.letter_spacing, true),
            ("line_height", &params.line_height, false),
            ("depth", &params.depth, false),
            ("bevel_size", &params.bevel_size, false),
        ];
        let mut errors = literal_text_errors(Some(&params.font_weight), &lengths, "world units");
        if errors.is_empty()
            && let Deferred::Value(font_size) = params.font_size
        {
            for &(param, value, _) in &lengths[1..] {
                if let Deferred::Value(value) = value
                    && let Some(details) = Text3dParams::ems_error(param, *value, font_size)
                {
                    errors.push((param, details));
                }
            }
        }
        errors
    }

    fn literal_font_families(&self) -> Vec<(String, &str)> {
        match &self.params.font_family {
            Deferred::Value(family) => vec![("font_family".to_string(), family.as_str())],
            Deferred::Expr(_) => Vec::new(),
        }
    }
}

impl RecordNode for Extrude3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Extrude3d>(self.id))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let params = &self.params;
        length_errors(&[
            ("units_per_pixel", &params.units_per_pixel),
            ("depth", &params.depth),
            ("bevel_size", &params.bevel_size),
        ])
    }
}

impl RecordNode for Lathe3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Lathe3d>(self.id))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        let params = &self.params;
        let mut errors = length_errors(&[("units_per_pixel", &params.units_per_pixel)]);
        if let Deferred::Value(sweep) = &params.sweep
            && !sweep.is_finite()
        {
            errors.push((
                "sweep",
                format!("`sweep` must be a finite number, got {sweep}"),
            ));
        }
        errors
    }
}

/// What is wrong with each of the literal lengths `lengths`, which are not signed.
fn length_errors(lengths: &[(&'static str, &Deferred<f64>)]) -> Vec<(&'static str, String)> {
    lengths
        .iter()
        .filter_map(|&(param, value)| match value {
            Deferred::Value(value) => check_length(param, *value, false)
                .err()
                .map(|details| (param, details)),
            Deferred::Expr(_) => None,
        })
        .collect()
}

impl RecordNode for Light3d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        light_programs(self, programs)
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Light3d>(self.id))
    }
}

impl RecordNode for Model3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Model3d>(self.id))
    }

    // A model playing a clip poses differently with the frame, until its clip is over or before
    // it starts, which `add_model` finds out from the clip.
    fn staticness(&self, reads_frame: bool) -> Staticness {
        if !self.animates() {
            held(reads_frame)
        } else if cfg!(feature = "3d") && !reads_frame {
            Staticness::WhileHeld
        } else {
            Staticness::Never
        }
    }

    fn unwired_input_param_errors(&self) -> Vec<(&'static str, String)> {
        let mut errors = projector_errors(self.projector, self.texture);
        if self.texture.is_some()
            && matches!(&self.params.texture_material, Deferred::Value(name) if name.is_empty())
        {
            errors.push(("texture_material", TEXTURE_WITHOUT_MATERIAL.to_string()));
        }
        errors
    }
}

impl RecordNode for Camera3d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        lens_programs(self, programs)
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Camera3d>(self.id))
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        match self.params.aperture_blades {
            Deferred::Value(blades) => {
                crate::node::processing::lens_blur::blades_error("aperture_blades", blades)
                    .map(|details| ("aperture_blades", details))
                    .into_iter()
                    .collect()
            }
            Deferred::Expr(_) => Vec::new(),
        }
    }
}

impl RecordNode for Merge3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Merge3d>(self.id))
    }
}

impl RecordNode for Instance3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Instance3d>(self.id))
    }

    // Per-copy params are evaluated in a scope of their own, which `frame_values` doesn't
    // evaluate them in.
    fn staticness(&self, reads_frame: bool) -> Staticness {
        if reads_frame {
            Staticness::Never
        } else {
            held(reads_frame)
        }
    }
}

/// Without the `3d` feature nothing draws a scene, so particles build no programs.
#[cfg(not(feature = "3d"))]
fn particles_programs(_: &mut Programs<'_>) -> crate::Result<()> {
    Ok(())
}

impl RecordNode for Particles3d {
    fn programs(&self, programs: &mut Programs<'_>) -> crate::Result<()> {
        particles_programs(programs)
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(not_a_raster::<Particles3d>(self.id))
    }

    // Particles move with the time unless they are all born at once, live forever and stay
    // still.
    fn staticness(&self, reads_frame: bool) -> Staticness {
        if !reads_frame && self.is_still() {
            Staticness::Always
        } else {
            Staticness::Never
        }
    }
}

/// Without the `3d` feature a `render_3d` fails to record, and builds no programs.
#[cfg(not(feature = "3d"))]
impl RecordNode for Render3d {
    fn programs(&self, _: &mut Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn record(&self, _: &mut FrameCx<'_>) -> crate::Result<Raster> {
        Err(
            RenderError::evaluating::<Render3d>(self.id, crate::error::NO_3D_SUPPORT.to_string())
                .into(),
        )
    }
}
