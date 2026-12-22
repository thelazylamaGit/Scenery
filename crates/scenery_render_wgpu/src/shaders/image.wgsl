// An image stored in the atlas, drawn on whole pixels and tinted by the
// instance's colour: glyphs now, single-colour icons later (see
// `instance.rs`). Geometry: the image's box in pixels, centred on the origin.
// The first two radii: its top-left texel in the atlas.

@group(0) @binding(5) var atlas_mask: texture_2d<f32>;

// Set in an image's corner bits when it is text, whose coverage is
// corrected for gamma and contrast.
const IMAGE_TEXT: u32 = 1u;

// The contrast correction below is adapted from the Windows Terminal
// project, src/renderer/atlas/dwrite.hlsl (MIT, Copyright (c) Microsoft
// Corporation), by way of zgui's `text.wgsl`: the coefficients are those
// for a display gamma of 2.2 from its table, normalised for coverage in
// 0..1, rather than computed per frame.
const GAMMA_RATIOS: vec4<f32> = vec4(
    0.2031 * 65536.0 / 65025.0,
    -1.3864 * 256.0 / 255.0,
    1.9851 * 65536.0 / 65025.0,
    -0.3501 * 256.0 / 255.0,
);

// Perceived brightness, with REC. 601's luminance coefficients.
fn color_brightness(color: vec3<f32>) -> f32 {
    return dot(color, vec3(0.30, 0.59, 0.11));
}

// Light text on a dark background needs more contrast: thin strokes of a
// bright colour bleed into what's behind them.
fn light_on_dark_contrast(contrast: f32, color: vec3<f32>) -> f32 {
    return contrast * saturate(4.0 * (0.75 - color_brightness(color)));
}

fn enhance_contrast(alpha: f32, k: f32) -> f32 {
    return alpha * (k + 1.0) / (alpha * k + 1.0);
}

fn apply_alpha_correction(a: f32, b: f32, g: vec4<f32>) -> f32 {
    let brightness_adjustment = g.x * b + g.y;
    let correction = brightness_adjustment * a + (g.z * b + g.w);
    return a + a * (1.0 - a) * correction;
}

// `coverage` corrected for a glyph of straight colour `color`.
fn corrected_coverage(coverage: f32, color: vec3<f32>, contrast: f32) -> f32 {
    let k = light_on_dark_contrast(contrast, color);
    return apply_alpha_correction(enhance_contrast(coverage, k), color_brightness(color), GAMMA_RATIOS);
}

fn quad_image(s: Shape) -> Quad {
    let size = s.geometry.zw - s.geometry.xy;
    return Quad(s.geometry.xy, vec2(size.x, 0.0), vec2(0.0, size.y));
}

fn coverage_image(p: vec2<f32>, s: Shape, f: Footprint) -> Coverage {
    // The box lies on whole pixels, so a pixel's centre is in one texel;
    // read exactly, never filtered.
    let texel = floor(p - s.geometry.xy);
    if any(texel < vec2(0.0)) || any(texel >= s.geometry.zw - s.geometry.xy) {
        return Coverage(0.0, 0.0);
    }
    var coverage = textureLoad(atlas_mask, vec2<i32>(s.radii.xy + texel), 0).r;
    if (s.corner & IMAGE_TEXT) != 0u && frame.text.x != 0.0 {
        // The stroke word holds the colour again, premultiplied.
        let color = unpack4x8unorm(s.data);
        let straight = color.rgb / max(color.a, 1e-6);
        coverage = saturate(corrected_coverage(coverage, straight, frame.text.y));
    }
    return Coverage(coverage, 0.0);
}
