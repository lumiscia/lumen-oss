use crate::node::{NodeId, NodeParams, OutputRef};

/// Evaluates its input at another frame: a raster, or a scene, which it outputs as it was given.
#[derive(Debug, Clone, Default, lumen_macros::Delegate)]
pub struct TimeRemapParams {
    /// Frame of the input to show, which may be fractional; frames below 0 show frame 0, and a
    /// frame within 1e-9 of a whole one is that frame.
    #[meta(min = 0, step = 1)]
    pub frame: f64,
}

/// Evaluates its input at another frame: a raster, or a scene, which it outputs as it was given.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "time_remap", name = "Time Remap", category = "processing")]
pub struct TimeRemap {
    pub id: NodeId,
    #[params]
    pub params: TimeRemapParamsDelegate,

    /// A raster, or a scene from a clip of a scene template or a 3D node.
    #[input()]
    pub source: Option<OutputRef>,
}

const MAX_FRAME: f64 = 9_007_199_254_740_992.0;

/// Returns the (possibly fractional) source frame, snapped to the whole frame it is within 1e-9
/// of, as `lumen_media::frames` describes. Consumers that index media floor it themselves.
///
/// Frames below zero clamp to zero; a frame that is not finite, or above 2^53 where an `f64` no
/// longer holds every whole frame, is an error.
pub fn remap_frame(node_id: NodeId, params: &TimeRemapParams) -> crate::Result<f64> {
    if !params.frame.is_finite() || params.frame > MAX_FRAME {
        return Err(crate::error::PropertyError::InvalidType {
            at: crate::error::At::param(node_id, "frame"),
            expected: "a finite number up to 2^53",
            actual: if params.frame.is_nan() {
                "NaN"
            } else if params.frame.is_infinite() {
                "infinity"
            } else {
                "a larger number"
            },
        }
        .into());
    }
    Ok(lumen_media::frames::snap_frame(params.frame.max(0.0)))
}

impl crate::gpu::frame_graph::RecordNode for TimeRemap {
    fn programs(&self, _: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        Ok(())
    }

    fn literal_param_errors(&self) -> Vec<(&'static str, String)> {
        match self.params.frame {
            crate::node::Deferred::Value(frame) if frame > MAX_FRAME => vec![(
                "frame",
                format!("must be at most 2^53 (9007199254740992), got {frame}"),
            )],
            _ => Vec::new(),
        }
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        cx.record_time_remap(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{TimeRemapParams, remap_frame};
    use crate::node::NodeId;

    #[test]
    fn frames_clamp_at_zero_and_must_be_finite_up_to_2_pow_53() {
        let remap = |frame| remap_frame(NodeId::new(1), &TimeRemapParams { frame });
        assert_eq!(remap(2.5).unwrap(), 2.5);
        assert_eq!(remap(-1.5).unwrap(), 0.0);
        assert_eq!(
            remap(9_007_199_254_740_992.0).unwrap(),
            9_007_199_254_740_992.0
        );
        assert!(remap(1e40).is_err());
        assert!(remap(f64::INFINITY).is_err());
        assert!(remap(f64::NAN).is_err());
    }
}
