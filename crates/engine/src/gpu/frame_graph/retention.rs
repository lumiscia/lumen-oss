//! Retention: which outputs the walk keeps across frames, for how long, and what drops them.
//!
//! [`Retention`] holds what the walk is inside while it records: static nodes, and nodes kept while
//! their models hold a pose or their params' values hold. The `FrameCx` methods here read a node
//! through what is kept and keep what it records.

use foldhash::HashSet;
use lumen_gpu::TextureDomain;

#[cfg(feature = "3d")]
use super::state::SourceIds;
use super::{
    FrameCx, MemoKey, Raster, RecordNode, SlotKey, Staticness,
    state::{Retained, Slot},
};
use crate::{
    error::RenderError,
    expr::{ExpressionValue, same_value},
    media::{AssetKind, MediaIdentity, MediaStore},
    node::{
        DelegateEvalContext, Node, NodeId, NodeKind, OutputPort, OutputRef,
        compositing::switch::{selected_layer, selected_layer_for_frame},
        required_input,
    },
    scope::FrameTime,
};

/// The frames a kept output stays correct for, and what it drew.
#[derive(Debug, Clone)]
pub(super) struct HoldTrack {
    /// Both ends included.
    frames: (f64, f64),
    models: Vec<String>,
}

impl HoldTrack {
    fn new() -> Self {
        Self {
            frames: (f64::NEG_INFINITY, f64::INFINITY),
            models: Vec::new(),
        }
    }

    fn narrow(&mut self, frames: (f64, f64)) {
        self.frames = (self.frames.0.max(frames.0), self.frames.1.min(frames.1));
    }

    fn contains(&self, frame: f64) -> bool {
        self.frames.0 <= frame && frame <= self.frames.1
    }

    /// Whether the output this tracked, recorded at `frame`, is kept: when the walk is not inside
    /// a static node, and it stays correct on this frame and on one either side of it, which
    /// `same_at` says of the params' values there.
    fn keeps(&self, frame: f64, at_root: bool, mut same_at: impl FnMut(f64) -> bool) -> bool {
        at_root
            && self.contains(frame)
            && neighbouring_frames(frame).any(|other| self.contains(other) && same_at(other))
    }
}

/// What recording a part of a node that its other outputs reuse in the same frame found out for
/// retention, which each reuse notes again.
#[cfg(feature = "3d")]
#[derive(Clone)]
pub(super) struct Shared {
    track: HoldTrack,
    read: SourceIds,
}

/// What the walk is inside that keeps outputs, as it records.
#[derive(Debug, Default)]
pub(super) struct Retention {
    /// How many static nodes the walk is inside, whose readers retain them rather than this.
    static_depth: u32,
    /// What the nodes that are static while their models hold a pose or their params' values hold,
    /// which the walk is inside, have found out so far, innermost last.
    holds: Vec<HoldTrack>,
}

impl Retention {
    /// Enters a node being recorded, static when `is_static`, and tracked while it holds when
    /// `tracked`.
    fn enter(&mut self, is_static: bool, tracked: bool) {
        self.static_depth += u32::from(is_static);
        if tracked {
            self.holds.push(HoldTrack::new());
        }
    }

    /// Leaves the node `enter` entered, with what was found while it was tracked.
    fn leave(&mut self, is_static: bool, tracked: bool) -> Option<HoldTrack> {
        self.static_depth -= u32::from(is_static);
        tracked.then(|| self.holds.pop()).flatten()
    }

    /// Whether the walk is inside no static node, so a static node recorded now keeps its own
    /// output.
    fn at_root(&self) -> bool {
        self.static_depth == 0
    }

    /// Whether what is recorded now ends up in a kept output.
    fn keeping(&self) -> bool {
        self.static_depth > 0 || !self.holds.is_empty()
    }

    /// Notes in the output being recorded that it reads one that holds on `track`'s frames.
    fn absorb(&mut self, track: &HoldTrack) {
        if let Some(outer) = self.holds.last_mut() {
            outer.narrow(track.frames);
            outer.models.extend(track.models.iter().cloned());
        }
    }

    /// Notes in the output being recorded that it reads the kept output `key`, which holds only
    /// on the frames the slot is correct on.
    fn hold_slot(&mut self, retained: &Retained, key: SlotKey) {
        let Some(track) = self.holds.last_mut() else {
            return;
        };
        if let Some(slot) = retained.slots.get(&key) {
            track.narrow(slot.frames);
            track.models.extend(slot.models.iter().cloned());
        }
    }

    #[cfg(feature = "3d")]
    fn drew_model(&mut self, retained: &mut Retained, id: &str) {
        if self.static_depth > 0 {
            retained.static_models.push(id.to_string());
        }
        if let Some(track) = self.holds.last_mut() {
            track.models.push(id.to_string());
        }
    }

    #[cfg(feature = "3d")]
    fn held_on(&mut self, frames: (f64, f64)) {
        if let Some(track) = self.holds.last_mut() {
            track.narrow(frames);
        }
    }

    /// Starts noting what an input read at another frame holds on, when something kept
    /// records it.
    fn enter_offset(&mut self) -> bool {
        let keeping = self.keeping();
        if keeping {
            self.holds.push(HoldTrack::new());
        }
        keeping
    }

    /// Notes what the input [`Self::enter_offset`] started holds on, `offset` frames away, as
    /// the frames of this one it holds on.
    fn leave_offset(&mut self, entered: bool, offset: f64) {
        if !entered {
            return;
        }
        let mut track = self.holds.pop().unwrap_or_else(HoldTrack::new);
        track.frames = (track.frames.0 - offset, track.frames.1 - offset);
        self.absorb(&track);
    }
}

/// The values the params reading the frame take that a node kept while they hold is recorded
/// with, by [`FrameCx::frame_values`].
enum FrameValues {
    /// Evaluated before recording, and in full at any other frame compared, as evaluating them
    /// can load fonts, which text measured or drawn afterwards may resolve to.
    Eager(Vec<ExpressionValue>),
    /// Those at a frame, evaluated only when and as far as a comparison needs them, as evaluating
    /// them has no effect beyond their values.
    Lazy(FrameTime),
}

impl FrameValues {
    /// Whether they are `values`.
    fn same(&self, cx: &FrameCx<'_>, node: NodeId, values: &[ExpressionValue]) -> bool {
        match self {
            Self::Eager(given) => same_values(given, values),
            Self::Lazy(frame) => cx.same_frame_values(node, *frame, values),
        }
    }
}

/// Whether `a` and `b` are the same values to every param, by [`same_value`].
fn same_values(a: &[ExpressionValue], b: &[ExpressionValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b))
}

/// The frames either side of `frame` among those a composition has.
fn neighbouring_frames(frame: f64) -> impl Iterator<Item = f64> {
    [frame.floor() + 1.0, frame.ceil() - 1.0]
        .into_iter()
        .filter(|other| *other >= 0.0)
}

/// The identity of what `media` serves for `source` as `kind`, if it serves anything.
fn source_identity(
    media: Option<&dyn MediaStore>,
    kind: AssetKind,
    source: &str,
) -> Option<MediaIdentity> {
    Some(media?.resolve(source, kind).ok()?.identity)
}

/// Whether what `media` serves for `source` as `kind` is no longer what was `seen`: another
/// identity, or there where it was missing or the other way round. A source that fails for any
/// other reason than being missing counts as changed, so that reading it again reports why.
pub(super) fn source_changed(
    media: Option<&dyn MediaStore>,
    kind: AssetKind,
    source: &str,
    seen: Option<&MediaIdentity>,
) -> bool {
    let Some(media) = media else {
        return seen.is_some();
    };
    match media.resolve(source, kind) {
        Ok(resolved) => Some(&resolved.identity) != seen,
        Err(error) => {
            let missing = error.failure().is_some_and(|failure| {
                matches!(failure.reason, crate::error::MediaReason::NotFound { .. })
            });
            !missing || seen.is_some()
        }
    }
}

impl FrameCx<'_> {
    /// Notes that the model, environment map or text mesh `id` was drawn, so that a kept output
    /// recording now keeps it.
    #[cfg(feature = "3d")]
    pub(crate) fn drew_model(&mut self, id: &str) {
        self.retention.drew_model(&mut self.st.retained, id);
    }

    /// Notes that the model being drawn holds one pose on `frames`, both ends included, which a
    /// kept output recording now can only be read on.
    #[cfg(feature = "3d")]
    pub(crate) fn held_on(&mut self, frames: (f64, f64)) {
        self.retention.held_on(frames);
    }

    /// Records what `read` reads at `frame` and returns to this frame. What it holds on, which
    /// the models it draws give in its own frames, is kept on the frames of this one it covers.
    pub(super) fn input_offset(
        &mut self,
        read: OutputRef,
        frame: FrameTime,
    ) -> crate::Result<Raster> {
        let here = std::mem::replace(&mut self.frame, frame);
        let entered = self.retention.enter_offset();
        let raster = self.input(read);
        self.retention
            .leave_offset(entered, frame.value() - here.value());
        self.frame = here;
        raster
    }

    /// What keeps `raster`, what `read` reads, the same from frame to frame, if anything.
    pub(crate) fn stable_raster(
        &self,
        read: OutputRef,
        raster: Raster,
    ) -> Option<crate::gpu::mips::Stable> {
        use crate::gpu::mips::Stable;
        let key = self.slot_key(read);
        if let Some(slot) = self.st.retained.slots.get(&key)
            && (slot.raster.tex == raster.tex || slot.full == Some(raster.tex))
        {
            return Some(Stable::Slot {
                graph: key.0,
                node: read.node,
                generation: slot.generation,
            });
        }
        self.st
            .media
            .textures
            .values()
            .find(|(tex, ..)| *tex == raster.tex)
            .and_then(|(.., key)| key.clone())
            .map(Stable::Image)
    }

    /// Records the required input `port` of `node_id` as is.
    pub(crate) fn required(
        &mut self,
        node_id: NodeId,
        port: &str,
        input: Option<OutputRef>,
    ) -> crate::Result<Raster> {
        self.input(required_input(node_id, port, input)?)
    }

    /// Records the required input `port` of `node_id` at its full display size.
    pub(crate) fn required_full(
        &mut self,
        node_id: NodeId,
        port: &str,
        input: Option<OutputRef>,
    ) -> crate::Result<Raster> {
        self.input_full(required_input(node_id, port, input)?)
    }

    /// [`Self::required`] for a reader that shows a reduced raster at its density.
    pub(crate) fn required_reduced(
        &mut self,
        node_id: NodeId,
        port: &str,
        input: Option<OutputRef>,
    ) -> crate::Result<Raster> {
        self.input_reduced(required_input(node_id, port, input)?)
    }

    /// [`Self::required_full`] for a reader that shows a reduced raster at its density.
    pub(crate) fn required_full_reduced(
        &mut self,
        node_id: NodeId,
        port: &str,
        input: Option<OutputRef>,
    ) -> crate::Result<Raster> {
        self.input_full_reduced(required_input(node_id, port, input)?)
    }

    /// [`Self::input_full`] for a reader that shows a reduced raster at its density. A reduced
    /// raster covers all of its texture already.
    pub(crate) fn input_full_reduced(&mut self, read: OutputRef) -> crate::Result<Raster> {
        let raster = self.input_reduced(read)?;
        if raster.reduced.is_some() {
            return Ok(raster);
        }
        self.full_frame_of(read, raster)
    }

    /// Records what `read` reads as is, for readers that read a raster through its domain. Fails
    /// on an image decoded at fewer texels than its pixels, which only the readers its decoded
    /// size was chosen for read.
    pub(crate) fn input(&mut self, read: OutputRef) -> crate::Result<Raster> {
        let raster = self.input_reduced(read)?;
        if raster.reduced.is_some() {
            return Err(RenderError::Internal {
                details: format!(
                    "node {} is an image decoded at fewer texels than its pixels, read by a \
                     node that reads texels as pixels",
                    read.node
                ),
            }
            .into());
        }
        Ok(raster)
    }

    /// Records what `read` reads as is, which may be an image decoded at fewer texels than the
    /// device pixels it covers (see [`Raster::reduced`]), for readers that sample it at its
    /// density.
    pub(crate) fn input_reduced(&mut self, read: OutputRef) -> crate::Result<Raster> {
        let node = self.scope.node(read.node).ok_or(RenderError::MissingNode {
            at: crate::error::At::node(read.node),
        })?;
        let port = node.canonical_port(read.port);
        self.time_node(node, |cx| cx.input_node(read.node, port, node))
    }

    /// Where what `read` reads is kept, under the output reads of it share.
    fn slot_key(&self, read: OutputRef) -> SlotKey {
        let port = self
            .scope
            .node(read.node)
            .map_or(read.port, |node| node.canonical_port(read.port));
        (self.scope.id, OutputRef::new(read.node, port))
    }

    /// Records output `port` of `node`, the node `node_id`, looking for what is kept of it first.
    /// Everything the node costs on the way, from checking the frame values it reads to keeping
    /// the output, is its own time.
    fn input_node(
        &mut self,
        node_id: NodeId,
        port: OutputPort,
        node: &NodeKind,
    ) -> crate::Result<Raster> {
        let graph = self.scope.id;
        let slot_key = (graph, OutputRef::new(node_id, port));
        let staticness = if self.settings.retain_static {
            self.staticness(node)
        } else {
            Staticness::Never
        };
        // A value that fails to evaluate fails recording, which reports it.
        let values = match staticness {
            Staticness::WhileEqual if self.pure_frame_values(node_id) => {
                Some(FrameValues::Lazy(self.frame))
            }
            Staticness::WhileEqual => self
                .frame_values(node_id, self.frame)
                .map(FrameValues::Eager),
            _ => Some(FrameValues::Eager(Vec::new())),
        };
        let (staticness, values) = match values {
            Some(values) => (staticness, values),
            None => (Staticness::Never, FrameValues::Eager(Vec::new())),
        };
        let is_static = staticness == Staticness::Always;
        let tracked = matches!(staticness, Staticness::WhileHeld | Staticness::WhileEqual);
        let frame = self.frame.value();
        if staticness != Staticness::Never
            && self.st.retained.slots.get(&slot_key).is_some_and(|slot| {
                slot.frames.0 <= frame
                    && frame <= slot.frames.1
                    && values.same(self, node_id, &slot.values)
            })
            && let Some(slot) = self.st.retained.slots.get_mut(&slot_key)
        {
            slot.last_used = self.st.tick;
            self.st.retained.skipped_passes += slot.passes;
            let raster = slot.raster;
            if self.retention.keeping() {
                self.st.retained.read_slot(slot_key);
            }
            self.retention.hold_slot(&self.st.retained, slot_key);
            return Ok(raster);
        }
        let key = ((graph, self.path, node_id), self.sample);
        let raster = match self.st.memo.get(&(key, port)) {
            Some((raster, read)) => {
                let raster = *raster;
                if let Some(track) = self.st.retained.held_memo.get(&(key, port)) {
                    self.retention.absorb(track);
                }
                if self.retention.keeping() {
                    self.st.retained.read_again(read);
                }
                raster
            }
            None => {
                let outer = self.depth;
                self.depth = outer.record(&self.scope, node_id)?;
                let passes = self.rec.pass_count();
                self.st.retained.start_recording();
                self.retention.enter(is_static, tracked);
                let raster = super::record_node(node, port, self);
                self.depth = outer;
                let track = self.retention.leave(is_static, tracked);
                let read = self.st.retained.finish_recording();
                let raster = raster?;
                let passes = (self.rec.pass_count() - passes) as u64;
                let mut kept = false;
                if is_static && self.retention.at_root() {
                    let frames = (f64::NEG_INFINITY, f64::INFINITY);
                    let models = std::mem::take(&mut self.st.retained.static_models);
                    self.retain(slot_key, raster, passes, frames, models, Vec::new());
                    kept = true;
                }
                if let Some(track) = track {
                    kept |= self.finish_hold(key, slot_key, raster, passes, track, values);
                }
                if kept {
                    self.st.retained.keep_sources(slot_key, &read);
                }
                self.st.memo.insert((key, port), (raster, read));
                raster
            }
        };
        Ok(raster)
    }

    /// Keeps `raster`, the output `key` names, for the `frames` it stays correct on while the
    /// params reading the frame take `values`, along with the `models` it drew.
    fn retain(
        &mut self,
        key: SlotKey,
        raster: Raster,
        passes: u64,
        frames: (f64, f64),
        models: Vec<String>,
        values: Vec<ExpressionValue>,
    ) {
        // A slot kept for other frames makes way.
        self.st.retained.replace(self.rec, key);
        self.rec.retain(raster.tex);
        let bytes = self.rec.texture_bytes(raster.tex);
        self.st.retained.bytes += bytes;
        self.st.retained.generation += 1;
        self.st.retained.slots.insert(
            key,
            Slot {
                raster,
                passes,
                full: None,
                last_used: self.st.tick,
                bytes,
                generation: self.st.retained.generation,
                frames,
                models,
                values,
                sources: Vec::new(),
            },
        );
        self.st.retained.pending.push(key);
    }

    /// Keeps `raster`, the output `slot_key` names just recorded with the params reading the frame
    /// at `values`, if it stays correct on this frame and on one either side of it too, and tells
    /// the output being recorded around it what it found. Returns whether it kept it.
    fn finish_hold(
        &mut self,
        key: MemoKey,
        slot_key: SlotKey,
        raster: Raster,
        passes: u64,
        track: HoldTrack,
        values: FrameValues,
    ) -> bool {
        let node = slot_key.1.node;
        self.retention.absorb(&track);
        let port = slot_key.1.port;
        self.st
            .retained
            .held_memo
            .insert((key, port), track.clone());
        let frame = self.frame.value();
        let at_root = self.retention.at_root();
        let mut evaluated = None;
        let kept = track.keeps(frame, at_root, |other| match &values {
            FrameValues::Eager(values) => self
                .frame_values(node, other.into())
                .is_some_and(|elsewhere| same_values(&elsewhere, values)),
            FrameValues::Lazy(at) => evaluated
                .get_or_insert_with(|| self.frame_values(node, *at))
                .as_ref()
                .is_some_and(|values| self.same_frame_values(node, other.into(), values)),
        });
        let values = match values {
            FrameValues::Eager(values) => Some(values),
            FrameValues::Lazy(_) => evaluated.flatten(),
        };
        if kept && let Some(values) = values {
            self.retain(slot_key, raster, passes, track.frames, track.models, values);
            return true;
        }
        false
    }

    /// The scene `walk` collects for `node_id`, walked once per path and sample of a frame for all
    /// the outputs of the node recorded from it. A recording after the first notes what the walk
    /// read, as the one that walked did.
    #[cfg(feature = "3d")]
    pub(crate) fn shared_scene_walk(
        &mut self,
        node_id: NodeId,
        walk: impl FnOnce(&mut Self) -> crate::Result<crate::node::scene::collect::Collected>,
    ) -> crate::Result<std::sync::Arc<crate::node::scene::collect::Collected>> {
        let key = ((self.scope.id, self.path, node_id), self.sample);
        if let Some((collected, shared)) = self.st.scene.walks.get(&key) {
            let collected = collected.clone();
            let shared = shared.clone();
            self.reuse_shared(&shared);
            return Ok(collected);
        }
        let (collected, shared) = self.record_shared(walk);
        let collected = std::sync::Arc::new(collected?);
        let walks = &mut self.st.scene.walks;
        walks.insert(key, (collected.clone(), shared));
        Ok(collected)
    }

    /// The colour and mattes `draw` records for `node_id`, drawn once per path and sample of a
    /// frame for both outputs. A recording after the first notes what the draw read, as the one
    /// that drew did.
    #[cfg(feature = "3d")]
    pub(crate) fn shared_scene_draw(
        &mut self,
        node_id: NodeId,
        draw: impl FnOnce(&mut Self) -> crate::Result<(Raster, Raster)>,
    ) -> crate::Result<(Raster, Raster)> {
        let key = ((self.scope.id, self.path, node_id), self.sample);
        if let Some((drawn, shared)) = self.st.scene.draws.get(&key) {
            let drawn = *drawn;
            let shared = shared.clone();
            self.reuse_shared(&shared);
            return Ok(drawn);
        }
        let (drawn, shared) = self.record_shared(draw);
        let drawn = drawn?;
        self.st.scene.draws.insert(key, (drawn, shared));
        Ok(drawn)
    }

    /// Records with `record` a part of a node that its other outputs reuse, noting what it holds
    /// on, drew and read for the output recording it, and returning that for the reuses.
    #[cfg(feature = "3d")]
    fn record_shared<T>(
        &mut self,
        record: impl FnOnce(&mut Self) -> crate::Result<T>,
    ) -> (crate::Result<T>, Shared) {
        // What is read while nothing kept records needs no note.
        let keeping = self.retention.keeping();
        if keeping {
            self.retention.holds.push(HoldTrack::new());
        }
        self.st.retained.start_recording();
        let recorded = record(self);
        let read = self.st.retained.finish_recording();
        let track = match keeping {
            true => self.retention.holds.pop().unwrap_or_else(HoldTrack::new),
            false => HoldTrack::new(),
        };
        self.retention.absorb(&track);
        (recorded, Shared { track, read })
    }

    /// Notes in the output being recorded what a part of its node recorded earlier in the frame
    /// found out, as reusing it reads what recording it did.
    #[cfg(feature = "3d")]
    fn reuse_shared(&mut self, shared: &Shared) {
        self.retention.absorb(&shared.track);
        if !self.retention.at_root() {
            let models = shared.track.models.iter().cloned();
            self.st.retained.static_models.extend(models);
        }
        if self.retention.keeping() {
            self.st.retained.read_again(&shared.read);
        }
    }

    /// The values that the params reading the frame take at `frame`: those of `node` and of each
    /// node it reads that is kept while they hold, in the same order on every frame. A hidden
    /// `merge_3d` gives only that it is hidden, and its inputs give none. A node that
    /// blurs its own motion adds their values at either end of its shutter, where it evaluates
    /// them too. `None` when one fails to evaluate.
    fn frame_values(&self, node: NodeId, frame: FrameTime) -> Option<Vec<ExpressionValue>> {
        let mut values = Vec::new();
        self.visit_frame_values(node, frame, &mut |value| {
            values.push(value);
            true
        })?;
        Some(values)
    }

    /// Whether [`Self::frame_values`] at `frame` are `values`, evaluating them only until one
    /// differs.
    fn same_frame_values(
        &self,
        node: NodeId,
        frame: FrameTime,
        values: &[ExpressionValue],
    ) -> bool {
        let mut next = values.iter();
        let same = self.visit_frame_values(node, frame, &mut |value| {
            next.next()
                .is_some_and(|expected| same_value(expected, &value))
        });
        same == Some(true) && next.next().is_none()
    }

    /// Gives `visit` the values [`Self::frame_values`] holds in order, until it returns false.
    /// Whether it took all of them, or `None` when one fails to evaluate first.
    fn visit_frame_values(
        &self,
        node: NodeId,
        frame: FrameTime,
        visit: &mut dyn FnMut(ExpressionValue) -> bool,
    ) -> Option<bool> {
        self.walk_held(node, |id, node, inputs| {
            #[cfg(feature = "3d")]
            if let NodeKind::Merge3d(merge) = node
                && !merge.visible(&self.expr_at(frame)).ok()?
            {
                // A merge that isn't visible reads nothing wired into it, and its own other params
                // aren't evaluated.
                return Some(visit(ExpressionValue::Boolean(false)));
            }
            if !self.own_values(id, frame, visit)? {
                return Some(false);
            }
            // A switch reads only the input it selects; its own values above hold the selection.
            match node {
                NodeKind::Switch(switch) => inputs.extend(
                    selected_layer_for_frame(switch, &self.expr_at(frame))
                        .ok()?
                        .and_then(|index| switch.layers.get(index))
                        .map(|layer| layer.node),
                ),
                NodeKind::Switch2d(switch) => inputs.extend(
                    selected_layer(
                        &switch.params,
                        &DelegateEvalContext::new(id, &self.expr_at(frame)),
                    )
                    .ok()?
                    .and_then(|index| switch.drawings.get(index))
                    .map(|drawing| drawing.node),
                ),
                _ => inputs.extend(
                    node.input_ports()
                        .into_iter()
                        .flatten()
                        .map(|input| input.node),
                ),
            }
            Some(true)
        })
    }

    /// Whether evaluating [`Self::frame_values`] of `node`, at any frame and however far, has no
    /// effect beyond the values: no param of a node they may be read from, whatever a merge's
    /// visibility or a switch's selection, can start another evaluation or measure text. Evaluates
    /// nothing, and walks the nodes once per composition, as what is kept while its values hold
    /// is decided once.
    fn pure_frame_values(&mut self, node: NodeId) -> bool {
        let key = (self.scope.id, node);
        if let Some(&pure) = self.st.pure_values.get(&key) {
            return pure;
        }
        let pure = self.walk_held(node, |_, node, inputs| {
            let mut reads_state = false;
            node.for_each_expression(&mut |expression| reads_state |= expression.reads_state());
            inputs.extend(
                node.input_ports()
                    .into_iter()
                    .flatten()
                    .map(|input| input.node),
            );
            Some(!reads_state)
        }) == Some(true);
        self.st.pure_values.insert(key, pure);
        pure
    }

    /// Walks `node` and the nodes it reads that are kept while their params' values hold, each
    /// once, depth first: `step` is given each with a list to add the inputs to follow to, of
    /// which only those kept while their values hold are followed, and says whether to go on.
    /// Whether the walk went through, or `None` when `step` or finding a node fails first.
    fn walk_held(
        &self,
        node: NodeId,
        mut step: impl FnMut(NodeId, &NodeKind, &mut Vec<NodeId>) -> Option<bool>,
    ) -> Option<bool> {
        let graph = self.scope.id;
        let (mut pending, mut inputs) = (vec![node], Vec::new());
        let mut seen = HashSet::default();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            if !step(id, self.scope.node(id)?, &mut inputs)? {
                return Some(false);
            }
            pending.extend(inputs.drain(..).filter(|input| {
                self.st.statics.get(&(graph, *input)) == Some(&Staticness::WhileEqual)
            }));
        }
        Some(true)
    }

    /// Gives `visit` the values the params of `id` itself that read the frame take at `frame`,
    /// which are evaluated again only once they may have changed, until it returns false.
    /// Whether it took all of them, or `None` when one fails to evaluate first.
    fn own_values(
        &self,
        id: NodeId,
        frame: FrameTime,
        visit: &mut dyn FnMut(ExpressionValue) -> bool,
    ) -> Option<bool> {
        let expr = self.expr_at(frame);
        let node = self.scope.node(id)?;
        let mut contexts = vec![expr];
        if self.analytic_motion_blur()
            && let Some(shutter) = node.analytic_shutter()
            && let Some(offset) =
                crate::node::motion::shutter_offset(shutter.eval(id, "motion_blur", &expr).ok()?)
        {
            contexts.extend([expr.at_subframe(-offset), expr.at_subframe(offset)]);
        }
        let (mut failed, mut taking) = (false, true);
        for expr in &contexts {
            node.for_each_expression(&mut |expression| {
                if !taking || !expression.is_frame_dependent() {
                    return;
                }
                match expression.evaluate(expr) {
                    Ok(value) => taking = visit(value),
                    Err(_) => failed = true,
                }
            });
        }
        (!failed).then_some(taking)
    }

    /// Records what `read` reads stored at its full display size, for readers that read texel for
    /// texel.
    pub(crate) fn input_full(&mut self, read: OutputRef) -> crate::Result<Raster> {
        let raster = self.input(read)?;
        self.full_frame_of(read, raster)
    }

    /// `raster`, what `read` reads, stored at its full display size.
    fn full_frame_of(&mut self, read: OutputRef, raster: Raster) -> crate::Result<Raster> {
        if raster.domain.is_full_frame() {
            return Ok(raster);
        }
        let slot_key = self.slot_key(read);
        let kept = |slot: &Slot| slot.raster.tex == raster.tex;
        if let Some(slot) = self.st.retained.slots.get(&slot_key)
            && kept(slot)
            && let Some(full) = slot.full
        {
            return Ok(Raster {
                tex: full,
                domain: TextureDomain::full_frame(raster.domain.display_size()),
                bounds: None,
                reduced: None,
            });
        }
        let full = self.full_frame(raster);
        if self.st.retained.slots.get(&slot_key).is_some_and(kept) {
            self.rec.retain(full.tex);
            let bytes = self.rec.texture_bytes(full.tex);
            self.st.retained.bytes += bytes;
            let slot = self.st.retained.slots.get_mut(&slot_key).expect("slot");
            slot.full = Some(full.tex);
            slot.bytes += bytes;
            if !self.st.retained.pending.contains(&slot_key) {
                self.st.retained.pending.push(slot_key);
            }
        }
        Ok(full)
    }

    /// How far `node` and everything it reads are static candidates. Walks its inputs depth first
    /// with a stack of its own, so a long chain of nodes can't run out of call stack.
    fn staticness(&mut self, node: &NodeKind) -> Staticness {
        let graph = self.scope.id;
        let mut pending = vec![node.id()];
        // Nodes whose inputs have been put on `pending`, which are decided when next reached.
        let mut entered = HashSet::default();
        while let Some(&id) = pending.last() {
            if self.st.statics.contains_key(&(graph, id)) {
                pending.pop();
                continue;
            }
            let candidate = self
                .scope
                .node(id)
                .filter(|node| !matches!(node, NodeKind::Clip(_) | NodeKind::TimeRemap(_)))
                .map(|node| (node, node.staticness(node.is_frame_dependent())))
                .filter(|(_, own)| *own != Staticness::Never);
            let Some((node, own)) = candidate else {
                self.st.statics.insert((graph, id), Staticness::Never);
                pending.pop();
                continue;
            };
            let inputs = node
                .input_ports()
                .into_iter()
                .flatten()
                .map(|input| input.node);
            if entered.insert(id) {
                let undecided = inputs
                    .clone()
                    .filter(|input| !self.st.statics.contains_key(&(graph, *input)));
                let before = pending.len();
                pending.extend(undecided);
                if pending.len() > before {
                    continue;
                }
            }
            // An input still undecided here is part of a cycle, which validation rejects.
            let result = inputs.into_iter().fold(own, |all, input| {
                all.and(
                    self.st
                        .statics
                        .get(&(graph, input))
                        .copied()
                        .unwrap_or(Staticness::Never),
                )
            });
            // A `motion_blur`, or a `render_2d` that blurs, draws its input at frames other than
            // this one, where the values its input is kept by aren't read.
            let result = match (node, result) {
                (NodeKind::MotionBlur(_), Staticness::WhileEqual) => Staticness::Never,
                (NodeKind::Render2d(render), Staticness::WhileEqual) if render.blurs_motion() => {
                    Staticness::Never
                }
                _ => result,
            };
            self.st.statics.insert((graph, id), result);
            pending.pop();
        }
        self.st
            .statics
            .get(&(graph, node.id()))
            .copied()
            .unwrap_or(Staticness::Never)
    }

    /// Notes that `source` was read as `kind` and had `identity`, so that what is kept of this
    /// frame is dropped once it has another. It counts while a kept output records, including one
    /// kept while its models hold a pose or its params' values hold; font families count whenever
    /// text names them, as text instances are kept across frames whatever reads them.
    pub(crate) fn read_source(
        &mut self,
        kind: AssetKind,
        source: &str,
        identity: Option<&MediaIdentity>,
    ) {
        let retained = &mut self.st.retained;
        if kind == AssetKind::Font {
            if !retained.fonts.contains_key(source) {
                retained.fonts.insert(source.to_string(), identity.cloned());
            }
        } else if self.retention.keeping() {
            retained.read((kind, source.to_string()), identity.cloned());
        }
    }

    /// Notes the font family text names, as [`Self::read_source`] does.
    pub(crate) fn note_font(&mut self, family: &str) {
        if !self.st.retained.fonts.contains_key(family) {
            let identity = source_identity(self.media, AssetKind::Font, family);
            self.read_source(AssetKind::Font, family, identity.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::MediaError;
    use crate::media::ResolvedMedia;

    /// Fails every source the way `failure` says.
    #[derive(Debug)]
    struct Failing(fn(&str) -> MediaError);

    impl MediaStore for Failing {
        fn resolve(&self, source: &str, _kind: AssetKind) -> Result<ResolvedMedia, MediaError> {
            Err(self.0(source))
        }
    }

    #[test]
    fn a_missing_source_that_starts_failing_another_way_counts_as_changed() {
        let changed = |store: &Failing, seen: Option<&MediaIdentity>| {
            source_changed(Some(store), AssetKind::Font, "Brand", seen)
        };
        let missing = Failing(|source| MediaError::source_not_found(source, "not served"));
        let unreadable = Failing(|source| MediaError::decode(source, "permission denied"));
        assert!(!changed(&missing, None));
        assert!(changed(&unreadable, None));
        let seen = MediaIdentity::of_key("brand");
        assert!(changed(&missing, Some(&seen)) && changed(&unreadable, Some(&seen)));
        assert!(!source_changed(None, AssetKind::Font, "Brand", None));
    }

    #[test]
    fn only_the_outermost_static_node_keeps_its_own_output() {
        let mut retention = Retention::default();
        retention.enter(true, false);
        retention.enter(true, false);
        retention.leave(true, false);
        assert!(!retention.at_root() && retention.keeping());
        retention.leave(true, false);
        assert!(retention.at_root() && !retention.keeping());
    }

    #[test]
    fn a_hold_is_kept_only_when_a_neighbouring_frame_holds_too() {
        let mut retention = Retention::default();
        retention.enter(false, true);
        retention.absorb(&HoldTrack {
            frames: (10.0, 20.0),
            models: Vec::new(),
        });
        let track = retention.leave(false, true).expect("tracked");
        assert!(track.keeps(15.0, true, |_| true));
        assert!(track.keeps(20.0, true, |other| other == 19.0));
        assert!(!track.keeps(15.0, true, |_| false));
        assert!(!track.keeps(15.0, false, |_| true));
        assert!(!track.keeps(21.0, true, |_| true));
        let single = HoldTrack {
            frames: (5.0, 5.0),
            models: Vec::new(),
        };
        assert!(!single.keeps(5.0, true, |_| true));
    }

    #[test]
    fn values_differ_by_their_bits() {
        let number = |value: f64| [ExpressionValue::Number(value)];
        assert!(!same_values(&number(0.0), &number(-0.0)));
        assert!(same_values(&number(f64::NAN), &number(f64::NAN)));
    }
}
