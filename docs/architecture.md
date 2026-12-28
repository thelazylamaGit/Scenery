# Scenery architecture

Scenery is a set of crates for 2D motion graphics: a world of objects, text
layout, a paint sink with interchangeable renderers, audio, and two hosts
that play a `Movie`. The engine depends on no animation library. Authoring
with [MotionGfx](https://github.com/thelazylamaGit/motiongfx) (a git
dependency on a fork) lives here too, in the crates named for it:
`scenery_motiongfx` authors and samples scenes, its `canvas` module authors
2D objects on `scenery_2d`, and `canvas::PaintedScene` makes a compiled scene
a `Movie`; see
[the authoring architecture](authoring-architecture.md). `scenery_render`'s
independence test keeps every other crate free of MotionGfx, except for
`motiongfx_interp`: curve and spring maths with no timeline, which
`scenery_ui` uses for its motion.

| Crate | Role |
| --- | --- |
| [`scenery_expr`](../crates/scenery_expr/README.md) | Calculations as data, for scripts and later a node editor: checked, simplified and run without allocating, except for text. See [scripting.md](scripting.md). |
| [`scenery_math`](../crates/scenery_math/README.md) | LaTeX layout with Latin Modern Math, source ranges, positioned glyphs and geometry. No scene or renderer dependency at runtime. |
| [`scenery_text`](../crates/scenery_text/README.md) | Shared Parley font/layout contexts, registered and system fonts, positioned glyphs, UTF-8 cluster ranges and layout bounds; no scene/window/GPU. |
| [`scenery_chart`](../crates/scenery_chart/README.md) | Chart maths as plain functions and `Copy` values: scales, nice domains, ticks, number formats, and line and area paths with D3's curves, matching D3's outputs; no scene/window/GPU. See [charts.md](charts.md). |
| [`scenery_2d`](../crates/scenery_2d/README.md) | Standalone typed world, node hierarchy, change tracking, shapes and Text with selections. `World::update` owns text layout; its font context is allocated lazily. Its Painter borrows the world and writes any render sink. See [scenery-2d.md](scenery-2d.md). |
| [`scenery_audio`](../crates/scenery_audio/README.md) | Independent sound resources, direct-trigger controller, voices, mixer, neutral timed scores, the clock-driven `Player` and CPAL output. MotionGfx adds sound animations and compiled-scene scores in `scenery_motiongfx::audio`. |
| [`scenery_render`](../crates/scenery_render/README.md) | The `Sink` a frame is painted into and the `DisplayList` that records one (one vector per primitive kind, side tables). Backends are the `scenery_render_*` crates: `_vello` records into a `vello::Scene`, `_vello_cpu` draws on the CPU, `_wgpu` draws instanced (in progress). Also the `Movie` a player shows (duration, background, update to a time, paint) and the `View` that fits a canvas to pixels. See [render.md](render.md). |
| [`scenery_player`](../crates/scenery_player/README.md) | Plays any `scenery_render::Movie`: playback clock, play/pause and scrubbing controls, sound and capture to PNG, as an app on `scenery_ui_winit`. `NextMovie` replaces the movie while its window is open, from any thread. With feature `audio`, `Window::audio(score)` plays a `scenery_audio::Score` from the clock. |
| [`scenery_present`](../crates/scenery_present/README.md) | Shows display lists in any window with `raw-window-handle`'s handles, with any backend: surfaces, the GPU device and pipeline cache, or a CPU pixel buffer. |
| [`scenery_ui`](../crates/scenery_ui/README.md) | A retained UI framework: nodes, CSS styles, layout, input and signals, painted into any sink. Opens no window. See [scenery-ui.md](scenery-ui.md). |
| [`scenery_ui_winit`](../crates/scenery_ui_winit/README.md) | Opens a winit window on a `scenery_ui` interface: event loop, resize/DPI handling, pacing, cursors, input. |
| [`scenery_watch`](../crates/scenery_watch/README.md) | Tells when files change, over the `notify` crate, for development: `scenery_ui`'s stylesheets and `scenery::Window::run_file`'s scenes, each behind `hot-reload`. |
| [`scenery_ui_devtools`](../crates/scenery_ui_devtools/README.md) | Developer tools for `scenery_ui`, built with it, for a host to draw beside and over a window. In `scenery_ui_winit` with its `devtools` feature. |

`scenery_player` is what a movie is viewed in: a distributed single animation
and the everyday example runs use it, so it stays small in binary size and
compile time. Its window and controls are `scenery_ui` nodes. A larger editor
would be an application of its own, built on the player's clock and controls:
see [the plan](scenery-ui.md#mvp-the-player-at-editor-parity). There was one
until 2026-12-28, `zgui_editor`, on the zgui framework; the player has its
features now.

## Preview startup

With the `vello` backend, the player spends most of its startup building
Vello's ~30 compute pipelines. Measured on this Windows machine with the `sorting` example,
release build, three runs each (November 2026):

| | DX12, one thread | DX12, Vello's default threads | Vulkan (warm), one thread | Vulkan (warm), default threads |
| --- | --- | --- | --- | --- |
| Winit player: `vello::Renderer::new` | 3.6–4.5 s | 1.42–1.50 s | 17 ms | 6.5–7.8 ms |

A cold Vulkan driver cache added about 0.8 s to the first run.

DX12 is slow because wgpu's DX12 backend compiles each shader with FXC, the
compiler every Windows machine has; DXC is much faster but is a separate
`dxcompiler.dll`. Vulkan drivers cache compiled pipelines between runs. So the
player tries Vulkan first, and lets Vello compile its pipelines on several
threads (`num_init_threads: None`, Vello's default).

Precompiled shaders (wgpu's passthrough shaders) would avoid FXC but
don't yet support bind groups on DX12, which Vello's shaders rely on.

