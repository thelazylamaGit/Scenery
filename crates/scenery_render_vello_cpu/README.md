# Scenery Render Vello CPU

Draws [`scenery_render`](../scenery_render/README.md) frames on the CPU with
`vello_cpu`, into an RGBA pixel buffer, with no GPU: for headless export,
tests, and machines without compute shaders.

A `Renderer` is a `Sink`: paint a frame into it, then `render` it over a
background into a premultiplied RGBA8 buffer (`width × height × 4` bytes).
`render_area` draws one `Area` of it instead, into a buffer that size, for
redrawing only what changed. `reset` starts the next frame; the renderer
keeps its buffers and glyph caches. Rectangles, circles and segments are built into one reused path at
Vello's 0.1 tolerance, sharp rectangles take `vello_cpu`'s rectangle fast
path, and glyph hinting is off to match Vello: it draws through
[`scenery_render_vello_common`](../scenery_render_vello_common/README.md)'s
`Canvas`.

```rust
use kurbo::{Affine, Rect};
use peniko::Color;
use scenery_render::{Paint, Sink};
use scenery_render_vello_cpu::Renderer;

let mut renderer = Renderer::new(4, 4);
renderer.rect(
    Affine::IDENTITY,
    Rect::new(0.0, 0.0, 2.0, 4.0).to_rounded_rect(0.0),
    Paint {
        fill: Some(Color::WHITE.into()),
        stroke: None,
    },
);
let mut pixels = vec![0; 4 * 4 * 4];
renderer.render(Color::BLACK, &mut pixels);
```
