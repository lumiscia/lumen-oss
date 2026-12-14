use bytemuck::{Pod, Zeroable};

use crate::node::{
    DelegateEvalContext, DelegateEvaluable, NodeId, NodeParams, OutputRef, compositing::BlendMode,
};

use crate::gpu::frame_graph::{ComputeProgram, size_class};

pub(crate) const SHADER: &str = wgsl!(alpha, color, "blend.wgsl", "multimerge.wgsl");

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
/// Most rects of output texels one pass writes.
const MAX_PASS_RECTS: usize = 32;
/// Side of the square of texels one workgroup writes.
const GROUP: u32 = 8;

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
    /// Canvas pixels of the first texels of the output, base and each overlay.
    origin: [i32; 2],
    base_origin: [i32; 2],
    /// Overlays the pass composites, in binding order.
    count: u32,
    rect_count: u32,
    /// The canvas pixels the base holds the stack in, as x, y, width and height. It is
    /// transparent elsewhere.
    base_rect: [i32; 4],
    overlay_origins: [[i32; 4]; MAX_PASS_OVERLAYS],
    /// The disjoint rects of output texels the pass writes, as x, y, width and height.
    rects: [[u32; 4]; MAX_PASS_RECTS],
    /// The first workgroup of each rect, four to an element.
    firsts: [[u32; 4]; MAX_PASS_RECTS / 4],
}

impl Multimerge {
    // A group composites at full precision before the rgba16float store rounds its pixels.
    fn group_len(overlays: &[crate::gpu::frame_graph::Raster]) -> usize {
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

    /// Disjoint groups can share a dispatch without losing an intermediate rounding step.
    fn pass_len(ready: &[crate::gpu::frame_graph::Raster], more: bool) -> usize {
        let mut len = Self::group_len(ready);
        while len < ready.len() {
            let end = len + Self::group_len(&ready[len..]);
            // The last group may still grow when the next layers arrive.
            if end == ready.len() && more {
                break;
            }
            if ready[len..end].iter().any(|next| {
                ready[..len].iter().any(|prior| {
                    !prior
                        .domain
                        .data_rect
                        .intersection(next.domain.data_rect)
                        .is_empty()
                })
            }) {
                break;
            }
            len = end;
        }
        len
    }

    /// The parts of `rect` outside `hole`.
    fn outside(rect: lumen_gpu::RectI, hole: lumen_gpu::RectI) -> [lumen_gpu::RectI; 4] {
        let empty = lumen_gpu::RectI::new(0, 0, 0, 0);
        let hole = rect.intersection(hole);
        if hole.is_empty() {
            return [rect, empty, empty, empty];
        }
        let (right, bottom) = (rect.x + rect.width as i32, rect.y + rect.height as i32);
        let (hole_right, hole_bottom) = (hole.x + hole.width as i32, hole.y + hole.height as i32);
        [
            lumen_gpu::RectI::new(rect.x, rect.y, rect.width, (hole.y - rect.y) as u32),
            lumen_gpu::RectI::new(
                rect.x,
                hole_bottom,
                rect.width,
                (bottom - hole_bottom) as u32,
            ),
            lumen_gpu::RectI::new(rect.x, hole.y, (hole.x - rect.x) as u32, hole.height),
            lumen_gpu::RectI::new(hole_right, hole.y, (right - hole_right) as u32, hole.height),
        ]
    }

    /// Disjoint rects covering `rects`, which this sorts. They are cut into bands at their top and
    /// bottom edges, and a span of a band continues the rect above it when that rect spans the same
    /// columns.
    fn disjoint(rects: &mut [lumen_gpu::RectI]) -> Vec<lumen_gpu::RectI> {
        let bottom = |rect: &lumen_gpu::RectI| rect.y + rect.height as i32;
        let right = |rect: &lumen_gpu::RectI| rect.x + rect.width as i32;
        // Rects in column order give each band's spans in column order.
        rects.sort_unstable_by_key(|rect| rect.x);
        let mut edges = Vec::with_capacity(2 * rects.len());
        edges.extend(rects.iter().flat_map(|rect| [rect.y, bottom(rect)]));
        edges.sort_unstable();
        edges.dedup();
        let mut done = Vec::with_capacity(2 * rects.len());
        let mut open: Vec<lumen_gpu::RectI> = Vec::with_capacity(rects.len());
        let mut below: Vec<lumen_gpu::RectI> = Vec::with_capacity(rects.len());
        for band in edges.windows(2) {
            let (top, end) = (band[0], band[1]);
            let mut close = |x0: i32, x1: i32| {
                let above = open
                    .iter()
                    .position(|rect| rect.x == x0 && right(rect) == x1 && bottom(rect) == top);
                below.push(match above {
                    Some(index) => {
                        let mut rect = open.swap_remove(index);
                        rect.height += (end - top) as u32;
                        rect
                    }
                    None => lumen_gpu::RectI::new(x0, top, (x1 - x0) as u32, (end - top) as u32),
                });
            };
            let mut span: Option<(i32, i32)> = None;
            for rect in rects
                .iter()
                .filter(|rect| rect.y <= top && bottom(rect) >= end)
            {
                span = match span {
                    Some((x0, x1)) if rect.x <= x1 => Some((x0, x1.max(right(rect)))),
                    Some((x0, x1)) => {
                        close(x0, x1);
                        Some((rect.x, right(rect)))
                    }
                    None => Some((rect.x, right(rect))),
                };
            }
            if let Some((x0, x1)) = span {
                close(x0, x1);
            }
            done.append(&mut open);
            std::mem::swap(&mut open, &mut below);
        }
        done.append(&mut open);
        done
    }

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
        let limits = cx.rec.device().limits();
        let mut ready = Vec::with_capacity(MAX_PASS_OVERLAYS);
        let mut bounds = first.domain.data_rect;
        // Only intermediate passes may grow beyond the compact domain used by downstream filters.
        let mut work = cx.domain_within(display, Some(bounds));
        let mut domain = work;
        // Passes alternate between two textures, made again whenever the domain they write
        // changes. Each holds the stack as of its last pass within the output texels it kept,
        // and that stack differs from the stack now only within the last pass's overlays. A
        // pass writes those, its own overlays, and the texels it keeps that it didn't hold:
        // those the layers so far reach, or all of them for the last pass.
        let empty = lumen_gpu::RectI::new(0, 0, 0, 0);
        let mut targets: [Option<(lumen_gpu::TexRef, lumen_gpu::RectI)>; 2] = [None; 2];
        let mut pass = 0;
        let mut current = first;
        let mut current_rect = first.domain.data_rect;
        let mut last: Vec<lumen_gpu::RectI> = Vec::with_capacity(MAX_PASS_OVERLAYS);
        let mut needed = Vec::with_capacity(2 * MAX_PASS_OVERLAYS + 4);
        loop {
            while ready.len() < MAX_PASS_OVERLAYS
                && let Some(&layer) = layers.next()
            {
                ready.push(cx.input(layer)?);
            }
            if ready.is_empty() {
                break;
            }
            let more = !layers.as_slice().is_empty();
            let count = Self::pass_len(&ready, more);
            let overlays = &ready[..count];
            let rect = overlays.iter().fold(empty, |union, overlay| {
                union.union(overlay.domain.data_rect)
            });
            bounds = bounds.union(rect);
            let exact = cx.domain_within(display, Some(bounds));
            let final_pass = !more && count == ready.len();
            let next = if final_pass {
                exact
            } else {
                if !work.data_rect.contains(exact.data_rect) {
                    let rect = Self::grown(
                        work.data_rect,
                        exact.data_rect,
                        display,
                        limits.max_texture_dimension_2d,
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
            let (tex, held) = *targets[pass % 2]
                .get_or_insert_with(|| (cx.storage_target(domain.storage_size), empty));
            // Canvas rects as output texels, out to whole workgroups.
            let output = lumen_gpu::RectI::from_size(domain.data_rect.size());
            let texels = |rect: lumen_gpu::RectI| {
                let rect = rect.intersection(domain.data_rect);
                if rect.is_empty() {
                    return empty;
                }
                let group = GROUP as i32;
                let x = rect.x - domain.data_rect.x;
                let y = rect.y - domain.data_rect.y;
                let (x0, y0) = (x.div_euclid(group), y.div_euclid(group));
                let x1 = (x + rect.width as i32 + group - 1).div_euclid(group);
                let y1 = (y + rect.height as i32 + group - 1).div_euclid(group);
                lumen_gpu::RectI::new(
                    x0 * group,
                    y0 * group,
                    ((x1 - x0) * group) as u32,
                    ((y1 - y0) * group) as u32,
                )
                .intersection(output)
            };
            let kept = if final_pass { output } else { texels(bounds) };
            needed.clear();
            needed.extend(Self::outside(kept, held));
            needed.extend(
                overlays
                    .iter()
                    .map(|overlay| texels(overlay.domain.data_rect)),
            );
            needed.extend(last.iter().map(|&rect| texels(rect)));
            needed.retain(|rect| !rect.is_empty());
            let mut changed = Self::disjoint(&mut needed);
            if changed.len() > MAX_PASS_RECTS {
                changed = vec![needed.iter().fold(empty, |union, &rect| union.union(rect))];
            }
            targets[pass % 2] = Some((tex, kept));
            last.clear();
            last.extend(overlays.iter().map(|overlay| overlay.domain.data_rect));
            pass += 1;
            let mut rects = [[0; 4]; MAX_PASS_RECTS];
            let mut firsts = [[0; 4]; MAX_PASS_RECTS / 4];
            let mut groups = 0;
            for (index, rect) in changed.iter().enumerate() {
                rects[index] = [rect.x as u32, rect.y as u32, rect.width, rect.height];
                firsts[index / 4][index % 4] = groups;
                groups += rect.width.div_ceil(GROUP) * rect.height.div_ceil(GROUP);
            }
            let mut overlay_origins = [[0; 4]; MAX_PASS_OVERLAYS];
            // Bindings past the pass's overlays are never read.
            let mut textures = [current.tex; MAX_PASS_OVERLAYS];
            for (index, overlay) in overlays.iter().enumerate() {
                let [x, y] = overlay.origin();
                overlay_origins[index] = [x, y, 0, 0];
                textures[index] = overlay.tex;
            }
            let uniform = cx.rec.uniform(&MultimergeUniforms {
                opacity: evaluated.opacity as f32,
                blend_mode: evaluated.blend_mode as u32,
                origin: [domain.data_rect.x, domain.data_rect.y],
                base_origin: current.origin(),
                count: overlays.len() as u32,
                rect_count: changed.len() as u32,
                base_rect: [
                    current_rect.x,
                    current_rect.y,
                    current_rect.width as i32,
                    current_rect.height as i32,
                ],
                overlay_origins,
                rects,
                firsts,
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
            if groups > 0 {
                // The workgroups are numbered in rows of a grid no wider than the device allows.
                let rows = groups.div_ceil(limits.max_compute_workgroups_per_dimension);
                let dispatch = lumen_gpu::Dispatch {
                    x: groups.div_ceil(rows),
                    y: rows,
                    z: 1,
                };
                cx.dispatch(program, &bindings, dispatch);
            }
            ready.drain(..count);
            current = crate::gpu::frame_graph::Raster {
                tex,
                domain,
                bounds: None,
                reduced: None,
            };
            current_rect = lumen_gpu::RectI::new(
                kept.x + domain.data_rect.x,
                kept.y + domain.data_rect.y,
                kept.width,
                kept.height,
            );
        }
        Ok(current)
    }

    fn magnification(&self) -> f64 {
        1.0
    }
}
