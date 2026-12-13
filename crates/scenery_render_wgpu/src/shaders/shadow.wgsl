// Box shadows (see `shadows.rs`, and `docs/render.md`, "Box shadows").
//
// DERIVED-FROM: the GPUI project, crates/gpui_wgpu/src/shaders.wgsl
// (Apache-2.0), by way of zgui's `shadow.wgsl` (Apache-2.0): the error
// function approximation, the closed-form blur across each row of a
// rounded rectangle, the four Gaussian-weighted samples down it, and the
// inset complement. Modified: corners are circular (zgui's elliptical and
// superellipse corners are left out), and the box casting the shadow is
// antialiased in the shape's own space, as the other kinds' edges are.
//
// Geometry: the blurred shape `[x0, y0, x1, y1]`, the shadow's for an
// outer shadow, the hole for an inset one. Radius: the blur's standard
// deviation, zero for a hard edge. Corner: 1 if inset. Data: the shadow's
// record.

// The rest of a shadow, per instance (see `shadows::Record`).
struct ShadowRecord {
    // The blurred shape's corner radii: top left, top right, bottom
    // right, bottom left (y down).
    radii: vec4<f32>,
    // The box casting the shadow, `[x0, y0, x1, y1]`, and its radii.
    caster: vec4<f32>,
    caster_radii: vec4<f32>,
}

@group(0) @binding(4) var<storage, read> shadows: array<ShadowRecord>;

const SHADOW_INSET: u32 = 1u;

// How many standard deviations a blur reaches (`CastShadow::REACH`).
const SHADOW_REACH: f32 = 3.0;

fn quad_shadow(s: Shape) -> Quad {
    var low: vec2<f32>;
    var high: vec2<f32>;
    if s.corner == SHADOW_INSET {
        let caster = shadows[s.data].caster;
        low = min(caster.xy, caster.zw);
        high = max(caster.xy, caster.zw);
    } else {
        let reach = vec2(SHADOW_REACH * s.radius);
        low = min(s.geometry.xy, s.geometry.zw) - reach;
        high = max(s.geometry.xy, s.geometry.zw) + reach;
    }
    return Quad(low, vec2(high.x - low.x, 0.0), vec2(0.0, high.y - low.y));
}

// The radius of the corner of `radii` in `p`'s quarter of a box centred
// at the origin (y down).
fn corner_radius(p: vec2<f32>, radii: vec4<f32>) -> f32 {
    if p.x < 0.0 {
        return select(radii.w, radii.x, p.y < 0.0);
    }
    return select(radii.z, radii.y, p.y < 0.0);
}

// An approximation of the error function, per component.
fn shadow_erf(v: vec2<f32>) -> vec2<f32> {
    let s = sign(v);
    let a = abs(v);
    let r1 = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    let r2 = r1 * r1;
    return s - s / (r2 * r2);
}

fn shadow_gaussian(x: f32, sigma: f32) -> f32 {
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (sqrt(TAU) * sigma);
}

// The blur along x of one row, `y` from the centre, of a box of `half`
// size with corners of `radius`: exact, the difference of two error
// functions at the row's ends.
fn shadow_row(x: f32, y: f32, sigma: f32, radius: f32, half: vec2<f32>) -> f32 {
    let delta = min(half.y - radius - abs(y), 0.0);
    let curved = half.x - radius + sqrt(max(0.0, radius * radius - delta * delta));
    let integral = 0.5 + 0.5 * shadow_erf((x + vec2(-curved, curved)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}

// The coverage at `p` of a box of `half` size centred at the origin, with
// corners of `radius`, blurred by `sigma`: the rows within three
// deviations of `p` and inside the box, four samples weighted by the
// Gaussian.
fn shadow_blur(p: vec2<f32>, half: vec2<f32>, radius: f32, sigma: f32) -> f32 {
    let start = clamp(-SHADOW_REACH * sigma, p.y - half.y, p.y + half.y);
    let end = clamp(SHADOW_REACH * sigma, p.y - half.y, p.y + half.y);
    let step = (end - start) / 4.0;
    var y = start + step * 0.5;
    var alpha = 0.0;
    for (var i = 0; i < 4; i += 1) {
        alpha += shadow_row(p.x, p.y - y, sigma, radius, half) * shadow_gaussian(y, sigma) * step;
        y += step;
    }
    return alpha;
}

fn coverage_shadow(p: vec2<f32>, s: Shape, f: Footprint) -> Coverage {
    let record = shadows[s.data];
    let inset = s.corner == SHADOW_INSET;
    // How much of the pixel the casting box covers: an outer shadow is
    // painted outside it, an inset one inside.
    let caster_centre = (record.caster.xy + record.caster.zw) * 0.5;
    let caster_half = abs(record.caster.zw - record.caster.xy) * 0.5;
    let from_caster = p - caster_centre;
    let caster = rounded_box(from_caster, caster_half, corner_radius(from_caster, record.caster_radii));
    let inside = edge(caster.distance, caster.normal, f);
    // Settled before the blur's error functions and exponentials.
    if select(inside >= 1.0, inside <= 0.0, inset) {
        return Coverage(0.0, 0.0);
    }

    let centre = (s.geometry.xy + s.geometry.zw) * 0.5;
    let half = abs(s.geometry.zw - s.geometry.xy) * 0.5;
    let local = p - centre;
    let radius = corner_radius(local, record.radii);
    var alpha: f32;
    if s.radius <= 0.0 {
        let shape = rounded_box(local, half, radius);
        alpha = edge(shape.distance, shape.normal, f);
    } else {
        alpha = shadow_blur(local, half, radius, s.radius);
    }
    if inset {
        alpha = (1.0 - alpha) * inside;
    } else {
        alpha *= 1.0 - inside;
    }
    return Coverage(alpha, 0.0);
}
