//! The taps `render_2d` averages a drawable over while it moves within the shutter.

use super::super::drawable::{GpuDrawableTransform, union_bounds};
use super::build::then;
use super::collect::{Motion, Offset, Offsets, Pose};
use crate::node::motion::{self, Lerp, ROUNDING_ERROR_FACTOR, Shutter};

/// A move of the canvas that carries the point `from` to `to`, turning by `angle` radians after
/// the linear map `stretch` about it. Between the shutter's ends the parts move linearly, so a
/// drawable that turns about its middle sweeps along its arc, and one whose scale changes sign
/// shrinks through nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sweep {
    from: [f64; 2],
    to: [f64; 2],
    angle: f64,
    /// Columns of the map before the turn.
    stretch: [[f64; 2]; 2],
    /// Columns of the turn after the stretch.
    linear: [[f64; 2]; 2],
}

impl Lerp for Sweep {
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Self::new(
            self.from,
            [0, 1].map(|axis| motion::lerp(self.to[axis], other.to[axis], t)),
            motion::lerp(self.angle, other.angle, t),
            [0, 1].map(|column| {
                [0, 1].map(|row| {
                    motion::lerp(self.stretch[column][row], other.stretch[column][row], t)
                })
            }),
        )
    }
}

/// The sine and cosine of `angle`, exactly for no turn.
fn sin_cos(angle: f64) -> (f64, f64) {
    if angle == 0.0 {
        (0.0, 1.0)
    } else {
        angle.sin_cos()
    }
}

/// `[x, y]` turned by `angle`.
fn turned([x, y]: [f64; 2], angle: f64) -> [f64; 2] {
    let (sin, cos) = sin_cos(angle);
    [cos * x - sin * y, sin * x + cos * y]
}

impl Sweep {
    fn new(from: [f64; 2], to: [f64; 2], angle: f64, stretch: [[f64; 2]; 2]) -> Self {
        let (sin, cos) = sin_cos(angle);
        Self {
            from,
            to,
            angle,
            stretch,
            linear: stretch.map(|[x, y]| [cos * x - sin * y, sin * x + cos * y]),
        }
    }

    /// The canvas move `delta`, taken about `from`, turning by its angle.
    fn of(delta: &Pose, from: [f64; 2]) -> Self {
        let (sin, cos) = sin_cos(delta.angle);
        let stretch = delta.transform.linear.map(|column| {
            let [x, y] = column.map(f64::from);
            [cos * x + sin * y, cos * y - sin * x]
        });
        let to = delta
            .transform
            .to_canvas(from.map(|value| value as f32))
            .map(f64::from);
        Self::new(from, to, delta.angle, stretch)
    }

    /// Whether it only moves the canvas, without turning or stretching it.
    fn translates(&self) -> bool {
        self.linear == [[1.0, 0.0], [0.0, 1.0]]
    }

    fn apply(&self, point: [f64; 2]) -> [f64; 2] {
        let [column_x, column_y] = self.linear;
        let [x, y] = [point[0] - self.from[0], point[1] - self.from[1]];
        [
            self.to[0] + column_x[0] * x + column_y[0] * y,
            self.to[1] + column_x[1] * x + column_y[1] * y,
        ]
    }

    /// `frame`, then this move.
    fn after(&self, frame: GpuDrawableTransform) -> GpuDrawableTransform {
        if self.translates() {
            let shift = [0, 1].map(|axis| (self.to[axis] - self.from[axis]) as f32);
            return frame.translated(shift);
        }
        then(
            frame,
            GpuDrawableTransform::affine(self.linear, self.apply([0.0, 0.0])),
        )
    }
}

/// A move and when in the shutter it is taken, from -1 at its open through 0 at the frame to 1
/// at its close.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tap {
    sweep: Sweep,
    time: f64,
}

impl Lerp for Tap {
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Self {
            sweep: self.sweep.lerp(&other.sweep, t),
            time: motion::lerp(self.time, other.time, t),
        }
    }
}

impl Tap {
    /// `offset` at this tap. Like a [`Sweep`], the offset turns by its placement's angle at the
    /// tap, and the rest of the map that places it moves linearly.
    fn offset(&self, offset: &Offset) -> [f64; 2] {
        let end = if self.time < 0.0 { 0 } else { 2 };
        let t = self.time.abs();
        let [frame, back] = unturned(offset, end);
        turned(
            [0, 1].map(|axis| motion::lerp(frame[axis], back[axis], t)),
            (offset.angles[end] - offset.angles[1]) * t,
        )
    }

    /// What `offsets` add up to at this tap.
    fn shift(&self, offsets: &Offsets) -> [f64; 2] {
        let [x, y] = self.offset(&offsets.first);
        offsets.second.map_or([x, y], |second| {
            let [dx, dy] = self.offset(&second);
            [x + dx, y + dy]
        })
    }
}

/// `offset` at the frame, and at the shutter's open (`end` 0) or close (`end` 2) turned back by
/// the angle its placement turns from the frame.
fn unturned(offset: &Offset, end: usize) -> [[f64; 2]; 2] {
    let turn = offset.angles[end] - offset.angles[1];
    [
        offset.at[1].map(f64::from),
        turned(offset.at[end].map(f64::from), -turn),
    ]
}

/// At most how far in canvas pixels `offsets` move a copy over the shutter, as [`Tap::shift`]
/// moves it: on either side of the frame, how far the unturned offset moves, plus the angle it
/// turns times the longest it is.
fn offset_travel(offsets: &Offsets) -> f64 {
    std::iter::once(&offsets.first)
        .chain(&offsets.second)
        .flat_map(|offset| {
            [0, 2].map(|end| {
                let [frame, back] = unturned(offset, end);
                let turn = (offset.angles[end] - offset.angles[1]).abs();
                let length = frame[0].hypot(frame[1]).max(back[0].hypot(back[1]));
                (back[0] - frame[0]).hypot(back[1] - frame[1]) + turn * length
            })
        })
        .sum()
}

/// The canvas moves that copies moving together within the shutter are averaged over.
pub(super) struct Taps {
    taps: Vec<Tap>,
}

impl Taps {
    pub(super) fn len(&self) -> usize {
        self.taps.len()
    }

    /// The transforms a copy placed by `frame` at the frame is averaged over.
    pub(super) fn after(
        &self,
        frame: GpuDrawableTransform,
    ) -> impl Iterator<Item = GpuDrawableTransform> {
        self.taps.iter().map(move |tap| tap.sweep.after(frame))
    }

    /// The transforms a copy placed by `frame` at the frame, which holds the second of `offsets`,
    /// is averaged over when it moves by each tap without its offset and then by its offset at
    /// that tap.
    pub(super) fn shifted_after(
        &self,
        frame: GpuDrawableTransform,
        offsets: Offsets,
    ) -> impl Iterator<Item = GpuDrawableTransform> {
        let unshifted = frame.translated(offsets.frame().map(|value| -value));
        self.taps.iter().map(move |tap| {
            let offset = tap.shift(&offsets).map(|value| value as f32);
            tap.sweep.after(unshifted).translated(offset)
        })
    }

    /// Canvas-space `[min_x, min_y, max_x, max_y]` around `bounds`, a box the copy covers at the
    /// frame, moved as [`Self::shifted_after`] moves a copy with `offsets`, widened by the
    /// single-precision rounding of the taps' maps.
    pub(super) fn bounds(&self, bounds: [f32; 4], offsets: Offsets) -> [f32; 4] {
        let [x0, y0, x1, y1] = bounds.map(f64::from);
        let [back_x, back_y] = offsets.frame().map(f64::from);
        let corners =
            [[x0, y0], [x1, y1], [x1, y0], [x0, y1]].map(|[x, y]| [x - back_x, y - back_y]);
        let moved = self.taps.iter().flat_map(|tap| {
            // A move that translates keeps the box's first two corners its lowest and highest.
            let corners = if tap.sweep.translates() {
                &corners[..2]
            } else {
                &corners[..]
            };
            let [x, y] = tap.shift(&offsets);
            corners.iter().map(move |corner| {
                let [moved_x, moved_y] = tap.sweep.apply(*corner);
                [moved_x + x, moved_y + y]
            })
        });
        let [min_x, min_y, max_x, max_y] = moved.fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[min_x, min_y, max_x, max_y], [x, y]| {
                [min_x.min(x), min_y.min(y), max_x.max(x), max_y.max(y)]
            },
        );
        let magnitude = [min_x, min_y, max_x, max_y]
            .iter()
            .fold(0.0_f64, |largest, value| largest.max(value.abs()));
        let pad = ROUNDING_ERROR_FACTOR * f64::from(f32::EPSILON) * magnitude;
        [min_x - pad, min_y - pad, max_x + pad, max_y + pad].map(|value| value as f32)
    }
}

/// The taps copies are averaged over, given the canvas `motion` they make over the shutter, the
/// canvas boxes `bounds` they cover where they are drawn without a shadow's offset, and the
/// `offsets` of those that are shadows. The moves are taken about the middle of the boxes, and
/// there is about a tap per canvas pixel that a corner of them travels, with the offset that
/// travels farthest. `None` when the boxes are not finite.
pub(super) fn taps<'o>(
    motion: &Motion,
    bounds: impl Iterator<Item = [f32; 4]>,
    offsets: impl Iterator<Item = &'o Offsets>,
) -> Option<Taps> {
    let [x0, y0, x1, y1] = bounds.reduce(union_bounds)?.map(f64::from);
    if ![x0, y0, x1, y1].iter().all(|value| value.is_finite()) {
        return None;
    }
    let from = [(x0 + x1) * 0.5, (y0 + y1) * 0.5];
    let [open, close] = motion.ends.map(|end| Sweep::of(&end, from));
    let frame = motion.frame.map_or_else(
        || Sweep::new(from, from, 0.0, [[1.0, 0.0], [0.0, 1.0]]),
        |frame| Sweep::of(&frame, from),
    );
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]];
    // Every point travels as far under moves that only translate.
    let travelling = if open.translates() && frame.translates() && close.translates() {
        &corners[..1]
    } else {
        &corners[..]
    };
    let shutter = Shutter {
        open: Tap {
            sweep: open,
            time: -1.0,
        },
        frame: Tap {
            sweep: frame,
            time: 0.0,
        },
        close: Tap {
            sweep: close,
            time: 1.0,
        },
    };
    let travel = shutter.travel(travelling, |tap, point| tap.sweep.apply(point))
        + offsets.map(offset_travel).fold(0.0, f64::max);
    Some(Taps {
        taps: shutter.taps_over(travel),
    })
}
