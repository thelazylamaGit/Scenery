# Scenery Render

What a 2D frame draws: the `Sink` a painter sends items to, and the
`DisplayList` that records them. It depends only on kurbo and peniko and
knows nothing of MotionGfx; backends are separate crates. See
[the design](../../docs/render.md).

A painter calls the sink once per item, in paint order: rectangles
(possibly rounded), circles, segments, short outlines, shared paths,
glyph runs, and box shadows (`box_shadow`: a `Shadow` with CSS's offset,
blur, spread, colour and inset, cast by a rounded rectangle). Shapes arrive as kurbo's own types with an optional fill (a
colour or a borrowed gradient) and an optional borrowed stroke, so each
backend gets exactly what the painter
knows and copies only what it must. Clips (`push_clip`, a rounded
rectangle or a path) and masks (`push_mask`, a `Mask`: a rectangle whose
edges soften over a `Feather`, with an expansion, an opacity, and inverted
or not) bracket the items they cut or fade, and nest. Painters are generic over the sink, so
calls are statically dispatched; the trait isn't meant for `dyn Sink`.

`DisplayList` records a whole frame, one vector per primitive kind plus side
tables, for backends that need all of it before drawing. Backends read it
back with `items()` (or `items_in(range)`), each an `Item` that can
`replay` into any sink. Clear and refill it each frame; it keeps its
allocations.

```rust
use kurbo::{Affine, Rect, Stroke};
use peniko::Color;
use scenery_render::{DisplayList, Paint, Sink, StrokePaint};

let outline = Stroke::new(2.0);
let mut list = DisplayList::new();
list.rect(
    Affine::IDENTITY,
    Rect::new(0.0, 0.0, 40.0, 20.0).to_rounded_rect(4.0),
    Paint {
        fill: Some(Color::BLACK.into()),
        stroke: Some(StrokePaint {
            style: &outline,
            color: Color::WHITE,
        }),
    },
);
assert_eq!(list.len(), 1);
```

| Backend crate | Draws with |
| --- | --- |
| [`scenery_render_vello`](../scenery_render_vello/README.md) | Vello: records into a `vello::Scene` |
| [`scenery_render_vello_cpu`](../scenery_render_vello_cpu/README.md) | `vello_cpu`: into an RGBA buffer, no GPU |
| [`scenery_render_vello_gpu`](../scenery_render_vello_gpu/README.md) | `vello_gpu`: into a wgpu texture, without compute shaders |
| [`scenery_render_wgpu`](../scenery_render_wgpu/README.md) | instanced wgpu pipelines, Vello for the rest (in progress) |

The `test-util` feature exposes `test_util::frame`, one of every kind of
item, for backend crates' tests.

A `Movie` is what a player shows: a duration, a background colour,
`update(time)`, which goes to a time and says whether anything looks
different, and `paint(view, sink)`, which draws it there. A time must give
the same picture however it was reached. `View` fits a canvas (centred on the origin, y up)
into a viewport; `screen_transform(camera)` gives the matching transform.
`scenery_player` and `zgui_editor` play any movie.

No `scenery_*` crate may depend on a MotionGfx crate; a test in this crate
checks the workspace's manifests.
