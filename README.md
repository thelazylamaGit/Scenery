# Scenery

Crates for 2D motion graphics: a world of objects and text, a paint sink with
interchangeable renderers, audio, and two hosts that play anything
implementing `scenery_render::Movie`.

| Crate | What it is |
| --- | --- |
| [`scenery_text`](crates/scenery_text/README.md) | Font shaping and layout |
| [`scenery_2d`](crates/scenery_2d/README.md) | A 2D world of shapes and text, and the painter that draws it |
| [`scenery_render`](crates/scenery_render/README.md) | The paint sink, the display list, and `Movie` |
| [`scenery_render_vello`](crates/scenery_render_vello/README.md), [`_vello_cpu`](crates/scenery_render_vello_cpu/README.md), [`_wgpu`](crates/scenery_render_wgpu/README.md) | Renderers |
| [`scenery_audio`](crates/scenery_audio/README.md) | Samples, instruments, mixing, scores and device output |
| [`scenery_player`](crates/scenery_player/README.md) | The lightweight window that plays a movie |
| [`zgui_editor`](crates/zgui_editor/README.md) | The editor: a movie above a timeline, built with zgui |

The editor needs the zgui fork checked out next to this repository
(`../zgui`). MotionGfx, in `../voxell/motiongfx`, authors animations with
these crates; its examples run in either host. See
[the architecture](docs/architecture.md).

Licensed under either of Apache License 2.0 or MIT, at your option.
