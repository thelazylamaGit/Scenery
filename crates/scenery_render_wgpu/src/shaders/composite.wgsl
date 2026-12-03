// Draws a Vello run's scratch texture over the frame, at its place in the
// paint order.

@group(0) @binding(0) var scratch: texture_2d<f32>;

// One triangle covering the whole target.
@vertex
fn vs_main(@builtin(vertex_index) corner: u32) -> @builtin(position) vec4<f32> {
    let at = vec2(f32((corner << 1u) & 2u), f32(corner & 2u));
    return vec4(at * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = textureLoad(scratch, vec2<i32>(position.xy), 0);
    // Vello stores straight alpha; blending expects premultiplied.
    return vec4(texel.rgb * texel.a, texel.a);
}
