// The instanced shape pipeline: what every kind of shape shares. Each kind
// adds `quad_<name>` and `coverage_<name>`, and `kind.rs` appends the `quad`
// and `coverage` functions that pick one by the instance's kind.

struct Frame {
    // The target's size in pixels.
    size: vec2<f32>,
    // For atlas text: 1 if its coverage is corrected for gamma and
    // contrast, then the contrast.
    text: vec2<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

// One entry of the frame's clip table (see `clips::Entry`): what every clip
// open around a shape intersects to.
struct Clip {
    // A rectangle `[x0, y0, x1, y1]` in pixels.
    rect: vec4<f32>,
    // The map from pixels into the box's space, centred on the box: `[a, b,
    // c, d]`, then `[e, f]` and padding.
    linear: vec4<f32>,
    translation: vec4<f32>,
    // The box's half size, unused, then 1 if there is a box.
    shape: vec4<f32>,
    // The box's corner radii: top left, top right, bottom right, bottom
    // left (y down).
    radii: vec4<f32>,
    // A mask's blurred rectangle (see `soft_edge`): its half size, unused.
    blur: vec4<f32>,
    // Per corner, in the radii's order: its reach into the blurred
    // rectangle, its curve's exponent and the blur's peak.
    reach: vec4<f32>,
    exponent: vec4<f32>,
    peak: vec4<f32>,
    // The stretch from the box's space into the blur's, one over the
    // blur's standard deviation, and the rectangle's shorter side.
    soft: vec4<f32>,
    // Unused, 1 if inverted, the opacity, and 1 if blurred. A clip is
    // `(0, 0, 1, 0)`.
    paint: vec4<f32>,
}

// Entry 0 clips nothing.
@group(0) @binding(1) var<storage, read> clips: array<Clip>;

// One gradient fill (see `gradients::Record`).
struct Gradient {
    // The map from the box's space into the gradient's: `[a, b, c, d]`,
    // then `[e, f]` and padding.
    linear: vec4<f32>,
    translation: vec4<f32>,
    // Linear: start, end. Radial: centre, start radius, end radius. Sweep:
    // centre, start angle, end angle.
    geometry: vec4<f32>,
    // The kind, extend mode and straight-alpha flag, one byte each; the
    // first stop; how many stops; one more than the record under this one,
    // or zero.
    info: vec4<u32>,
}

// A straight sRGB colour and, in `offset.x`, where it is along the gradient.
struct Stop {
    color: vec4<f32>,
    offset: vec4<f32>,
}

@group(0) @binding(2) var<storage, read> gradients: array<Gradient>;
@group(0) @binding(3) var<storage, read> stops: array<Stop>;

// Set in an instance's shape word when its fill word is a gradient record.
const GRADIENT_FILL: u32 = 0x8000u;

const GRADIENT_LINEAR: u32 = 0u;
const GRADIENT_RADIAL: u32 = 1u;
const EXTEND_REPEAT: u32 = 1u;
const EXTEND_REFLECT: u32 = 2u;
const TAU: f32 = 6.283185307179586;

// How a sharp box's stroke meets at its corners (see `instance::Corner`).
const CORNER_SHARP: u32 = 0u;
const CORNER_ROUND: u32 = 1u;

// How far past a shape's edge the quad reaches, in pixels, so the
// antialiased edge is covered.
const EDGE_PIXELS: f32 = 1.5;

// One instance, as a kind's functions see it.
struct Shape {
    // The box, `[x0, y0, x1, y1]`: an instance's is centred on the origin,
    // from the half size it holds.
    geometry: vec4<f32>,
    // Corner radii in the order above; a shadow's blur in the first.
    radii: vec4<f32>,
    stroke_width: f32,
    kind: u32,
    corner: u32,
    // The instance's stroke word: a box's stroke colour, a shadow's record.
    data: u32,
}

// A parallelogram covering a shape in its own space: a corner and two edges.
struct Quad {
    origin: vec2<f32>,
    u: vec2<f32>,
    v: vec2<f32>,
}

// How much of the pixel the fill and the stroke cover, 0 to 1.
struct Coverage {
    fill: f32,
    stroke: f32,
}

// Where one pixel's neighbours are in the shape's own space: one pixel right
// and one pixel down. Taken from the smooth local position, never from a
// distance, whose rate of change jumps at sharp corners.
struct Footprint {
    right: vec2<f32>,
    down: vec2<f32>,
}

// How many of the shape's units one pixel spans along a unit `direction`
// (the length of the screen gradient of the distance along it). Measured
// along each edge's own normal, it is right under rotation and non-uniform
// scale. Against Vello this matches better than the pixel square's extent
// along the normal (`docs/render.md`).
fn units_along(f: Footprint, direction: vec2<f32>) -> f32 {
    return max(length(vec2(dot(f.right, direction), dot(f.down, direction))), 1e-6);
}

// Coverage by the inside of an edge `distance` units away (negative inside)
// whose normal is `normal`.
fn edge(distance: f32, normal: vec2<f32>, f: Footprint) -> f32 {
    return clamp(0.5 - distance / units_along(f, normal), 0.0, 1.0);
}


// Coverage, along one axis, by the band [-half, half] around 0 of a pixel
// centred at `at`: the overlap of the two intervals, exact for any width.
fn slab(at: f32, half: f32, units: f32) -> f32 {
    let centre = at / units;
    let reach = max(half, 0.0) / units;
    return clamp(centre + 0.5, -reach, reach) - clamp(centre - 0.5, -reach, reach);
}

// Coverage by a box of `half` size centred at the origin of the frame
// `x_axis`, `y_axis`: the product of each axis's coverage, exact when the
// box lines up with the pixel grid.
fn box_coverage(
    p: vec2<f32>,
    half: vec2<f32>,
    f: Footprint,
    x_axis: vec2<f32>,
    y_axis: vec2<f32>,
) -> f32 {
    return slab(dot(p, x_axis), half.x, units_along(f, x_axis))
        * slab(dot(p, y_axis), half.y, units_along(f, y_axis));
}

// The distance to a box of `half` size with corners of `radius`, centred at
// the origin (negative inside), and the outline's normal nearest `p` (its
// sign doesn't matter to coverage).
struct BoxEdge {
    distance: f32,
    normal: vec2<f32>,
}

// The value of `v` (one per corner: top left, top right, bottom right,
// bottom left, y down) for the corner in `p`'s quarter of a box centred at
// the origin.
fn quadrant(p: vec2<f32>, v: vec4<f32>) -> f32 {
    if p.x < 0.0 {
        return select(v.w, v.x, p.y < 0.0);
    }
    return select(v.z, v.y, p.y < 0.0);
}

// `edge` cut by the arc of the corner at `corner`, `inwards` from which is
// the box, with `radius`, where `p` is in that corner's square: past the
// arc there is outside. Inside the square the arc is nearer than any
// edge, so the larger distance is the arc's.
fn corner_cut(edge: BoxEdge, p: vec2<f32>, corner: vec2<f32>, inwards: vec2<f32>, radius: f32) -> BoxEdge {
    let centre = corner + inwards * radius;
    let away = p - centre;
    if radius > 0.0 && away.x * inwards.x < 0.0 && away.y * inwards.y < 0.0 {
        let distance = length(away) - radius;
        if distance > edge.distance {
            return BoxEdge(distance, away / max(length(away), 1e-6));
        }
    }
    return edge;
}

// The distance to a box of `half` size centred at the origin with a radius
// per corner (`quadrant`'s order), and the outline's normal nearest `p`.
// The sharp box, cut by each corner's arc: exact for radii fitted as CSS
// fits them (`RoundedBox`), where a corner can span more than its quarter
// and two opposite corners' squares can overlap.
fn rounded_corners(p: vec2<f32>, half: vec2<f32>, radii: vec4<f32>) -> BoxEdge {
    var edge = rounded_box(p, half, 0.0);
    edge = corner_cut(edge, p, -half, vec2(1.0, 1.0), radii.x);
    edge = corner_cut(edge, p, vec2(half.x, -half.y), vec2(-1.0, 1.0), radii.y);
    edge = corner_cut(edge, p, half, vec2(-1.0, -1.0), radii.z);
    edge = corner_cut(edge, p, vec2(-half.x, half.y), vec2(1.0, -1.0), radii.w);
    return edge;
}

fn rounded_box(p: vec2<f32>, half: vec2<f32>, radius: f32) -> BoxEdge {
    let q = abs(p) - half + vec2(radius);
    let distance = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    var normal: vec2<f32>;
    if q.x > 0.0 && q.y > 0.0 {
        normal = normalize(q);
    } else if q.x > q.y {
        normal = vec2(1.0, 0.0);
    } else {
        normal = vec2(0.0, 1.0);
    }
    return BoxEdge(distance, normal);
}

struct Instance {
    @builtin(vertex_index) corner: u32,
    // The affine `[a, b, c, d, e, f]`: x' = a x + c y + e, y' = b x + d y + f.
    @location(0) linear: vec4<f32>,
    @location(1) translation: vec2<f32>,
    // The box's half size; the box is centred on the origin.
    @location(2) half: vec2<f32>,
    @location(3) radii: vec4<f32>,
    @location(4) stroke_width: f32,
    @location(5) fill: u32,
    @location(6) stroke: u32,
    @location(7) shape: u32,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    // The point in the shape's own space.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) half: vec2<f32>,
    @location(2) @interpolate(flat) radii: vec4<f32>,
    @location(3) @interpolate(flat) fill: u32,
    @location(4) @interpolate(flat) stroke: u32,
    @location(5) @interpolate(flat) shape: u32,
    // The point in the gradient's space, for a gradient fill (the top
    // one's, of several): an affine map of `local`, so interpolating it is
    // exact.
    @location(6) gradient: vec2<f32>,
    @location(7) @interpolate(flat) stroke_width: f32,
}

fn unpack_shape(half: vec2<f32>, radii: vec4<f32>, stroke_width: f32, shape: u32, data: u32) -> Shape {
    return Shape(vec4(-half, half), radii, stroke_width, shape & 0xffu, (shape >> 8u) & 0x7fu, data);
}

fn direction(edge: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let length = length(edge);
    return select(fallback, edge / length, length > 0.0);
}

// `local`, a point in the shape's space, in that of gradient record
// `index`.
fn to_gradient(index: u32, local: vec2<f32>) -> vec2<f32> {
    let g = gradients[index];
    return g.linear.xy * local.x + g.linear.zw * local.y + g.translation.xy;
}

@vertex
fn vs_main(instance: Instance) -> Varyings {
    let s = unpack_shape(
        instance.half,
        instance.radii,
        instance.stroke_width,
        instance.shape,
        instance.stroke,
    );
    let column_x = instance.linear.xy;
    let column_y = instance.linear.zw;

    // Grow the quad by the edge band, converted from pixels to the shape's
    // space by its smaller scale so it covers every direction.
    let shape_quad = quad(s);
    let pixels_per_unit = max(min(length(column_x), length(column_y)), 1e-6);
    let margin = EDGE_PIXELS / pixels_per_unit;
    let u = direction(shape_quad.u, vec2(1.0, 0.0));
    let v = direction(shape_quad.v, vec2(0.0, 1.0));
    let origin = shape_quad.origin - (u + v) * margin;
    let edge_u = shape_quad.u + u * 2.0 * margin;
    let edge_v = shape_quad.v + v * 2.0 * margin;

    // Corners 0..4 as a triangle strip.
    let at = vec2(f32(instance.corner & 1u), f32(instance.corner >> 1u));
    let local = origin + edge_u * at.x + edge_v * at.y;
    let pixel = column_x * local.x + column_y * local.y + instance.translation;
    let clip = vec2(pixel.x / frame.size.x * 2.0 - 1.0, 1.0 - pixel.y / frame.size.y * 2.0);

    var out: Varyings;
    out.position = vec4(clip, 0.0, 1.0);
    out.local = local;
    out.half = instance.half;
    out.radii = instance.radii;
    out.stroke_width = instance.stroke_width;
    out.fill = instance.fill;
    out.stroke = instance.stroke;
    out.shape = instance.shape;
    out.gradient = vec2(0.0);
    if (instance.shape & GRADIENT_FILL) != 0u {
        out.gradient = to_gradient(instance.fill, local);
    }
    return out;
}

// `t` brought into 0..1 by the gradient's extend mode, as Vello extends it.
fn extended(t: f32, extend: u32) -> f32 {
    switch extend {
        case EXTEND_REPEAT: {
            return fract(t);
        }
        case EXTEND_REFLECT: {
            return abs(t - 2.0 * round(0.5 * t));
        }
        default: {
            return clamp(t, 0.0, 1.0);
        }
    }
}

fn premultiplied(color: vec4<f32>) -> vec4<f32> {
    return vec4(color.rgb * color.a, color.a);
}

// The colour `t` along the stops `first..first + count`, premultiplied:
// interpolated premultiplied, or straight and then premultiplied.
fn stop_color(first: u32, count: u32, t: f32, straight: bool) -> vec4<f32> {
    var below = stops[first];
    if t <= below.offset.x {
        return premultiplied(below.color);
    }
    for (var i = 1u; i < count; i += 1u) {
        let above = stops[first + i];
        if t <= above.offset.x {
            let span = above.offset.x - below.offset.x;
            let along = select((t - below.offset.x) / span, 1.0, span <= 0.0);
            if straight {
                return premultiplied(mix(below.color, above.color, along));
            }
            return mix(premultiplied(below.color), premultiplied(above.color), along);
        }
        below = above;
    }
    return premultiplied(below.color);
}

// The premultiplied colour of gradient record `index` at `point`, in the
// gradient's space.
fn gradient_color(index: u32, point: vec2<f32>) -> vec4<f32> {
    let g = gradients[index];
    let kind = g.info.x & 0xffu;
    var t: f32;
    if kind == GRADIENT_LINEAR {
        let along = g.geometry.zw - g.geometry.xy;
        t = dot(point - g.geometry.xy, along) / dot(along, along);
    } else if kind == GRADIENT_RADIAL {
        t = (length(point - g.geometry.xy) - g.geometry.z) / (g.geometry.w - g.geometry.z);
    } else {
        // Sweep: the angle from the centre in turns, 0 along +x.
        let from_centre = point - g.geometry.xy;
        let turns = fract(atan2(from_centre.y, from_centre.x) / TAU + 1.0);
        t = (turns * TAU - g.geometry.z) / (g.geometry.w - g.geometry.z);
    }
    let extend = (g.info.x >> 8u) & 0xffu;
    let straight = ((g.info.x >> 16u) & 0xffu) != 0u;
    return stop_color(g.info.y, g.info.z, extended(t, extend), straight);
}

// The premultiplied colour of gradient record `top`, at `point` in its
// space, over those under it, at `local` in the shape's. Blended before the
// shape's coverage is applied, so its edge cuts them as one.
fn gradients_color(top: u32, point: vec2<f32>, local: vec2<f32>) -> vec4<f32> {
    var color = gradient_color(top, point);
    var under = gradients[top].info.w;
    while under != 0u && color.a < 1.0 {
        let index = under - 1u;
        color += gradient_color(index, to_gradient(index, local)) * (1.0 - color.a);
        under = gradients[index].info.w;
    }
    return color;
}

// Vello's approximation of the error function (`fine.wgsl`).
fn erf7(x: f32) -> f32 {
    let y = clamp(x * 1.1283791671, -100.0, 100.0);
    let yy = y * y;
    let z = y + (0.24295 + (0.03395 + 0.0104 * yy) * yy) * (y * yy);
    return z / sqrt(1.0 + z * z);
}

// The coverage of a mask's blurred rounded rectangle at `p`, in the box's
// space: Vello's closed form (`fine.wgsl`, Apache-2.0 OR MIT, after
// https://raphlinus.github.io/graphics/2020/04/21/blurred-rounded-rects.html),
// with the terms of the corner in `p`'s quarter, each computed once per
// clip on the CPU (`clips::soft_edge`).
fn soft_edge(p: vec2<f32>, clip: Clip) -> f32 {
    let at = p * clip.soft.xy;
    let reach = quadrant(at, clip.reach);
    let exponent = quadrant(at, clip.exponent);
    let q = abs(at) - (clip.blur.xy - vec2(reach));
    let outside = max(q, vec2(0.0));
    let d_pos = pow(pow(outside.x, exponent) + pow(outside.y, exponent), 1.0 / exponent);
    let d_neg = min(max(q.x, q.y), 0.0);
    let d = d_pos + d_neg - reach;
    let inverse = clip.soft.z;
    return quadrant(at, clip.peak) * (erf7(inverse * (clip.soft.w + d)) - erf7(inverse * d));
}

// How much of the pixel centred at `at` lies inside `clip`. Against its
// rectangle exact per axis, so a clip on pixel edges cuts sharply and one
// between them, such as a wipe in motion, fades its edge; against its box
// antialiased like a shape's edge, then softened, inverted and faded if
// it's a mask's.
fn clip_coverage(at: vec2<f32>, clip: Clip) -> f32 {
    let inside = clamp(min(at + 0.5, clip.rect.zw) - max(at - 0.5, clip.rect.xy), vec2(0.0), vec2(1.0));
    var coverage = inside.x * inside.y;
    if clip.shape.w != 0.0 {
        let p = clip.linear.xy * at.x + clip.linear.zw * at.y + clip.translation.xy;
        let outline = rounded_corners(p, clip.shape.xy, clip.radii);
        // The map is affine: a pixel's step is its columns.
        let footprint = Footprint(clip.linear.xy, clip.linear.zw);
        // A mask's box is its bounds, which cut a hard axis; its blurred
        // rectangle softens the others.
        var shown = edge(outline.distance, outline.normal, footprint);
        if clip.paint.w != 0.0 {
            shown *= soft_edge(p, clip);
        }
        if clip.paint.y != 0.0 {
            shown = 1.0 - shown;
        }
        coverage *= shown * clip.paint.z;
    }
    return coverage;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let s = unpack_shape(in.half, in.radii, in.stroke_width, in.shape, in.stroke);
    // Derivatives are taken here, outside the per-kind branches, where
    // control flow is uniform.
    let footprint = Footprint(dpdx(in.local), dpdy(in.local));
    let covered = coverage(in.local, s, footprint);
    let stroke_coverage = select(0.0, covered.stroke, s.stroke_width > 0.0);
    // Colours are premultiplied, so coverage scales all four channels.
    var fill = unpack4x8unorm(in.fill);
    if (in.shape & GRADIENT_FILL) != 0u {
        fill = gradients_color(in.fill, in.gradient, in.local);
    }
    fill *= covered.fill;
    let stroke = unpack4x8unorm(in.stroke) * stroke_coverage;
    // The stroke over the fill, as Vello draws a fill then its stroke.
    var color = stroke + fill * (1.0 - stroke.a);
    // The clip-table entry is in the shape word's high half; most shapes
    // are in entry 0, which clips nothing. Premultiplied, so the clip
    // scales all four channels.
    let entry = in.shape >> 16u;
    if entry != 0u {
        color *= clip_coverage(in.position.xy, clips[entry]);
    }
    return color;
}
