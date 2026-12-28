# Scenery Player

See the [player backend plan](../../docs/player-backends.md) for how
backends are chosen and what's left to do.

A native window that plays a `scenery_render::Movie`: anything with a
duration, a background colour and a way to paint itself at a given time.
`Window::new(title, canvas_size).run(movie)` fits the logical canvas into the
window and paints the movie at the clock's time each frame. Any animation
system can supply the movie;
MotionGfx scenes do through `scenery_motiongfx::canvas::PaintedScene`.

It is an app on [`scenery_ui_winit`](../scenery_ui_winit/README.md), which
opens the window, and draws with any of the backends of
[`scenery_present`](../scenery_present/README.md): `wgpu` (the default),
`vello_gpu`, `vello` and `vello_cpu`, each a feature here too. With one
built, it's used; with several, `Window::backend` chooses. Which GPU
backend opens, the pipeline cache and the `SCENERY_STARTUP_TIMING` report
are described in [GPU.md](../scenery_present/GPU.md).
Duration comes from the track,
including waits; a movie with none, a still, is shown for a second.

`Window::run_live(movie, &next)` also plays what replaces the movie. Any
thread can `set` another on a clone of `next`, a `NextMovie`, which wakes the
window even if it is paused. The time, the zoom and whether it is playing
stay as they are; a time past the new end goes to it. Of several set between two
frames only the last is shown. With `audio`, `set_with_audio` brings the new
movie's score.

The window is laid out as a `scenery_ui` tree: the movie is painted into
a surface node, clipped to its box, above the controls, which are
`scenery_ui_components` and share one clock. On the CPU only what changed
since the last frame is copied to the window, and a movie in which nothing
changed isn't drawn again.

With the `capture` feature, `Window::capture(movie, times, scale, dir)`
draws the whole window (movie, layout and controls, through the same
code the window uses) paused at each time, on the CPU, into PNG files: no
window, display or GPU. Setting `SCENERY_CAPTURE=<dir>` makes
`Window::run` do that instead of opening a window, at the start, a third,
two thirds and the end, or at `SCENERY_CAPTURE_TIMES` (seconds, `0,1.5`),
`SCENERY_CAPTURE_SCALE` physical pixels to the logical one (default 1).
Without the feature, `run` refuses rather than opening a window.

The controls have a track for the time, buttons to play and to step, the
time as `M:SS.mmm`, a speed from 0.1x to 4x and, for a movie with sound, a
volume. Narrow windows leave out what matters least. Seeking pauses.

`Window::track` chooses the track:

- `Track::Timeline`, the default: a ruler and a playhead, from all of the
  movie down to 50 ms across. Ctrl or Alt with the wheel zooms around
  the pointer, and the wheel alone scrolls. While zoomed, the bar below shows
  which part is in view, and is dragged to change that. Dragging the playhead
  past an end scrolls, faster further out.
- `Track::Slider`, for a movie that is only to be watched.

The timeline is behind the `timeline` feature, on by default. Without it,
the slider is the default.

The controls are in Fira Sans Regular, the `fira-sans` feature, which movies can
use without registering it. `Window::player_font` sets them in another
registered with `fonts::register`, or in the computer's with the `system-fonts`
feature and `fonts::use_system_fonts()`. Without `fira-sans` they are in the
first font registered, or the computer's, and `run` fails if there is neither.

`Window::theme` chooses the colours of the controls and the title bar: dark,
the default, or light, whatever the system's are, or `Theme::System` to
follow those. Playback goes on while the window is behind others or
minimised, as video players' does. The controls keep their size: Ctrl with
`+`, `-` or the wheel doesn't zoom the window.

| Key | |
| --- | --- |
| Space, K | Play or pause |
| L, J | Play forwards or backwards; again, faster: 2x, 4x, 8x |
| K held, with L or J | Step 10 ms |
| Right, Left | Step 10 ms, or a second with Shift |
| Home, End | Go to the start or the end |
| M | Mute |
| =, - | Zoom the timeline in or out, around the playhead |
| \ | Fit all of the movie in the timeline |

With the `a11y` feature, on by default, screen readers can play, pause and
seek.

With the `audio` feature, `Window::new(..).audio(score).run(movie)` plays a
`scenery_audio::Score` through the default output device. Sound follows the clock: it plays while time moves,
continues across loop wraps and ping-pong turns, and stops on a pause or
seek; resuming starts only events after the new time. Moving
backwards, the score plays mirrored: each event starts when the playhead
reaches its end, so notes come in reverse order but each sounds forwards.
At the natural end of a single play, the last notes ring out. If no device
can be opened, the preview runs silently and prints why to stderr. The
sound itself (scheduling, voices, the device stream) lives in
`scenery_audio`; this crate only connects its `Player` to the clock. Other hosts
driving the same `Playback` clock use the public
`audio::AudioSync` for the same behaviour.
