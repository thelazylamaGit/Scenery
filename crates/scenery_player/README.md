# Scenery Player

See the [player backend plan](../../docs/player-backends.md) for how
backends are chosen and what's left to do.

A native window that plays a `scenery_render::Movie`: anything with a
duration, a background colour and a way to paint itself at a given time.
`Window::new(title, canvas_size).run(movie)` fits the logical canvas into the
window and paints the movie at the clock's time into a display list each
frame, with the controls in a second one, whatever draws them. Any animation system can supply the movie;
MotionGfx scenes do through `scenery_motiongfx::canvas::PaintedScene`.

Four backends draw the preview, each a feature of the same name, and a
build holds only those it enables: `wgpu` (the default) draws simple
shapes with `scenery_render_wgpu`'s instanced pipeline and the rest with
`vello_gpu`; `vello_gpu` draws everything with `vello_gpu`; `vello` with
classic Vello; and `vello_cpu` with `vello_cpu` on the CPU, shown through
softbuffer, with no GPU at all (`vello_cpu_multithreading` draws on
worker threads too). With one built, it's used. With several
(Cargo unifies the features crates in one build enable), the first of
`Wgpu`, `VelloGpu`, `Vello` and `VelloCpu` is, and `Window::backend`
chooses another in code. Each renderer is made on the first frame that
needs it.
Which GPU backend opens (Vulkan first, then DX12, then GL), the Vulkan
pipeline cache and the `SCENERY_STARTUP_TIMING` report are described,
with how to change them, in [GPU.md](GPU.md).
Duration comes from the track,
including waits; the current preview requires a nonzero duration.

The window is laid out as a `scenery_ui` tree: the movie is painted into
a movie node above the space the controls take, clipped to its box. The
window's input goes to that tree too, though the controls are still
handled apart from it. On the CPU only what changed since the last frame
is copied to the window.

With the `capture` feature, `Window::capture(movie, times, scale, dir)`
draws the whole window (movie, layout and controls, through the same
code the window uses) paused at each time, on the CPU, into PNG files: no
window, display or GPU. Setting `SCENERY_CAPTURE=<dir>` makes
`Window::run` do that instead of opening a window, at the start, a third,
two thirds and the end, or at `SCENERY_CAPTURE_TIMES` (seconds, `0,1.5`),
`SCENERY_CAPTURE_SCALE` physical pixels to the logical one (default 1).
Without the feature, `run` refuses rather than opening a window.

The existing play/pause and scrub controls are shared with all examples:
Space toggles playback, the bottom bar supports click/drag seeking, arrows
step by 250ms, and Home/End seek to the endpoints. Seeking pauses playback.

With the `audio` feature, `Window::new(..).audio(score).run(movie)` plays a
`scenery_audio::Score` through the default output device. Sound follows the clock: it plays while time moves,
continues across loop wraps and ping-pong turns, and stops on a pause, seek
or focus loss; resuming starts only events after the new time. Moving
backwards, the score plays mirrored: each event starts when the playhead
reaches its end, so notes come in reverse order but each sounds forwards.
At the natural end of a single play, the last notes ring out. If no device
can be opened, the preview runs silently and prints why to stderr. The
sound itself (scheduling, voices, the device stream) lives in
`scenery_audio`; this crate only connects its `Player` to the clock. Other hosts
driving the same `Playback` clock (such as `zgui_editor`) use the public
`audio::AudioSync` for the same behaviour.
