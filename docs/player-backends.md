# Renderer-independent playback

**Status: planned (revised 2026-12-18).** The
[player](../crates/scenery_player/README.md) offers `Backend::Wgpu` (the
default: instanced shapes and `vello_gpu`, see
[the renderer](render.md)) and `Backend::Vello` (classic Vello alone).
Both need a GPU, and the player builds against classic Vello either way:
its device and surface setup comes from `vello::util`. The controls already
paint through `scenery_render::Sink`. The
[CPU renderer](../crates/scenery_render_vello_cpu/README.md) paints into
memory, but the player can't present that buffer yet.

The goal: the same movie and controls on any compiled-in
`scenery_render` backend, chosen when the window opens, including on the CPU with no GPU at all, so an
example can be launched on a machine without one. Check items as they
land and link the relevant tests or commits. Update the choices below when
prototypes or measurements change them.

## Proposed usage

```rust
Window::new("My animation", (1280.0, 720.0))
    .backend(Backend::VelloCpu)
    .run(movie)
```

Or, for any example with the backend compiled in, without editing it:
`SCENERY_BACKEND=vello_cpu cargo run --example …` (`wgpu`, `vello`,
`vello_gpu` or `vello_cpu`; the environment wins over `Window::backend`,
and naming a backend that isn't compiled in is an error, not a silent
fallback).

One choice per `scenery_render` backend:

| `Backend` | Painted into | Drawn by | Presented by |
| --- | --- | --- | --- |
| `Wgpu` (default) | `DisplayList` (controls as `Frame::overlay`) | `scenery_render_wgpu`: instanced shapes, `vello_gpu` for the rest | wgpu surface |
| `Vello` | `DisplayList`, replayed through `Recorder` | `scenery_render_vello`: classic Vello, compute shaders | wgpu surface |
| `VelloGpu` (proposed) | `DisplayList`, replayed into the renderer | `scenery_render_vello_gpu`: everything with `vello_gpu` | wgpu surface |
| `VelloCpu` (proposed) | `DisplayList`, replayed into the renderer | `scenery_render_vello_cpu`: no GPU | softbuffer window buffer |

## Design

**Painting is the same for every backend; only presenting differs.** Each
frame the player samples the movie once and paints it, and the controls,
into display lists, whatever the backend. Its core (event loop, clock,
input, audio sync, viewport, controls) never names a backend type. A
private presenter turns the lists into pixels on the window:

- **GPU presenter:** owns the wgpu instance, device, surface and pipeline
  cache, and draws with `scenery_render_wgpu`, classic Vello or
  `scenery_render_vello_gpu` into a texture it copies to the surface.
- **CPU presenter:** owns a softbuffer surface and a
  `scenery_render_vello_cpu::Renderer`; replays the lists into it, renders
  over the background, and converts premultiplied RGBA8 to softbuffer's
  `0RGB` (the background is opaque, so the colour is already composited).

Replaying a list into the CPU renderer or Vello costs one pass over its
items, small against rasterising them, and keeps one paint path. A
presenter needs no shared trait at two implementations; an `enum` matched
at the frame boundary is enough.

**Why the player, not `scenery_render`.** `scenery_render` depends only on
kurbo and peniko, and its backends draw into what the caller gives them (a
wgpu texture on the caller's device, pixels in memory). Making devices,
windows and pixels reach a screen is windowing, which `scenery_render`
would need winit, wgpu and softbuffer for, and which other hosts (the zgui
editor draws into a zgui surface) do their own way.

**Not the start of `scenery_ui`.** `scenery_ui` is the future retained UI
framework ([the plan](scenery-plan.md)). What it, or another host, could
share with the player is the presenter: a window that shows
`scenery_render` frames with any backend, one of the policy-free shared
libraries (windowing and input) the plan lists. Build it as its own module
in the player, free of movie and clock types, and move it into a crate
(say `scenery_window`) when a second user needs it.

**Low-level Vello drawing stays.** `VelloDemo`, `VelloWinitApp` and
`labels::draw` (three examples draw straight into a `vello::Scene`) move
behind a `vello` feature and keep drawing with Vello alone.

## Implementation checklist

### 1. Baseline and shared controls

- [x] Record the existing [startup report](../crates/scenery_player/GPU.md)
  with `SCENERY_STARTUP_TIMING=1` before changing initialization. Repeat
  release launches with the same movie, window size, adapter and driver.
  Separate cold and warm pipeline caches. Record median time to first
  presentation and individual setup phases. Done (2026-12-18): about
  370–395 ms to the first frame, device creation the largest phase; see
  "Baseline before renderer-independent playback" in the GPU notes.
- [x] Draw [controls](../crates/scenery_player/src/playback.rs) through
  `scenery_render::Sink` after the movie, outside its clips. Preserve the
  logical viewport, control hit regions and display scaling. Use rectangles,
  segments and circles. Done (2026-12-18): the wgpu backend draws them as
  `Frame::overlay`, a display list apart from the movie's, so their
  triangle and pixel-font label never change how the movie is drawn.
- [x] Separate the [window lifecycle](../crates/scenery_player/src/lib.rs)
  from Vello-specific types: the movie path paints into display lists for
  every backend, and the presenter is chosen before any GPU instance is
  created. `VelloDemo` and `VelloWinitApp` move behind the `vello`
  feature. kurbo and peniko are depended on directly rather than through
  `vello::`. Done (2026-12-18), but for the feature, which comes with part
  2 once the presenter no longer needs `vello::util`: `app.rs` (event
  loop, clock, controls; no backend types), `present.rs` (the GPU
  presenter, every renderer made on the first frame needing it),
  `demo.rs` (`VelloDemo`, `VelloWinitApp`, whose unused `paint_list` was
  removed). Classic Vello is no longer built for `Backend::Wgpu`: warm
  startup about 12–18 ms faster (GPU notes). The `vello` feature came with
  part 2.
- [ ] Draw the controls' label in a real font through `Sink::glyphs`,
  laid out with `scenery_text` (drawing-independent: parley, peniko,
  kurbo) and a bundled font, instead of the 5×7 pixel font, so it draws on
  every backend as text does. `labels.rs` stays only for the low-level
  examples' `labels::draw`, behind the `vello` feature.

### 2. GPU presenter without `vello::util`

- [x] Own device, adapter fallback and surface setup instead of
  `vello::util::RenderContext` and `RenderSurface`, and copy to the surface
  with wgpu's `TextureBlitter`. Preserve adapter fallback, resize and
  resume handling, the pipeline cache and the startup report. Done
  (2026-12-18): `gpu::Gpu` and `present.rs`; classic Vello is optional
  (the `vello` feature, with `VelloDemo`, `VelloWinitApp`, `labels::draw`
  and `Backend::Vello`), and a player without it has no classic Vello in
  its dependency tree.
- [x] `vello_gpu`'s renderer is already made on the first frame with a
  path run. Measure that frame separately to catch a playback stall, and
  pass it the pipeline cache if `vello_gpu`'s settings allow
  (`with_pipeline_cache`). Done (2026-12-18): both renderers take the
  cache (`scenery_render_vello_gpu::Renderer::new` gained a `cache`
  argument); the first frame with text took 27 ms with an empty cache,
  17 with a warm one, no stall.
- [x] Add a `vello_gpu` feature and `Backend::VelloGpu`, drawing the whole
  frame with `scenery_render_vello_gpu` through the same presenter. Done
  (2026-12-18); features `wgpu`, `vello` and `vello_gpu`, all three by
  default, at least one required.

### 3. CPU presenter

- [ ] Add a `vello_cpu` feature and `Backend::VelloCpu`, presenting with
  softbuffer. A CPU launch skips wgpu initialization, adapter selection,
  pipeline caches and every GPU renderer.
- [ ] Reset the renderer, replay the movie and controls at the same sampled
  time, render over the background into premultiplied RGBA8, convert and
  present. Verify channel order and row layout against softbuffer's
  format. Reuse buffers and glyph caches between frames.
- [ ] Handle zero-size windows, resize, DPI changes and suspend/resume.
  Surface presentation errors to the caller.
- [ ] Measure frame time at 1280×720 and 1920×1080 on the examples; if
  heavy scenes miss 60 fps, measure vello_cpu's `multithreading` feature.
- [ ] Consider automatic CPU fallback when no adapter is found only after
  measuring its cost and deciding how a failed GPU launch is reported;
  explicit choices stay predictable.

### 4. Selection and features

- [ ] `SCENERY_BACKEND` (`wgpu`, `vello`, `vello_gpu`, `vello_cpu`), over
  `Window::backend`;
  an unknown or not-compiled-in backend is an error naming the ones built.
- [ ] Features in the [manifest](../crates/scenery_player/Cargo.toml):
  `wgpu` (default), `vello`, `vello_gpu`, `vello_cpu`, `audio`. The default build is
  unchanged; a single-backend build makes that backend the default.
  Plumb them through the `scenery` facade and `scenery_examples`, so an
  example can be built CPU-only.

### 5. Acceptance checks

- [ ] Inspect normal Cargo dependency trees. A `vello_cpu`-only player
  excludes wgpu, `vello_gpu` and classic Vello. A `wgpu`-only or
  `vello_gpu`-only player excludes classic Vello (`vello_gpu` is part of
  the wgpu backend). Check default,
  single-backend and combined builds with audio enabled and disabled.
- [ ] Run the same movie on each backend. Verify play/pause, drag seeking,
  keyboard stepping, looping, resizing, display scaling, resume and audio
  sync. Compare the controls and movie at fixed timestamps. Record which
  window and audio checks were actually performed.
- [ ] Text, the controls' label included, goes to `vello_gpu` on the
  wgpu backend until native GPU glyphs land
  ([text animation](text-animation.md), "Native glyphs and optional
  Vello"). Once they do, confirm no `vello_gpu` renderer is made for a
  movie of shapes and text with the controls visible, including while
  paused.
- [ ] Repeat the baseline and report results in the GPU notes, including
  the first path-run frame. Report CPU startup separately. Document the
  supported feature combinations and backend selection in the player
  README. Treat faster startup as a hypothesis until measured.
