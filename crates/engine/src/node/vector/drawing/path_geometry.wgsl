// Path outlines measured from a pixel: the even-odd fill, its offset and feathered edge, and the
// trimmed and dashed stroke. `drawing.wgsl` declares the `params`, `path_points`, `path_bands`
// and `dash_length` it reads.

// Bits of `flags` in `PathPoint`; unrelated to the style bits in `VectorDrawable.flags`.
const POINT_END: u32 = 1u;
const POINT_CLOSED: u32 = 2u;
// The segment from the point is no edge of the fill, as coincident pieces of the outline
// cancel under the even-odd rule. It still counts toward the crossings, and is stroked.
const POINT_FILL_HIDDEN: u32 = 4u;
// The point starts a closed contour, so its closing segment runs on into it.
const POINT_CLOSED_START: u32 = 8u;

// Values of `VectorDrawable.stroke_cap` and `stroke_join`.
const CAP_ROUND: u32 = 0u;
const JOIN_ROUND: u32 = 0u;
const JOIN_MITER: u32 = 1u;

struct PathPoint {
    position: vec2<f32>,
    contour_start: u32,
    flags: u32,
    // Fraction of its contour's length at which the point lies.
    offset: f32,
    // Distance into the dash pattern at which the point lies, within one period. A contour's
    // first point holds it where the contour ends instead, after its closing segment.
    dash_phase: f32,
}

struct PathPoints {
    points: array<PathPoint>,
}

// A `(start, count)` pair per band, then one per grid cell from `grid_start`, then the first
// point index of each listed segment.
struct PathBands {
    values: array<u32>,
}

// Bits of a cell's count. The fill covers all or none of the cell, as `CELL_INSIDE` says, and
// the cell lists no fill edges.
const CELL_FILL_DECIDED: u32 = 0x80000000u;
const CELL_INSIDE: u32 = 0x40000000u;
const CELL_COUNT: u32 = 0x3fffffffu;

// Vector from the nearest point of segment `a`-`b` to `p`.
fn segment_offset(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    let ab = b - a;
    let length_squared = dot(ab, ab);
    let h = select(0.0, clamp(dot(p - a, ab) / length_squared, 0.0, 1.0), length_squared > 0.0);
    return p - (a + ab * h);
}

// Signed canvas distance from `p` to the stroke around segment `a`-`b`, all untransformed.
// Under uniform scale its caps are round, so the distance from the segment is exact.
// Otherwise this is the band between its caps' tangents: untransformed points scaled by
// `scale` keep their canvas distances, and there the band is a parallelogram measured
// exactly. Its caps are then measured separately, by `path_edges`. Inside, the deepest
// piece gives the depth, which matches the stroke's own near its edge.
fn stroke_band_distance(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, half_width: f32, scale: vec2<f32>) -> f32 {
    if (scale.x == scale.y) {
        return (length(segment_offset(p, a, b)) - half_width) * scale.x;
    }
    // Points of the band are `a + along * axis + across * side`, with `along` from 0 to 1
    // and `across` from -1 to 1.
    let pa = (p - a) * scale;
    let direction = b - a;
    let direction_length = length(direction);
    let normal = vec2<f32>(-direction.y, direction.x) / max(direction_length, 1e-20);
    let side = select(vec2<f32>(0.0), normal * half_width, direction_length > 0.0) * scale;
    let axis = direction * scale;
    let area = axis.x * side.y - axis.y * side.x;
    let safe_area = select(area, 1.0, area == 0.0);
    let along = (pa.x * side.y - pa.y * side.x) / safe_area;
    let across = (axis.x * pa.y - axis.y * pa.x) / safe_area;
    let inside = area != 0.0 && along >= 0.0 && along <= 1.0 && abs(across) <= 1.0;
    // Inside, the nearest of the band's four sides gives its depth. Outside, its ends lie
    // within the caps, so only the long side facing `p` can be nearer than they are.
    let depth = abs(area) * min(
        (1.0 - abs(across)) / max(length(axis), 1e-20),
        min(along, 1.0 - along) / max(length(side), 1e-20),
    );
    let facing = select(-side, side, across >= 0.0);
    let outside = length(segment_offset(pa, facing, axis + facing));
    return select(outside, -depth, inside);
}

// The fractions of a segment between which the trimmed stroke covers it, if it does, whether
// the stroke ends at its end, where no following segment starts with the cap, the distances
// into the dash pattern at which the segment starts and ends, and its length.
struct StrokeSpan {
    start: f32,
    end: f32,
    covered: bool,
    end_cap: bool,
    start_phase: f32,
    end_phase: f32,
    length: f32,
}

// The span of the segment from point `index`, `current`, to `next`.
fn stroke_span(index: u32, current: PathPoint, next: PathPoint, is_end: bool) -> StrokeSpan {
    let segment_end = select(next.offset, 1.0, is_end);
    let span = max(segment_end - current.offset, 0.000001);
    // Trim bounds beyond the segment clip nothing, even where `span` is too short to divide by.
    let start = select(
        clamp((params.trim_start - current.offset) / span, 0.0, 1.0),
        0.0,
        params.trim_start <= current.offset,
    );
    let end = select(
        clamp((params.trim_end - current.offset) / span, 0.0, 1.0),
        1.0,
        params.trim_end >= segment_end,
    );
    let next_is_open_end = is_open_end(next.flags);
    return StrokeSpan(
        start,
        end,
        segment_end >= params.trim_start && current.offset <= params.trim_end,
        end < 1.0 || is_end || next_is_open_end,
        select(current.dash_phase, params.dash_start_phase, index == current.contour_start),
        next.dash_phase,
        max(length(next.position - current.position), 1e-20),
    );
}

// The start and end along a segment of the dash at or before `distance` along it, in `xy`, and
// of the dash after it, in `zw`, where the segment starts `phase` into the pattern.
fn dashes_around(phase: f32, distance: f32) -> vec4<f32> {
    let shifted = phase + distance;
    var start = distance - (shifted - floor(shifted / params.dash_period) * params.dash_period);
    var index = 0u;
    loop {
        let next = start + dash_length(index) + dash_length(index + 1u);
        if (distance < next || index + 2u >= params.dash_count) {
            break;
        }
        start = next;
        index = index + 2u;
    }
    let next = start + dash_length(index) + dash_length(index + 1u);
    let following = select(index + 2u, 0u, index + 2u >= params.dash_count);
    return vec4<f32>(start, start + dash_length(index), next, next + dash_length(following));
}

// `dash` clipped to `span`, both `(start, end)` fractions of a segment, or an empty piece,
// whose start is past its end, where it misses the span.
fn dash_piece(dash: vec2<f32>, span: vec2<f32>) -> vec2<f32> {
    let piece = clamp(dash, vec2<f32>(span.x), vec2<f32>(span.y));
    return select(vec2<f32>(1.0, 0.0), piece, dash.y >= span.x && dash.x <= span.y);
}

// The fraction of segment `a`-`b` at which the stroke's disc, an ellipse in canvas pixels, comes
// nearest `p`, or the middle of the run of discs that cover `p`. As the disc slides along the
// segment, `p` moves along a line relative to its centre. That line comes nearest the ellipse
// beside `support`, its point farthest along the line's normal, and every chord parallel to the
// line is centred on the diameter through `support`.
fn nearest_fraction(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, half_width: f32, scale: vec2<f32>) -> f32 {
    let pa = (p - a) * scale;
    let axis = (b - a) * scale;
    let axis_length2 = max(dot(axis, axis), 1e-20);
    let normal = vec2<f32>(-axis.y, axis.x) * inverseSqrt(axis_length2);
    let radii = half_width * scale;
    let reach = max(length(radii * normal), 1e-20);
    let support = radii * radii * normal / reach;
    let side = clamp(dot(pa, normal) / reach, -1.0, 1.0);
    return (dot(pa, axis) - side * dot(support, axis)) / axis_length2;
}

// The pieces of segment `a`-`b` that the stroke draws and that can be nearest `p`, as
// `(start, end)` fractions of the segment in `xy` and `zw`, measured from `a`, or from `b`
// where `from_b`; empty ones start past their end.
struct StrokePieces {
    pieces: vec4<f32>,
    from_b: bool,
}

// Without dashes the pieces are the span. With them they are the dashes either side of the
// point of the span whose stroke comes nearest `p`: canvas distance from `p` is convex along
// the segment, so every other dash is farther than one of them. Dashes are measured from the
// end nearer `p`, so that they stay precise near either end of a long segment.
fn stroke_pieces(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, span: StrokeSpan, half_width: f32, scale: vec2<f32>) -> StrokePieces {
    let empty = vec2<f32>(1.0, 0.0);
    if (!span.covered) {
        return StrokePieces(vec4<f32>(empty, empty), false);
    }
    if (params.dash_count == 0u) {
        return StrokePieces(vec4<f32>(span.start, span.end, empty), false);
    }
    let from_b = dot(p - b, p - b) < dot(p - a, p - a);
    let near_span = select(vec2<f32>(span.start, span.end), 1.0 - vec2<f32>(span.end, span.start), from_b);
    let along = clamp(
        nearest_fraction(p, select(a, b, from_b), select(b, a, from_b), half_width, scale),
        near_span.x,
        near_span.y,
    );
    // From `b` the pattern runs backwards, so it is measured as the distance before `b`.
    let direction = select(1.0, -1.0, from_b);
    let dashes = dashes_around(
        select(span.start_phase, span.end_phase, from_b),
        direction * along * span.length,
    ) * direction / span.length;
    let first = select(dashes.xy, dashes.yx, from_b);
    let second = select(dashes.zw, dashes.wz, from_b);
    return StrokePieces(vec4<f32>(dash_piece(first, near_span), dash_piece(second, near_span)), from_b);
}

// The point at fraction `t` of segment `a`-`b`, measured from the end that `pieces` are.
fn piece_point(a: vec2<f32>, b: vec2<f32>, pieces: StrokePieces, t: f32) -> vec2<f32> {
    return select(mix(a, b, t), mix(b, a, t), pieces.from_b);
}

// Whether `flags` end an open contour, whose segment back to its start only closes the
// fill and is never stroked.
fn is_open_end(flags: u32) -> bool {
    return (flags & (POINT_END | POINT_CLOSED)) == POINT_END;
}

// Whether segment `a`-`b` can reach `p`.
fn segment_reaches(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> bool {
    return all(p >= min(a, b) - params.reach) && all(p <= max(a, b) + params.reach);
}

// Whether the stroke is drawn just before point `index`, at the end of the segment into it, and
// just after it, at the start of the segment from it. Both make the two segments meet in a join;
// otherwise each that draws there ends in a cap.
fn stroke_sides(index: u32, point: PathPoint) -> vec2<bool> {
    let starts = index == point.contour_start;
    // A contour's start is reached last, at the end of its closing segment, if it is closed.
    let before = select(point.offset, 1.0, starts);
    var sides = vec2<bool>(
        (!starts || (point.flags & POINT_CLOSED_START) != 0u) && before > params.trim_start && before <= params.trim_end,
        !is_open_end(point.flags) && point.offset >= params.trim_start && point.offset < params.trim_end,
    );
    if (params.dash_count > 0u) {
        let ending = dashes_around(point.dash_phase, 0.0).xy;
        let starting = dashes_around(select(point.dash_phase, params.dash_start_phase, starts), 0.0).xy;
        sides = sides & vec2<bool>(ending.x < 0.0 && ending.y >= 0.0, starting.x <= 0.0 && starting.y > 0.0);
    }
    return sides;
}

// Signed canvas distance from `p` to the stroke's disc, an ellipse in canvas pixels, at `centre`.
fn disc_distance(p: vec2<f32>, centre: vec2<f32>, half_width: f32, scale: vec2<f32>) -> f32 {
    return ellipse_distance((p - centre) * scale, vec2<f32>(half_width) * scale).distance;
}

// Signed canvas distance from `p` to the band `half_width` either side of the line from `start`
// to `end` along unit `direction`, all untransformed, with flat ends. Untransformed points scaled
// by `scale` keep their canvas distances, and there the band is a parallelogram measured exactly.
// An end that `open` marks runs on into a join, which with the next segment covers what is past
// it, so it bounds neither the depth inside nor the distance outside.
fn flat_band_distance(
    p: vec2<f32>,
    start: vec2<f32>,
    end: vec2<f32>,
    direction: vec2<f32>,
    half_width: f32,
    scale: vec2<f32>,
    open: vec2<bool>,
) -> f32 {
    let pa = (p - start) * scale;
    let axis = (end - start) * scale;
    let side = vec2<f32>(-direction.y, direction.x) * half_width * scale;
    let area = axis.x * side.y - axis.y * side.x;
    if (area == 0.0) {
        return 1000000.0;
    }
    let along = (pa.x * side.y - pa.y * side.x) / area;
    let across = (axis.x * pa.y - axis.y * pa.x) / area;
    if (along >= 0.0 && along <= 1.0 && abs(across) <= 1.0) {
        let ends = min(select(along, 1e30, open.x), select(1.0 - along, 1e30, open.y));
        return -abs(area) * min((1.0 - abs(across)) / length(axis), ends / length(side));
    }
    let facing = select(-side, side, across >= 0.0);
    var outside = length(segment_offset(pa, facing, axis + facing));
    if (along < 0.0 && !open.x) {
        outside = min(outside, length(segment_offset(pa, -side, side)));
    }
    if (along > 1.0 && !open.y) {
        outside = min(outside, length(segment_offset(pa, axis - side, axis + side)));
    }
    return outside;
}

// Signed canvas distance from `p` to the join at `corner` between a segment along unit `incoming`
// and one along unit `outgoing`. A round join is the stroke's disc. A miter or bevel is what it
// adds past the two segments' flat ends on the outer side of the turn: the quadrilateral from the
// corner through both outer corners to the miter's tip, or the triangle between them when the
// join bevels. Only its outer edges bound it, as the segments cover the others.
fn join_distance(p: vec2<f32>, corner: vec2<f32>, incoming: vec2<f32>, outgoing: vec2<f32>, half_width: f32, scale: vec2<f32>) -> f32 {
    if (params.stroke_join == JOIN_ROUND) {
        return disc_distance(p, corner, half_width, scale);
    }
    let turn = incoming.x * outgoing.y - incoming.y * outgoing.x;
    let outer = select(1.0, -1.0, turn < 0.0);
    let outer_in = vec2<f32>(incoming.y, -incoming.x) * outer;
    let outer_out = vec2<f32>(outgoing.y, -outgoing.x) * outer;
    let cosine = dot(incoming, outgoing);
    // The miter's length over the stroke's width is 1 / cos(θ / 2) for a turn by θ.
    let mitred = params.stroke_join == JOIN_MITER
        && (1.0 + cosine) * params.miter_limit * params.miter_limit >= 2.0;
    let tip = select((outer_in + outer_out) * 0.5, (outer_in + outer_out) / (1.0 + cosine), mitred);
    let q = (p - corner) * scale;
    let a = outer_in * half_width * scale;
    let t = tip * half_width * scale;
    let b = outer_out * half_width * scale;
    let winding = a.x * b.y - a.y * b.x;
    let inside = winding != 0.0
        && (a.x * q.y - a.y * q.x) * winding >= 0.0
        && ((t.x - a.x) * (q.y - a.y) - (t.y - a.y) * (q.x - a.x)) * winding >= 0.0
        && ((b.x - t.x) * (q.y - t.y) - (b.y - t.y) * (q.x - t.x)) * winding >= 0.0
        && (b.y * (q.x - b.x) - b.x * (q.y - b.y)) * winding >= 0.0;
    let edge = min(length(segment_offset(q, a, t)), length(segment_offset(q, t, b)));
    return select(edge, -edge, inside);
}

// Signed canvas distance from `p` to the pieces of the stroke of segment `a`-`b`, from point
// `index`, `current`, to point `next_index`, `next`, with the stroke's caps and joins. A piece
// ending at either end of the segment runs on into a join where the stroke goes on through that
// point, and the segment draws the join at `b`. A piece of no length is drawn only for a dash of
// no length, once: at a point between two segments, by the segment that starts there.
fn shaped_stroke_distance(
    p: vec2<f32>,
    index: u32,
    current: PathPoint,
    next_index: u32,
    next: PathPoint,
    pieces: StrokePieces,
    half_width: f32,
    scale: vec2<f32>,
) -> f32 {
    let a = current.position;
    let b = next.position;
    let segment_length = length(b - a);
    if (segment_length == 0.0) {
        return 1000000.0;
    }
    let direction = (b - a) / segment_length;
    let start_sides = stroke_sides(index, current);
    let joins_start = all(start_sides);
    var end_sides = stroke_sides(next_index, next);
    var after_index = select(next_index + 1u, next.contour_start, (next.flags & POINT_END) != 0u);
    var after = path_points.points[after_index];
    // A closed contour that returns to its start point ends in a segment of no length, which the
    // join passes over to the contour's first segment. An open contour that returns there ends.
    if ((next.flags & POINT_CLOSED) != 0u && all(after.position == b)) {
        end_sides.y = stroke_sides(after_index, after).y;
        after_index = select(after_index + 1u, after.contour_start, (after.flags & POINT_END) != 0u);
        after = path_points.points[after_index];
    }
    let joins_end = all(end_sides) && any(after.position != b);
    // A dash of no length that starts here is its own, not what a dash arriving here left clipped.
    let own_start = params.dash_count > 0u
        && all(dashes_around(select(current.dash_phase, params.dash_start_phase, index == current.contour_start), 0.0).xy == vec2<f32>(0.0));
    let arrived = start_sides.x && !own_start;
    let round_cap = params.stroke_cap == CAP_ROUND;
    var distance = 1000000.0;
    for (var piece_index = 0u; piece_index < 2u; piece_index = piece_index + 1u) {
        let piece = select(pieces.pieces.xy, pieces.pieces.zw, piece_index == 1u);
        let from_a = select(piece, 1.0 - piece.yx, pieces.from_b);
        let empty = from_a.x == from_a.y
            && ((from_a.x <= 0.0 && arrived) || (from_a.y >= 1.0 && !is_open_end(next.flags)));
        if (piece.x > piece.y || empty) {
            continue;
        }
        let open = vec2<bool>(from_a.x <= 0.0 && joins_start, from_a.y >= 1.0 && joins_end);
        let extension = select(vec2<f32>(params.cap_extension), vec2<f32>(0.0), open | vec2<bool>(round_cap));
        let start_along = from_a.x * segment_length - extension.x;
        let end_along = from_a.y * segment_length + extension.y;
        // A shadow shrunk by a negative spread can shorten a dash past nothing, and a dash of no
        // length draws only its caps.
        if (end_along < start_along || (end_along == start_along && !round_cap)) {
            continue;
        }
        let start = a + direction * start_along;
        let end = a + direction * end_along;
        distance = min(distance, flat_band_distance(p, start, end, direction, half_width, scale, open));
        if (round_cap && !open.x) {
            distance = min(distance, disc_distance(p, start, half_width, scale));
        }
        if (round_cap && !open.y) {
            distance = min(distance, disc_distance(p, end, half_width, scale));
        }
        if (open.y) {
            distance = min(distance, join_distance(p, b, direction, normalize(after.position - b), half_width, scale));
        }
    }
    return distance;
}

// Signed canvas distance from `p` to the stroke of the segments listed from `start` to `end`, with
// caps and joins other than round ones.
fn shaped_stroke(p: vec2<f32>, start: u32, end: u32, half_width: f32, scale: vec2<f32>) -> f32 {
    var distance = 1000000.0;
    for (var k = start; k < end; k = k + 1u) {
        let i = path_bands.values[k];
        let current = path_points.points[i];
        let is_end = (current.flags & POINT_END) != 0u;
        let next_index = select(i + 1u, current.contour_start, is_end);
        let next = path_points.points[next_index];
        if (is_open_end(current.flags) || !segment_reaches(p, current.position, next.position)) {
            continue;
        }
        let pieces = stroke_pieces(
            p,
            current.position,
            next.position,
            stroke_span(i, current, next, is_end),
            half_width,
            scale,
        );
        distance = min(
            distance,
            shaped_stroke_distance(p, i, current, next_index, next, pieces, half_width, scale),
        );
    }
    return distance;
}

fn fill_coverage(signed_distance: f32, inside: bool, edge_antialias: bool) -> f32 {
    return select(
        select(0.0, 1.0, inside),
        clamp(0.5 - signed_distance, 0.0, 1.0),
        edge_antialias,
    );
}

// Whether the fill is offset or feathered, which measures its edges untransformed.
fn fill_is_soft() -> bool {
    return params.fill_offset != 0.0 || params.fill_feather > 0.0;
}

// No edge within reach: deep inside or far outside the fill.
const SOFT_FILL_FAR: f32 = 1e30;

// Coverage of the fill moved out by `fill_offset` and faded over `fill_feather`, centred on
// its moved edge. Moving the edges by `r` adds or removes, along each of them, a capsule of
// untransformed radius `r` around it, so the moved edge is where the untransformed distance to
// the nearest edge is `r`.
//
// The fade is measured untransformed, from that distance. Antialiasing adds one canvas pixel
// to it, converted to untransformed pixels by the ratio of the untransformed to the canvas
// signed distance from the moved edge. Both distances depend only on the outline's shape, not
// on how it is divided, and change continuously, so the ratio does too away from the edge,
// and on the edge the distance it scales is 0. As the offset and feather go to 0, the canvas
// distance is the sharp fill's, so the coverage meets it.
fn soft_fill_coverage(edges: PathEdges, axis_scale: vec2<f32>, edge_antialias: bool) -> f32 {
    if (edges.past >= SOFT_FILL_FAR) {
        return select(0.0, 1.0, edges.inside);
    }
    let radius = abs(params.fill_offset);
    let toward = (params.fill_offset >= 0.0) != edges.inside;
    let local = select(edges.nearest + radius, edges.nearest - radius, toward);
    // Inside the capsules, the depth is never past the capsules' far side either, which bounds
    // it near the ends of edges and meets `past` across the original outline.
    let within = -min(edges.past, max(edges.depth, -edges.capsule));
    let canvas = select(edges.past, select(within, edges.capsule, edges.capsule > 0.0), toward);
    let local_signed = select(local, -local, edges.inside);
    let canvas_signed = select(canvas, -canvas, edges.inside);
    // Untransformed pixels per canvas pixel across the moved edge, within the transform's range.
    let ratio = local_signed / select(canvas_signed, 1.0, canvas_signed == 0.0);
    let longest = max(axis_scale.x, axis_scale.y);
    let shortest = max(min(axis_scale.x, axis_scale.y), 1e-20);
    let per_canvas = select(1.0 / longest, clamp(ratio, 1.0 / longest, 1.0 / shortest), canvas_signed != 0.0);
    let width = params.fill_feather + select(0.0, per_canvas, edge_antialias);
    if (width <= 0.0) {
        return select(0.0, 1.0, local_signed <= 0.0);
    }
    let t = clamp(0.5 - local_signed / width, 0.0, 1.0);
    // The fade eases in and out like a blurred edge as it widens past the antialiasing.
    return mix(t, t * t * (3.0 - 2.0 * t), params.fill_feather / width);
}

// Canvas-space distance to the nearest edge of the fill, the signed canvas-space distance
// to the nearest edge of the trimmed stroke (negative inside it), both within reach, and
// whether the point is inside the fill. A soft fill measures, instead of `full`, the
// untransformed distance to its nearest edge and, in canvas pixels: the signed distance to the
// nearest capsule around its edges, which is exact outside them; the distance past the nearest
// edge's capsule, on the side its edge moves away from; and `depth`, how far inside the
// capsules the point is, which `capsule` alone underestimates where they meet.
struct PathEdges {
    full: f32,
    stroke: f32,
    inside: bool,
    nearest: f32,
    capsule: f32,
    past: f32,
    depth: f32,
}

// Takes in a piece of the fill's edge whose capsule is `capsule` canvas pixels from the point,
// signed, whose capsule's far side, across the piece, is `past` from it, and inside whose
// capsule the point is at least `depth` deep.
fn soft_fill_piece(edges: PathEdges, capsule: f32, past: f32, depth: f32) -> PathEdges {
    var next = edges;
    next.capsule = min(next.capsule, capsule);
    next.past = min(next.past, past);
    next.depth = max(next.depth, depth);
    return next;
}

// Takes in the elliptical end, under non-uniform scale, of the capsule around a piece of the
// fill's edge that ends at `end`, unless it is too far to be nearer than the pieces so far. It
// only bounds the capsules: past an edge, the moved edge beside it is always nearer.
fn soft_fill_end(edges: PathEdges, p: vec2<f32>, end: vec2<f32>, radius: f32, scale: vec2<f32>) -> PathEdges {
    let q = (p - end) * scale;
    if (length(q) - radius * max(scale.x, scale.y) >= edges.capsule) {
        return edges;
    }
    let capsule = ellipse_distance(q, vec2<f32>(radius) * scale).distance;
    return soft_fill_piece(edges, capsule, SOFT_FILL_FAR, -SOFT_FILL_FAR);
}

// Whether `p` is inside the fill under the even-odd rule, counting the crossings of a ray from
// it toward +x with the segments listed in its band.
fn path_inside(p: vec2<f32>) -> bool {
    let band_position = (p.y - params.band_origin) * params.band_scale;
    if (band_position < 0.0 || band_position >= f32(params.band_count)) {
        return false;
    }
    let band = min(u32(band_position), params.band_count - 1u);
    let start = path_bands.values[params.band_start + band * 2u];
    let end = start + path_bands.values[params.band_start + band * 2u + 1u];
    var inside = false;
    for (var k = start; k < end; k = k + 1u) {
        let i = path_bands.values[k];
        let current = path_points.points[i];
        let is_end = (current.flags & POINT_END) != 0u;
        let a = current.position;
        let b = path_points.points[select(i + 1u, current.contour_start, is_end)].position;
        if ((a.y > p.y) != (b.y > p.y)) {
            let denominator = b.y - a.y;
            let safe_denominator = select(denominator, 0.000001, abs(denominator) < 0.000001);
            if (p.x < (b.x - a.x) * (p.y - a.y) / safe_denominator + a.x) {
                inside = !inside;
            }
        }
    }
    return inside;
}

// Measures only the segments listed in the grid cell containing `p`, which is relative to
// `params.position`, and takes the fill rule from its band unless the cell decides the fill.
// Segments beyond `params.reach` cannot cover the pixel. Fill edges are measured after they have
// been transformed to the canvas. The stroke is the union of a capsule around each
// segment, measured exactly in canvas pixels, so its caps and joins stay elliptical
// under non-uniform scale. With other caps or joins it is the union of each piece's flat band,
// its caps and its joins, each measured as exactly.
fn path_edges(transform: DrawableTransform, p: vec2<f32>, fill_enabled: bool, stroke_enabled: bool) -> PathEdges {
    var edges = PathEdges(
        1000000.0,
        1000000.0,
        false,
        SOFT_FILL_FAR,
        SOFT_FILL_FAR,
        SOFT_FILL_FAR,
        -SOFT_FILL_FAR,
    );
    let fill_radius = abs(params.fill_offset);
    let soft_fill = fill_is_soft();
    let canvas_p = drawable_vector_to_canvas(transform, p);
    let stroke_half_width = params.stroke_width * 0.5;
    let axis_scale = drawable_axis_scale(transform);
    let cell_position = (p - params.grid_origin) * params.grid_scale;
    if (any(cell_position < vec2<f32>(0.0)) || any(cell_position >= vec2<f32>(params.grid_size))) {
        return edges;
    }
    let cell = min(vec2<u32>(cell_position), params.grid_size - 1u);
    let entry = params.grid_start + 2u * (cell.y * params.grid_size.x + cell.x);
    let start = path_bands.values[entry];
    let cell_count = path_bands.values[entry + 1u];
    let end = start + (cell_count & CELL_COUNT);
    let fill_measured = fill_enabled && (cell_count & CELL_FILL_DECIDED) == 0u;
    if (fill_measured) {
        edges.inside = path_inside(p);
    } else {
        edges.inside = (cell_count & CELL_INSIDE) != 0u;
    }
    let trimmed_stroke_enabled = stroke_enabled && params.trim_start < params.trim_end;
    // A stroke's drawable has no fill, so other caps and joins take a loop of their own, which
    // leaves the registers the rest of this one needs as they are.
    if (!fill_enabled && trimmed_stroke_enabled && (params.stroke_cap != CAP_ROUND || params.stroke_join != JOIN_ROUND)) {
        edges.stroke = shaped_stroke(p, start, end, stroke_half_width, axis_scale);
        return edges;
    }
    var stroke_reaches = false;
    for (var k = start; k < end; k = k + 1u) {
        let i = path_bands.values[k];
        let current = path_points.points[i];
        let is_end = (current.flags & POINT_END) != 0u;
        let next = path_points.points[select(i + 1u, current.contour_start, is_end)];
        let a = current.position;
        let b = next.position;
        if (!segment_reaches(p, a, b)) {
            continue;
        }
        let fill_edge = fill_measured && (current.flags & POINT_FILL_HIDDEN) == 0u;
        if (fill_edge && soft_fill) {
            let nearest = segment_offset(p, a, b);
            let local_distance = length(nearest);
            edges.nearest = min(edges.nearest, local_distance);
            if (axis_scale.x == axis_scale.y) {
                let distance = local_distance * axis_scale.x;
                let width = fill_radius * axis_scale.x;
                edges = soft_fill_piece(edges, distance - width, distance + width, width - distance);
            } else {
                let distance = length(segment_offset((p - a) * axis_scale, vec2<f32>(0.0), (b - a) * axis_scale));
                let direction = b - a;
                let normal = vec2<f32>(-direction.y, direction.x) / max(length(direction), 1e-20);
                // Canvas pixels per untransformed pixel across the piece, so the capsule's sides
                // are `width` canvas pixels either side of it.
                let across = drawable_distance_scale(transform, normal);
                let width = fill_radius * across;
                // Beside the piece, the depth is measured across it, to the side of the capsule's
                // strip. Past its ends it is first-order from the end, but never past that side,
                // so pieces of one straight edge measure the depth the whole edge does. At the end
                // itself the direction from it is undefined, so the normal stands in.
                let strip = (fill_radius - abs(dot(p - a, normal))) * across;
                let along = dot(p - a, direction) / max(dot(direction, direction), 1e-20);
                let toward_end = select(nearest / local_distance, normal, local_distance == 0.0);
                let end_depth = (fill_radius - local_distance) * drawable_distance_scale(transform, toward_end);
                let depth = select(min(end_depth, strip), strip, along > 0.0 && along < 1.0);
                let band = stroke_band_distance(p, a, b, fill_radius, axis_scale);
                edges = soft_fill_piece(edges, band, distance + width, depth);
                if (fill_radius > 0.0) {
                    edges = soft_fill_end(edges, p, a, fill_radius, axis_scale);
                    edges = soft_fill_end(edges, p, b, fill_radius, axis_scale);
                }
            }
        } else if (fill_edge) {
            let canvas_a = drawable_vector_to_canvas(transform, a);
            let canvas_b = drawable_vector_to_canvas(transform, b);
            edges.full = min(edges.full, length(segment_offset(canvas_p, canvas_a, canvas_b)));
        }
        if (is_open_end(current.flags)) {
            continue;
        }
        if (!trimmed_stroke_enabled) {
            continue;
        }
        let pieces = stroke_pieces(
            p,
            a,
            b,
            stroke_span(i, current, next, is_end),
            stroke_half_width,
            axis_scale,
        );
        for (var piece_index = 0u; piece_index < 2u; piece_index = piece_index + 1u) {
            let piece = select(pieces.pieces.xy, pieces.pieces.zw, piece_index == 1u);
            if (piece.x <= piece.y) {
                let distance = stroke_band_distance(
                    p,
                    piece_point(a, b, pieces, piece.x),
                    piece_point(a, b, pieces, piece.y),
                    stroke_half_width,
                    axis_scale,
                );
                edges.stroke = min(edges.stroke, distance);
                stroke_reaches = true;
            }
        }
    }

    // Elliptical caps take a second pass, kept apart so their cost does not slow the first
    // for every path, and made only where they can still change the coverage. Each piece
    // adds the cap at its start, and the one at its end unless a solid stroke goes on into
    // the next segment there. A dash always adds both, as the next segment can round away a
    // piece of it that starts exactly there.
    if (stroke_reaches && axis_scale.x != axis_scale.y && edges.stroke > -0.5) {
        let cap = vec2<f32>(stroke_half_width) * axis_scale;
        for (var k = start; k < end; k = k + 1u) {
            let i = path_bands.values[k];
            let current = path_points.points[i];
            let is_end = (current.flags & POINT_END) != 0u;
            let next = path_points.points[select(i + 1u, current.contour_start, is_end)];
            let a = current.position;
            let b = next.position;
            if (is_open_end(current.flags) || !segment_reaches(p, a, b)) {
                continue;
            }
            let span = stroke_span(i, current, next, is_end);
            let pieces = stroke_pieces(p, a, b, span, stroke_half_width, axis_scale);
            for (var cap_index = 0u; cap_index < 4u; cap_index = cap_index + 1u) {
                let piece = select(pieces.pieces.xy, pieces.pieces.zw, cap_index >= 2u);
                let at_end = (cap_index & 1u) == 1u;
                let continues = params.dash_count == 0u && !span.end_cap;
                if (piece.x > piece.y || (at_end && piece.y >= 1.0 && continues)) {
                    continue;
                }
                let centre = piece_point(a, b, pieces, select(piece.x, piece.y, at_end));
                edges.stroke = min(edges.stroke, ellipse_distance((p - centre) * axis_scale, cap).distance);
            }
        }
    }
    return edges;
}
