# Scenery Player

See the [player backend plan](../../docs/player-backends.md) for proposed
CPU playback, shared controls and GPU startup changes.

A native window that plays a `scenery_render::Movie`: anything with a
duration, a background colour and a way to paint itself at a given time.
`Window::new(title, canvas_size).run(movie)` fits the logical canvas into the
window and paints the movie at the clock's time into a display list each
frame, with the controls in a second one, whatever draws them. Any animation system can supply the movie;
MotionGfx scenes do through `scenery_motiongfx::canvas::PaintedScene`.

Three backends draw the preview, chosen in code with `Window::backend`,
each built with the feature of the same name (all three by default).
`Backend::Wgpu` (the default) draws simple shapes with
`scenery_render_wgpu`'s instanced pipeline and the rest with `vello_gpu`;
`Backend::VelloGpu` draws everything with `vello_gpu`; `Backend::Vello`
draws everything with classic Vello. Each renderer is made on the first
frame that needs it. A build without `vello` leaves classic Vello out, and
with it `VelloDemo`, `VelloWinitApp` and `labels::draw`.
Which GPU backend opens (Vulkan first, then DX12, then GL), the Vulkan
pipeline cache and the `SCENERY_STARTUP_TIMING` report are described,
with how to change them, in [GPU.md](GPU.md).
A custom `VelloDemo` draws into a `vello::Scene` in `rebuild_scene` and is
drawn by classic Vello with either backend. Duration comes from the track,
including waits; the current preview requires a nonzero duration.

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

`VelloDemo` and `VelloWinitApp` remain available for custom immediate drawing
and procedural demonstrations. Their playback clock is independent of an
animation timeline. No editor or alternate timeline compiler is introduced.
The legacy `labels::draw` helper is re-exported from the Vello crate's
temporary lettering renderer; new authored scenes should use `Text` objects.
