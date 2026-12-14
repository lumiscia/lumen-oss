use bytemuck::{Pod, Zeroable};

use crate::node::{
    DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams, OutputRef, compositing::BlendMode,
};

use crate::gpu::frame_graph::{ComputeProgram, dispatch_for, size_class};

pub(crate) const SHADER: &str = concat!(
    include_str!("../../gpu/shaders/alpha.wgsl"),
    include_str!("../../gpu/shaders/color.wgsl"),
    include_str!("../../gpu/shaders/sampling.wgsl"),
    include_str!("blend.wgsl"),
    include_str!("multimerge.wgsl")
);

/// Composites a variadic stack of raster layers in order.
#[derive(Debug, Clone, lumen_macros::Delegate)]
pub struct MultimergeParams {
    /// Opacity of each layer above the first, which is the base and is used as is.
    #[meta(min = 0, max = 1, step = 0.05)]
    pub opacity: f64,
    /// Blend mode used for each layer in the stack. `normal` composites in the composition's
    /// `blend_space`; every other mode applies its formula to the sRGB-encoded colours and
    /// composites the result in the blend space.
    #[meta()]
    pub blend_mode: BlendMode,
}

impl Default for MultimergeParams {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
        }
    }
}

/// Composites a variadic stack of raster layers in order. The output covers the area of the first
/// layer, and the layers above it reach only as far as it does.
#[derive(Debug, Clone, Default, lumen_macros::Node)]
#[node(kind = "multimerge", name = "Multimerge", category = "compositing")]
pub struct Multimerge {
    pub id: NodeId,
    #[params]
    pub params: MultimergeParamsDelegate,

    #[input(optional, variadic)]
    pub layers: Vec<OutputRef>,
}

/// Most overlays one pass composites over its base.
const MAX_PASS_OVERLAYS: usize = 8;

const RECORD_LAYOUT: &[lumen_gpu::LayoutEntry] = &[
    lumen_gpu::LayoutEntry::compute(0, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(1, lumen_gpu::LayoutKind::Uniform),
    lumen_gpu::LayoutEntry::compute(2, crate::gpu::frame_graph::RECORD_STORAGE_TEXTURE),
    lumen_gpu::LayoutEntry::compute(3, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(4, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(5, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(6, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(7, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(8, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(9, lumen_gpu::LayoutKind::Texture),
    lumen_gpu::LayoutEntry::compute(10, lumen_gpu::LayoutKind::Texture),
];
const MULTIMERGE: ComputeProgram = ComputeProgram {
    label: "multimerge",
    shader: SHADER,
    entry: "cs_main",
    layout: RECORD_LAYOUT,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, lumen_macros::ShaderLayout)]
#[shader_layout(wgsl = "MultimergeParams", source = SHADER)]
struct MultimergeUniforms {
    opacity: f32,
    blend_mode: u32,
    /// Output texel of the pass's first invocation, then canvas pixels of the first texels
    /// of the output, base and each overlay.
    start: [i32; 2],
    origin: [i32; 2],
    base_origin: [i32; 2],
    overlay_origins: [[i32; 4]; MAX_PASS_OVERLAYS],
    /// Overlays the pass composites, in binding order.
    count: u32,
    _pad: [u32; 3],
}

/// How many of the first `overlays` one pass takes: up to `MAX_PASS_OVERLAYS`, for as long as
/// the box around them is no larger than their areas together. A pass writes that whole box, so
/// layers that mostly overlap share a pass and layers scattered over the canvas keep their own.
fn pass_len(overlays: &[crate::gpu::frame_graph::Raster]) -> usize {
    let area = |rect: lumen_gpu::RectI| u64::from(rect.width) * u64::from(rect.height);
    let mut rect = overlays[0].domain.data_rect;
    let mut total = area(rect);
    let mut len = 1;
    for overlay in &overlays[1..overlays.len().min(MAX_PASS_OVERLAYS)] {
        let next = overlay.domain.data_rect;
        let union = rect.union(next);
        total += area(next);
        if area(union) > total {
            break;
        }
        rect = union;
        len += 1;
    }
    len
}

impl Multimerge {
    /// Grow through fixed sizes derived from the display so moving layers reuse textures.
    fn grown(
        work: lumen_gpu::RectI,
        needed: lumen_gpu::RectI,
        display: lumen_gpu::Size,
        max_side: u32,
    ) -> lumen_gpu::RectI {
        let axis = |start: i32, len: u32, need_start: i32, need_len: u32, limit: u32| {
            if start <= need_start
                && i64::from(need_start) + i64::from(need_len) <= i64::from(start) + i64::from(len)
            {
                return (start, len);
            }
            let mut len_to = limit;
            loop {
                let half = size_class(len_to.div_ceil(2)).min(limit);
                if half >= len_to || half <= len || half < need_len {
                    break;
                }
                len_to = half;
            }
            // A template can exceed the texture limit while its visible bounds still fit.
            if len_to > max_side {
                return (need_start, need_len);
            }
            let start = need_start - (len_to.saturating_sub(need_len) / 2) as i32;
            (start.clamp(0, limit.saturating_sub(len_to) as i32), len_to)
        };
        let (x, width) = axis(work.x, work.width, needed.x, needed.width, display.width);
        let (y, height) = axis(work.y, work.height, needed.y, needed.height, display.height);
        lumen_gpu::RectI::new(x, y, width, height)
    }
}
impl crate::gpu::frame_graph::RecordNode for Multimerge {
    fn programs(&self, programs: &mut crate::gpu::frame_graph::Programs<'_>) -> crate::Result<()> {
        programs.compute(&MULTIMERGE)
    }

    fn record(
        &self,
        cx: &mut crate::gpu::frame_graph::FrameCx<'_>,
    ) -> crate::Result<crate::gpu::frame_graph::Raster> {
        let mut layers = self.layers.iter();
        let Some(&first) = layers.next() else {
            return Ok(cx.transparent(cx.canvas_size()));
        };
        let first = cx.input(first)?;
        let evaluated = self.params.eval(&DelegateEvalContext {
            node_id: self.id,
            expr: &cx.expr(),
            pixel_scale: cx.pixel_scale(),
        })?;
        let display = first.domain.display_size();
        let program = cx.program(&MULTIMERGE)?;
        // Layers are recorded a window of up to `MAX_PASS_OVERLAYS` at a time, just before the passes
        // that composite them, so that a layer's texture is free again once its last pass has read
        // it. The window is refilled only when the next pass would take all of it, since only then
        // could more layers join that pass; passes stay grouped as with a full window, and the
        // passes between refills are recorded back-to-back and share a compute pass. Compositing
        // transparent over a pixel leaves it as it was, so the stack is written only where the
        // layers so far have texels, and a pass changes its base only within its overlays' texels.
        let mut ready = Vec::with_capacity(MAX_PASS_OVERLAYS);
        let mut bounds = first.domain.data_rect;
        // The passes before the last write a domain that grows ahead of the layers so far; the
        // last writes the domain of all the layers.
        let mut work = cx.domain_within(display, Some(bounds));
        let mut domain = work;
        // Passes alternate between two textures, made again whenever the domain they write
        // changes. Each of the first two passes into them writes its whole texture; after that a
        // texture still holds the stack from two passes before, which differs from the stack now
        // only within this pass's overlays' texels and the last's.
        let mut targets: [Option<lumen_gpu::TexRef>; 2] = [None; 2];
        let mut pass = 0;
        let mut current = first;
        let mut last_rect = lumen_gpu::RectI::new(0, 0, 0, 0);
        loop {
            if ready.is_empty() || pass_len(&ready) == ready.len() {
                while ready.len() < MAX_PASS_OVERLAYS
                    && let Some(&layer) = layers.next()
                {
                    ready.push(cx.input(layer)?);
                }
            }
            if ready.is_empty() {
                break;
            }
            let taken: Vec<_> = ready.drain(..pass_len(&ready)).collect();
            let rect = taken
                .iter()
                .fold(lumen_gpu::RectI::new(0, 0, 0, 0), |union, overlay| {
                    union.union(overlay.domain.data_rect)
                });
            bounds = bounds.union(rect);
            let exact = cx.domain_within(display, Some(bounds));
            let next = if ready.is_empty() && layers.as_slice().is_empty() {
                exact
            } else {
                if !work.data_rect.contains(exact.data_rect) {
                    let rect = Self::grown(
                        work.data_rect,
                        exact.data_rect,
                        display,
                        cx.rec.device().limits().max_texture_dimension_2d,
                    );
                    work = cx.domain_within(display, Some(rect));
                }
                work
            };
            if next != domain {
                domain = next;
                targets = [None; 2];
                pass = 0;
            }
            let tex =
                *targets[pass % 2].get_or_insert_with(|| cx.storage_target(domain.storage_size));
            let changed = if pass < 2 {
                domain.data_rect
            } else {
                rect.union(last_rect).intersection(domain.data_rect)
            };
            last_rect = rect;
            pass += 1;
            let mut overlay_origins = [[0; 4]; MAX_PASS_OVERLAYS];
            // Bindings past the pass's overlays are never read.
            let mut textures = [current.tex; MAX_PASS_OVERLAYS];
            for (index, overlay) in taken.iter().enumerate() {
                let [x, y] = overlay.origin();
                overlay_origins[index] = [x, y, 0, 0];
                textures[index] = overlay.tex;
            }
            let uniform = cx.rec.uniform(&MultimergeUniforms {
                opacity: evaluated.opacity as f32,
                blend_mode: evaluated.blend_mode as u32,
                start: [
                    changed.x - domain.data_rect.x,
                    changed.y - domain.data_rect.y,
                ],
                origin: [domain.data_rect.x, domain.data_rect.y],
                base_origin: current.origin(),
                overlay_origins,
                count: taken.len() as u32,
                _pad: [0; 3],
            });
            let mut bindings = vec![
                (0, lumen_gpu::Res::Tex(current.tex)),
                (1, uniform),
                (2, lumen_gpu::Res::Tex(tex)),
            ];
            bindings.extend(
                textures
                    .iter()
                    .enumerate()
                    .map(|(index, &tex)| (3 + index as u32, lumen_gpu::Res::Tex(tex))),
            );
            cx.dispatch(program, &bindings, dispatch_for(changed.size()));
            current = crate::gpu::frame_graph::Raster {
                tex,
                domain,
                bounds: None,
                reduced: None,
            };
        }
        Ok(current)
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}
