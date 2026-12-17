# Scenery Render Vello GPU

Draws [`scenery_render`](../scenery_render/README.md) frames on the GPU
with `vello_gpu`, into a wgpu texture. `vello_gpu` prepares sparse strips
on the CPU and renders them with vertex and fragment shaders, no compute,
recording into the caller's command encoder.

A `Renderer` is a `Sink`: paint a frame into it, then `render` it into a
texture of the format it was made for, either over a background colour or
over what the texture already holds, so it can draw on top of another
pipeline's content in the same encoder. Submit the encoder before
rendering again: `vello_gpu` draws new glyphs into its atlas with submits
of its own. It draws through
[`scenery_render_vello_common`](../scenery_render_vello_common/README.md)'s
`Canvas`, as the Vello CPU backend does, and its frames match Vello CPU's
to within 4 of 255 per channel (`tests/against_vello_cpu.rs`).

```rust,no_run
use kurbo::{Affine, Rect};
use peniko::Color;
use scenery_render::{Paint, Sink};
use scenery_render_vello_gpu::Renderer;

fn draw(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
) -> Result<(), vello_gpu::RenderError> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = Renderer::new(device, queue, format, 64, 48);
    renderer.rect(
        Affine::IDENTITY,
        Rect::new(8.0, 8.0, 32.0, 24.0).to_rounded_rect(4.0),
        Paint {
            fill: Some(Color::WHITE.into()),
            stroke: None,
        },
    );
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer.render(&mut encoder, view, Some(Color::BLACK))?;
    queue.submit([encoder.finish()]);
    Ok(())
}
```
