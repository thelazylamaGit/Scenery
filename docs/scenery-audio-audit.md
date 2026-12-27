# Audio split audit (step 1, 2026-12-04)

Historical audit, recorded before the extraction. The engine separates
cleanly from MotionGfx, but renaming the whole crate would leave timeline
APIs in Scenery and would not give simulations a way to trigger sounds.
No repository was created and nothing was pushed.

The extraction is now implemented: see [migration status and measurements](scenery-integration.md).
The dependency inventory below describes the original `motiongfx_audio` sources.

## Every MotionGfx dependency

The original manifest had one production dependency, `motiongfx_authoring`, and one
dev-dependency, `motiongfx`. There is no `motiongfx_interp` dependency.

| Source | Use | Destination |
| --- | --- | --- |
| `src/instrument.rs:3` | Imports `Animation` and `event`; `Instrument::note`, private `sound`, and `AtVelocity::note` construct timeline events with the default note length | Animation adapters in `scenery_motiongfx::audio`; instrument resources, validation, pitch/velocity and synth construction in `scenery_audio` |
| `src/sample.rs:2` | Imports `Animation` and `event`; `Sample::play` and `AtGain::play` return animations using the decoded sample duration | Animation adapters in the integration; decoded samples, resampling, duration and gain in `scenery_audio` |
| `src/score.rs:3` | Imports `CompiledScene`; `Score::new` reads `scene.events::<Sound>()`, clones shared sound resources and takes `scene.duration()` | Compiled-scene collection in the integration; neutral event storage/indexing and offline mixing can remain in Scenery |
| `src/lib.rs` | Crate description, links and runnable example promise animations and compiled scenes | Rewrite for direct audio in Scenery; move authoring examples to the integration |
| `src/instrument.rs`, `src/sample.rs`, `src/score.rs` doc examples | Import `motiongfx::prelude::ms` and authoring types/combinators | Integration docs |
| `tests/engine.rs:8–14` | Imports durations, `Animation`, `Scene`, `CompiledScene` and combinators; all test scenes currently compile through authoring | Separate engine tests using neutral sound events from integration timing/seek tests |
| `tests/files.rs:5–7`, SoundFont module's `all` import | Same authoring test helper and timeline use for sample/SoundFont playback | Decode/backend tests in Scenery; compiled-scene timing tests in integration |
| `README.md` | Timeline-oriented usage and `Score::new(&compiled)` | Rewrite the engine API README and retain animation usage in integration README/examples |

Other matches in tests are temporary-file names, not dependencies.
`engine.rs`, `sound.rs`, `pitch.rs`, `soundfont.rs`, `decode.rs`,
`load_error.rs`, `player.rs` and `output.rs` import no MotionGfx types.
The last two nevertheless depend on timeline-oriented local types, below.

## What moves cleanly

- Engine, voices, source rendering, voice stealing, release/fade behavior,
  sample resampling and block mixing (`engine.rs`).
- Pitch conversion and the synth/SoundFont resources and voice factories.
  `Arc` clones here share immutable resources with independently owned
  voices; they do not duplicate graphs or sample buffers to satisfy borrowing.
- Decoded sample storage, file decoding and load errors. Symphonia and
  rustysynth need no animation types.
- The mixer's audio-thread work, command/finished queues, volume ramp and
  CPAL device configuration/callback. Keep voice creation and destruction
  on the host side, with the existing bounded-queue behavior preserved.
- A neutral timed-sound list and offline rendering. These need `Duration`,
  sound descriptors and engine frames, not a compiled scene or core timeline.

`fundsp`, `rustysynth`, `symphonia` and `cpal` remain additive backend features
of `scenery_audio`. Forward them through the integration where needed.
Scenery audio requires neither `motiongfx` nor `motiongfx_interp`; the
permitted interpolation exception is unnecessary for the audited engine.
None of the six existing standalone `scenery_*` manifests currently uses it
either. Keep it for MotionGfx easing/springs, not as a new Scenery dependency.

## What needs a seam before moving

1. **Sound requests are private.** `Sound`, `SoundKind`, `Frames`, `Voice`,
   and `Engine` are crate-private. Public instrument/sample methods only
   return `Animation`. Expose an opaque, owned sound request from Scenery
   and a host-side direct-trigger interface. A simulation must be able to
   trigger a note or sample without making a scene or prebuilding a score.
   Do not expose backend internals just to let the integration reach them.
2. **Scheduling and mixing share `player.rs`.** `Player` owns a `Score`,
   indexes start/end events, mirrors backward playback, scales held-note
   duration with speed and anchors to a 30 ms latency. Move that timeline
   driver to the integration. Keep command submission, finished-voice
   collection, mixer frame tracking and master volume in Scenery, usable
   both by a simulation and by that driver.
3. **CPAL output owns that player.** `AudioOutput::open(score)` creates
   `Player::new(score, rate)`, and forwards `advance`, speed and stop/volume.
   Separate opening the device and obtaining its controller from driving
   timeline events. CPAL's actual sample rate must still reach voice
   construction before anything plays. A direct-trigger output must not
   require a dummy score or a second device stream.
4. **Scores mix extraction with rendering.** Split `Score::new(&CompiledScene)`
   from neutral event construction, ordering/indexing and offline rendering.
   Preserve stable equal-time order, scene duration including silent waits,
   exact integer frame rounding, release tails and the ten-second tail cap.
   The integration reads compiled events; Scenery never reads a scene.
5. **Inherent methods cannot be added to foreign types.** Once instruments
   and samples belong to Scenery, integration animation methods need local
   wrappers or extension traits. Choose the adapter API explicitly; do not
   add an optional reverse dependency from Scenery to authoring. Keep gain
   and velocity modifiers borrowed until a sound request must own resources.

These are localized API separations, not reasons to replace the audio engine
or introduce another timeline. They prevent a whole-crate mechanical rename.
No backend-specific blocker was found by inspection or existing tests; the
new direct-trigger API has not been implemented or validated yet.

## Host integration

`scenery_player/src/audio.rs` owns `AudioSync`. It reads a
`motiongfx_2d::CompiledScene`, extracts a score, opens output and translates
`PlaybackState`/`PlaybackMode` into advance/stop commands for pauses, seeks,
loop wraps, ping-pong turns, speed and volume. This belongs in
`scenery_motiongfx`'s audio/player integration. `zgui_editor` (removed 2026-12-28) reuses it through
the existing host and must move to that integration as well. The independent
native player must not inherit those MotionGfx types.

## Verification before and after the move

The current AGENTS.md default and all-feature test/clippy commands passed
during this audit. All-feature tests cover synths, WAV decoding/resampling,
SoundFonts, exact start times, overlaps/releases, speed, reverse playback,
loops, stop/resume, master gain and offline tails. They compile CPAL output;
they do not open or listen to a device.

After implementing the seam, retain those tests under their proper owners,
add a direct-trigger simulation test with no compiled scene, and check the
default, no-default and individual backend combinations as well as all
features. Extend the manifest guard to all standalone Scenery crates,
including audio. Update AGENTS.md's exact package lists only when the new
crates exist. Never build Bevy or use `--workspace`.

No windows were visually checked and no audio was actually heard.
