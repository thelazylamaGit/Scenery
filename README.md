# Scenery

Crates for 2D motion graphics: a world of objects and text, a paint sink with
interchangeable renderers, audio, and two hosts that play anything
implementing `scenery_render::Movie`, plus animation authoring with
[MotionGfx](https://github.com/thelazylamaGit/motiongfx) and examples.

> **Development status:** Scenery is under active development. APIs are subject
> to change, and the workspace currently depends on local checkouts of several
> companion repositories. See [Building](#building) for setup instructions.

Run an example in the player, or in the editor with `--features zgui`:

```sh
cargo run -p vello_winit_example --release --example sorting
cargo run -p vello_winit_example --release --example sorting --features zgui
```

[The examples](examples/vello_winit_example/README.md) lists them all. For a
build to ship, `--profile dist` adds whole-program optimisation.

| Crate | What it is |
| --- | --- |
| [`scenery_text`](crates/scenery_text/README.md) | Font shaping and layout |
| [`scenery_math`](crates/scenery_math/README.md) | LaTeX layout and source selections for equations |
| [`scenery_chart`](crates/scenery_chart/README.md) | Chart maths: scales, ticks, number formats, lines and areas, as D3's |
| [`scenery_2d`](crates/scenery_2d/README.md) | A 2D world of shapes and text, and the painter that draws it |
| [`scenery_render`](crates/scenery_render/README.md) | The paint sink, the display list, and `Movie` |
| [`scenery_render_vello`](crates/scenery_render_vello/README.md), [`_vello_cpu`](crates/scenery_render_vello_cpu/README.md), [`_wgpu`](crates/scenery_render_wgpu/README.md) | Renderers |
| [`scenery_audio`](crates/scenery_audio/README.md) | Samples, instruments, mixing, scores and device output |
| [`scenery_player`](crates/scenery_player/README.md) | The lightweight window that plays a movie |
| [`zgui_editor`](crates/zgui_editor/README.md) | The editor: a movie above a timeline, built with zgui |
| [`scenery_motiongfx`](crates/scenery_motiongfx/README.md) | MotionGfx authoring: scenes, signals, sequences, timeline sound, and `canvas`, 2D objects on `scenery_2d` with `PaintedScene`, which makes a compiled scene a `Movie` |

Only the crates named for MotionGfx depend on it; the engine crates depend
on no animation library. The editor uses a
[zgui fork](https://github.com/thelazylamaGit/zgui) (branch `motiongfx`) and
MotionGfx comes from [a fork](https://github.com/thelazylamaGit/motiongfx)
(branch `main`). See [the architecture](docs/architecture.md) and
[the authoring architecture](docs/authoring-architecture.md).

### Building

The workspace uses local forks, including [MathRax](https://github.com/thelazylamaGit/mathrax)
with its source-map feature. Keep all three checkouts alongside Scenery.

```text
Rust/
  Scenery/           this repository
  mathrax/           thelazylamaGit/mathrax, branch main
  zgui/              thelazylamaGit/zgui, branch motiongfx
  voxell/motiongfx/  thelazylamaGit/motiongfx, branch main
```

Licensed under either of Apache License 2.0 or MIT, at your option.
