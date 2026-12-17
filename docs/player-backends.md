# Renderer-independent playback

**Status: planned.** The [player](../crates/scenery_player/README.md)
currently offers `Backend::Wgpu` and `Backend::Vello`. Both initialize
Vello; the controls paint through `scenery_render::Sink`. The existing
[CPU renderer](../crates/scenery_render_vello_cpu/README.md) paints into
memory, but the player cannot yet present that buffer.

The goal is to run the same movie and controls with any enabled renderer.
Start with a shapes-only movie. CPU playback and shared controls can ship
independently of [native GPU text](text-animation.md). Check items as they
land and link the relevant tests or commits. Update the choices below when
prototypes or measurements change them.

## Proposed usage

```rust
Window::new("My animation", (1280.0, 720.0))
    .backend(Backend::VelloCpu)
    .run(movie)
```

| Selection | Movie and controls | Presentation |
| --- | --- | --- |
| Wgpu (current default) | Scenery GPU pipelines with optional lazy Vello fallback | wgpu surface |
| Vello | Vello GPU recorder | wgpu surface |
| VelloCpu (proposed) | Scenery's Vello CPU sink | Software window buffer |

Keep one winit event loop, playback clock, input handler, audio sync and
viewport calculation. Each backend owns its rendering resources and how
it presents a frame. Match on the selected backend at the frame boundary
and pass a concrete sink to [Movie::paint](../crates/scenery_render/src/movie.rs).
The GPU planner needs a display list. CPU playback can paint directly into
the reusable CPU renderer.

## Implementation checklist

### 1. Baseline and shared controls

- [ ] Record the existing [startup report](../crates/scenery_player/GPU.md)
  with `SCENERY_STARTUP_TIMING=1` before changing initialization. Repeat
  release launches with the same movie, window size, adapter and driver.
  Separate cold and warm pipeline caches. Record median time to first
  presentation and individual setup phases.
- [x] Draw [controls](../crates/scenery_player/src/playback.rs) through
  `scenery_render::Sink` after the movie, outside its clips. Preserve the
  logical viewport, control hit regions and display scaling. Use rectangles,
  segments and circles. Done (2026-12-18): the wgpu backend draws them as
  `Frame::overlay`, a display list apart from the movie's, so their
  triangle and pixel-font label never change how the movie is drawn.
- [ ] Separate the [window lifecycle](../crates/scenery_player/src/lib.rs)
  from Vello-specific types. Pick the backend before creating any GPU
  instance. Keep custom `VelloDemo` and `VelloWinitApp` support behind the
  Vello feature for callers that draw directly into a Vello scene.

### 2. CPU playback

- [ ] Add a CPU feature and `Backend::VelloCpu`. Evaluate softbuffer with
  winit for presentation. A CPU-only launch must skip wgpu initialization,
  adapter selection, GPU pipeline caches and the GPU Vello renderer.
- [ ] Reset the CPU sink, paint the movie and controls at the same sampled
  time, render over the background into premultiplied RGBA8, then present.
  Verify channel order, alpha compositing and row layout against the chosen
  window format. Reuse buffers and glyph caches between frames.
- [ ] Handle zero-size windows, resize, DPI changes and suspend/resume.
  Surface presentation errors to the caller. Keep explicit backend choices
  predictable. Consider automatic CPU fallback separately after measuring
  its costs and defining how to report a failed GPU launch.

### 3. Independent GPU startup

- [ ] Move wgpu device, surface and presentation setup into the GPU path.
  Preserve adapter fallback, resize and resume handling, pipeline caching
  and startup reporting. Share this setup between GPU backends.
- [ ] Coordinate with the native entry point and optional Vello dependency
  in [the renderer plan](text-animation.md). With fallback enabled, create
  Vello only on the first frame that needs it. Measure that frame separately
  to catch a playback stall. Without fallback, report unsupported content.
- [ ] Feature-gate backend dependencies in the [manifest](../crates/scenery_player/Cargo.toml).
  Preserve the existing default configuration. Make the sole compiled
  backend the default for single-backend builds.

### 4. Acceptance checks

- [ ] Inspect normal Cargo dependency trees. A CPU-only player excludes
  wgpu and GPU Vello. A native-only wgpu player excludes Vello. Check
  default, single-backend and combined builds with audio enabled and disabled.
- [ ] Run the same movie on each backend. Verify play/pause, drag seeking,
  keyboard stepping, looping, resizing, display scaling, resume and audio
  sync. Compare the controls and movie at fixed timestamps. Record which
  window and audio checks were actually performed.
- [ ] Confirm zero Vello GPU initialization or fallback draws for a native
  shapes-only movie with controls visible, including while paused. Repeat
  with text once native glyph support lands. Exercise CPU text independently.
- [ ] Repeat the baseline and report results in the GPU notes, including
  first-use fallback latency. Report CPU startup separately. Document the
  supported feature combinations and backend selection in the player README.
  Treat faster startup as a hypothesis until measured.
