# Scenery Render Vello

Records [`scenery_render`](../scenery_render/README.md) frames into a
`vello::Scene`. A `Recorder` borrows a scene and is a `Sink`: each item is
written as it arrives, after whatever the scene already holds, so a host
can add its own content (playback controls, overlays) around it. The host
submits the scene through Vello's GPU renderer as usual.

```rust
use kurbo::{Affine, Circle, Point};
use peniko::Color;
use scenery_render::{Paint, Sink};
use scenery_render_vello::Recorder;

let mut scene = vello::Scene::new();
Recorder::new(&mut scene).circle(
    Affine::translate((50.0, 50.0)),
    Circle::new(Point::ZERO, 10.0),
    Paint {
        fill: Some(Color::WHITE.into()),
        stroke: None,
    },
);
```

Each item is passed to Vello as the kurbo shape it arrived as, never
converted to another, because Vello flattens curves and dashes with
tolerances that depend on the shape's type. This is the byte-identical
reference the other backends are compared against.
