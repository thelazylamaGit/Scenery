# Scenery Audio

Instruments, samples, voices, mixing and device output without MotionGfx.
A simulation can trigger sounds directly:

```rust
use scenery_audio::{Controller, Sample};

let click = Sample::mono(48_000, vec![0.1; 480]);
let (mut audio, mut mixer) = Controller::new(48_000);
audio.play(&click.sound())?;
let mut buffer = [0.0; 128];
mixer.render(&mut buffer);
# Ok::<(), scenery_audio::PlayError>(())
```

`Controller` constructs voices and submits them through a bounded queue;
`Mixer::render` writes interleaved stereo on the audio thread. Keep calling
`collect_finished` on the controller when scheduling batches. `play` does
that automatically. `schedule_at(&sound, start..release)` takes absolute output
frames; `frames(time)` converts a time to them, as offline rendering does,
and `frame()` reports the rendered frame count. A full submission queue
returns `PlayError::QueueFull`. `stop_all` fades active voices and retries a
stop if the queue was full. `set_volume` ramps master gain to avoid clicks.

With `cpal`, `AudioOutput::open()` returns the stream owner and a controller
at the actual device rate. Keep the output alive while using its controller.
Without a device, `Controller::new(rate)` returns a controller and mixer for
another host or offline use.

`Sample::mono` and `stereo` own generated samples; `Sample::load` decodes a
file with `symphonia`. `sample.sound()` and `sample.gain(0.5).sound()` create
requests sharing the decoded frames. `Instrument::synth` builds fundsp graphs;
`SoundFont::load(path)?.program(n)` selects an SF2 instrument. Their `note`
methods return `Sound`, with `velocity(v)` choosing a note's level. `Pitch`
supports fractional MIDI numbers and `Pitch::hz`. Loading and voice creation
happen on the calling thread. Shared-resource clones retain sounds for
independent voices; sample buffers and fonts are not copied.

`Score::new(duration, events)` accepts `SoundEvent::new(start, length, sound)`
values in start order (as a timeline produces them) and indexes their ends. It can render
offline with `render(rate)`, preserving a silent tail and voice releases. It
does not evaluate an animation. `Player::with_controller(score, controller)`
starts a score's sounds as a host's play clock moves (`advance(from, to)`,
`stop_all`, `set_speed`), so playback hosts need no animation library.
Timeline adapters (`note`/`play` as animations, a compiled scene's score)
live in `scenery_motiongfx::audio`.

Features: `fundsp` (default), `rustysynth`, `symphonia`, `cpal`. Generated
samples and the mixer work with no default features. Voices share one engine:
32 active voices, oldest-voice fading on overflow, linear sample resampling
and stereo clamping. The callback does not allocate, lock or block. Finished
voices normally return to the controller for destruction; if its return queue
fills, excess voices are dropped on the audio thread.

See [audio design](../../docs/audio.md), [migration measurements](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/scenery-integration.md)
and the crate's direct-trigger tests. Actual device listening remains unverified.
