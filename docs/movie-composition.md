# Composing long movies from independent scenes

Proposal, 2026-12-20. The API below is illustrative. The first milestone is
a seekable cut between two independently built scenes in both hosts.

## Where the boundary goes

Keep MotionGfx unchanged. Its [Sequence](https://github.com/thelazylamaGit/motiongfx/blob/5e99dce/crates/motiongfx/src/sequence.rs)
holds action clips for a track. Scenery already lowers the steps of
[Scene::try_compile](../crates/scenery_motiongfx/src/scene.rs) through
`ord_chain`. Keep using that path within each shot, including across
sections that share a camera, morph the same equation or continue a spring.
Markers are useful for navigation within that world. They neither release
its objects nor give an unloaded section an independent starting state.

Use separate scene factories at editorial boundaries. A shot is the smallest
unit we can rebuild and discard independently. A chapter can group shots.
If a single hour-long scene owns every object, this cache cannot shrink it.
Split it at reproducible states, passing small immutable inputs such as
camera parameters, data and seeds. For a simulation that needs history,
measure checkpointing separately before promising cheap random access.
Never require sampling the preceding shot to construct the next one.

Start with a concrete composition in `scenery_motiongfx::canvas` wrapping
[PaintedScene](../crates/scenery_motiongfx/src/canvas/paint.rs). Implement
[Movie](../crates/scenery_render/src/movie.rs) and add a composition entry
point beside [Window::run](../src/window.rs). Keep single-scene playback
unchanged. Both hosts already accept a Movie. Keep rendering primitives
independent of MotionGfx as described in [architecture.md](architecture.md).
The composition only maps movie time to local times and blend weights.
MotionGfx still bakes and samples all object properties.

## Authoring a transition at each edit

```rust
// Proposed API. Pass scene factories without calling them.
let film = sequence([
    shot(ms(5000), intro::scene),
    crossfade(ms(500)),
    shot(ms(8000), proof::scene),
    shot(ms(3000), example::scene),
    slide_left(ms(800)),
    shot(ms(4000), outro::scene),
])?;
```

Read the array in playback order. Adjacent shots cut directly from proof
to example. Each transition sits between the two shots it affects and
owns its effect, overlap and easing.

Follow the [animation combinators](../crates/scenery_motiongfx/src/animation.rs).
Just as `wait` and `marker` return an `Animation`, have `shot`, `crossfade`
and `slide_left` return one opaque `MovieStep` value with private variants.
Store each factory behind a common callable type so different Rust function
items fit in the same array without invoking them. Let `sequence` accept
`impl IntoIterator<Item = MovieStep>` and return a Result. This supports
both literal arrays and generated shot lists without a macro.

Validate the order while building the index, before loading any scenes.
Reject leading, trailing or consecutive transitions with the offending
step index. Test these errors and verify that adjacent shots produce a
zero-overlap cut without calling either factory.

Start with cuts and crossfades, then add slides and wipes. Later, flatten
nested chapter descriptions into the same shot index so that chapter joins
use the same validation and cache. Independent layered tracks and arbitrary
multi-way blends are outside the first version.

Keep a small descriptor per shot with a stable ID, exact duration and
repeatable factory. Avoid capturing compiled worlds or decoded assets.
Share duration constants with the authoring code. Check the actual duration
on load and report mismatches with the shot ID. For durations determined
by content, offer a preparation pass that builds and drops one shot at a
time and records metadata. Reuse prepared metadata only for matching input
revisions. Never infer offsets by compiling every earlier shot during a seek.

## Seeking and overlap rules

Validate once with checked Duration arithmetic. Reject empty movies,
zero-length shots, overflow and overlaps longer than either neighbour.
The incoming and outgoing overlaps of a shot may sum to its duration at
most. This limits the active set to two shots. Normalize zero overlap to a cut.

- Start the first shot at zero. Each next start equals the previous end
  minus the join overlap. The final end is the movie duration.
- Use half-open intervals. At a hard cut the incoming shot wins. At the
  exact movie end sample the last shot at its duration. Clamp overshoots.
- Binary-search the last start at or before the requested time, resolving
  ties to the later shot. Check its predecessor for overlap. A cached
  interval can accelerate nearby samples if it still contains the time.
- For each active shot subtract its own start. During overlap apply the
  join easing to elapsed overlap divided by overlap duration. Derive all
  values from the requested timestamp, including during reverse playback.

In the example, starts are 0, 4.5, 12.5 and 14.7 seconds. At 4.75 seconds
sample the intro at 4.75 and proof at 0.25, halfway through the dissolve
with linear easing. At 12.5 only the example is visible. Total duration
is 18.7 seconds. Overlaps consume footage from both shots.

## Bounded residency and responsive scrubbing

Keep the index resident. Budget compiled worlds, decoded resources, pending
builds, retained display lists and transition surfaces separately. Track
shared resources once. Measure actual process and GPU peaks because scene
counts and estimated bytes alone cannot guarantee a memory ceiling.

1. Pin the requested shot or pair. Reuse them for nearby seeks. Recycle
   frame buffers and avoid rebuilding scenes or allocating lookup tables
   on warm frames. Release pins when render work no longer needs them.
2. Keep recently used neighbours in a byte-budgeted LRU with a count cap.
   Reserve room before starting a build. Evict unpinned entries first and
   skip speculative work under pressure. If the required pair alone exceeds
   the budget, report the requirement and offer a lower-resolution preview
   where surfaces dominate. Never silently replace a transition with a cut.
3. Prefetch in the direction of travel using measured build latency and
   time to the next boundary. On a scrub jump prioritize the new target,
   coalesce pending requests, cap in-flight builds and discard stale results
   by generation. Do not queue one build per pointer event.
4. Separate preparation from painting. Movie::paint is synchronous and has
   no pending or error result. Add a host preparation/poll path with a
   redraw wakeup for preview. Keep the playhead responsive, show a marked
   cached thumbnail or loading state on a miss, and present the exact frame
   only if its request is current. Pause playback and audio together on
   underrun. Offline rendering waits for exact data or returns an error.
5. Verify Send bounds on factories, scenes and resources before moving them
   between threads. If scenes are thread-local, keep construction and
   sampling on their owning worker and verify a transferable frame format.
   Prototype that boundary early. Never block the UI on a cold build or
   assume a synchronous factory can be interrupted halfway through.

A cold random seek can exceed a frame budget. Measure time to first useful
preview separately from time to the exact frame. If rebuilds dominate,
evaluate a bounded disk thumbnail cache keyed by revision, view and time.

## Rendering, markers and sound

Paint each shot background inside its composition because Movie::background
has no time argument. Use a stable outer clear colour. For a crossfade,
blend complete isolated images with complementary weights in premultiplied
colour, including backgrounds. Fading each primitive separately changes
overlapping shapes. Check [Sink](../crates/scenery_render/src/sink.rs) and
backend support for isolated groups or reusable offscreen targets. Keep
cuts on the direct paint path. Test translucent content and viewport changes.

Offset shot markers and audio cues by the same starts, namespace duplicate
marker names and preserve both shots' cues during overlaps. Keep navigation
metadata available after eviction. The current window extracts a score
from one compiled scene. Prepare lightweight cue metadata independently
and account for audio buffers retained by the score. Define audio fades
per join independently of visual easing. Verify seeking into an active
voice and resuming after a cache miss before enabling composed audio.

## Delivery and evidence

1. Implement descriptor validation, lookup and hard cuts. Compare sampled
   frames with standalone shots at identical local times, including reverse
   seeks, exact endpoints, full overlaps and invalid input. Exercise both
   hosts and retain the existing single-scene path as a baseline.
2. Prototype cold preparation, eviction and prefetch before adding effects.
   Count builds, drops, live bytes and stale completions with instrumented
   factories. Compare frames after eviction and reconstruction with a
   fully resident reference. Test failed builds and rapid direction changes.
3. Add per-join crossfades, then slides and wipes. Check midpoint pixels,
   clipping, backgrounds and exact cuts across supported backends. Integrate
   editor markers and audio, then exercise chapter nesting.
4. Replay the same seek traces on 10, 100 and 1,000 shots with fixed shot
   complexity and cache budget. Include continuous playback, boundary
   oscillation, reverse scrubs and random cold jumps. Verify inactive
   shots receive no samples and resident world counts plateau. Report
   index growth separately. Compare setup, lookup, sampling and painting
   instruction counts with `scripts/callgrind/ab.sh`. Use same-session
   Criterion baselines for latency where counts cannot show it. Record
   p50/p95/p99 frame times, missed frames, cold seek latency, cache hits
   and peak RAM/VRAM on named hardware. At 60 Hz target 16.7 ms for warm
   frames including transitions. Treat this as a target until measured.
