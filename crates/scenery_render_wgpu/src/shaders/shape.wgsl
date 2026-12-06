// The instanced shape pipeline: what every kind of shape shares. Each kind
// adds `quad_<name>` and `coverage_<name>`, and `kind.rs` appends the `quad`
// and `coverage` functions that pick one by the instance's kind.

struct Frame {
    // The target's size in pixels.
    size: vec2<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

// The frame's clip table: per entry, a rectangle `[x0, y0, x1, y1]` in
// pixels that every clip open around a shape intersects to. Entry 0 clips
// nothing.
@group(0) @binding(1) var<storage, read> clips: array<vec4<f32>>;

// How a sharp box's stroke meets at its corners (see `instance::Corner`).
const CORNER_SHARP: u32 = 0u;
const CORNER_ROUND: u32 = 1u;

// How far past a shape's edge the quad reaches, in pixels, so the
// antialiased edge is covered.
const EDGE_PIXELS: f32 = 1.5;

// One instance, as a kind's functions see it.
struct Shape {
    geometry: vec4<f32>,
    radius: f32,
    stroke_width: f32,
    kind: u32,
    corner: u32,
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

struct Instance {
    @builtin(vertex_index) corner: u32,
    // The affine `[a, b, c, d, e, f]`: x' = a x + c y + e, y' = b x + d y + f.
    @location(0) linear: vec4<f32>,
    @location(1) translation: vec2<f32>,
    @location(2) geometry: vec4<f32>,
    @location(3) radius: f32,
    @location(4) stroke_width: f32,
    @location(5) fill: u32,
    @location(6) stroke: u32,
    @location(7) shape: u32,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    // The point in the shape's own space.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) geometry: vec4<f32>,
    @location(2) @interpolate(flat) widths: vec2<f32>,
    @location(3) @interpolate(flat) fill: u32,
    @location(4) @interpolate(flat) stroke: u32,
    @location(5) @interpolate(flat) shape: u32,
    @location(6) @interpolate(flat) clip: vec4<f32>,
}

fn unpack_shape(geometry: vec4<f32>, widths: vec2<f32>, shape: u32) -> Shape {
    return Shape(geometry, widths.x, widths.y, shape & 0xffu, (shape >> 8u) & 0xffu);
}

fn direction(edge: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let length = length(edge);
    return select(fallback, edge / length, length > 0.0);
}

@vertex
fn vs_main(instance: Instance) -> Varyings {
    let s = unpack_shape(
        instance.geometry,
        vec2(instance.radius, instance.stroke_width),
        instance.shape,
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
    out.geometry = instance.geometry;
    out.widths = vec2(instance.radius, instance.stroke_width);
    out.fill = instance.fill;
    out.stroke = instance.stroke;
    out.shape = instance.shape;
    // The clip-table entry is in the shape word's high half.
    out.clip = clips[instance.shape >> 16u];
    return out;
}

// How much of the pixel centred at `at` lies inside the rectangle `clip`:
// exact per axis, so a clip on pixel edges cuts sharply and one between
// them, such as a wipe in motion, fades its edge.
fn clip_coverage(at: vec2<f32>, clip: vec4<f32>) -> f32 {
    let inside = clamp(min(at + 0.5, clip.zw) - max(at - 0.5, clip.xy), vec2(0.0), vec2(1.0));
    return inside.x * inside.y;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let s = unpack_shape(in.geometry, in.widths, in.shape);
    // Derivatives are taken here, outside the per-kind branches, where
    // control flow is uniform.
    let footprint = Footprint(dpdx(in.local), dpdy(in.local));
    let covered = coverage(in.local, s, footprint);
    let stroke_coverage = select(0.0, covered.stroke, s.stroke_width > 0.0);
    // Colours are premultiplied, so coverage scales all four channels.
    let fill = unpack4x8unorm(in.fill) * covered.fill;
    let stroke = unpack4x8unorm(in.stroke) * stroke_coverage;
    // The stroke over the fill, as Vello draws a fill then its stroke;
    // premultiplied, so the clip scales all four channels.
    return (stroke + fill * (1.0 - stroke.a)) * clip_coverage(in.position.xy, in.clip);
}
