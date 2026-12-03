# Large scenes: batches, streams and instanced shapes

Status: proposal, 2026-11-27. Nothing here is implemented. Every number is
an estimate until the phase that measures it.

Updated 2026-12-02 for [scenery-plan.md](scenery-plan.md), which this
predates. C1 and C2 are unchanged; C2's fixed `.to()` targets have shipped
(`TimelineBuilder::to`, see [back.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/back.md)). Templates and streams are
shelved (see their section). Storage-dependent parts move: `Batch`
storage, `to_each`, `generate` and lifetimes belong to `scenery_2d` and
its integration rather than `motiongfx_2d`, and wait for its storage
decision. Column storage may make a separate `Batch` type
unnecessary, because the renderer can instance every rectangle. The
instanced renderer is `scenery_render` (plan phase 7), not
`wgpu_motiongfx`, and it replaces `vello_motiongfx`.

## Goal

Keep the authoring vocabulary (`.to`, `.over`, `.ease`, `.interrupt`,
`chain`, `all`, `flow`, `wait`, signals, `computed!`) and make it scale:

- tens or hundreds of thousands of shapes on screen at once;
- millions of animated events over a scene, such as every comparison of a
  100k-bar sort;
- object counts that change during a scene (a different bar count per
  sorting algorithm), paying only for what is on screen;
- exact seeking in both directions, as today;
- scenes that can later be saved, opened in the editor and shown on its
  timeline.

## Where the cost is today

| Cost | Grows with | Where |
| --- | --- | --- |
| Sampling: `queue_actions` checks every sequence of the track each frame | every (object, field) ever animated | [timeline.rs](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx/src/timeline.rs) |
| One heap-allocated closure per action (`Box<dyn Action<T>>`), plus its table entries | every animated change | [action.rs](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx/src/action.rs) |
| Building one `Animation` tree per change | every animated change | authoring |
| Vello encodes every shape as a path, every frame | shapes drawn | [vello.rs](../crates/scenery_render_vello/src/lib.rs) |

The sorting example creates several actions per comparison. At 64 bars
that's fine (6.7 µs per sample, measured). A 100k-bar merge sort makes about
5M operations, which would be tens of millions of actions, and quadratic
sorts would never finish building.

The problem is how each change is stored, not the API: the same `.to()` can
lower into something much cheaper.

## The design in one page

1. **Batch:** one object holding n shapes of one kind, stored one array per
   field (`x`, `y`, `w`, `h`, `fill`, ...), about 28 B per shape and no
   allocation per shape. To core it is one subject (its transform, opacity
   and visibility). Its shapes are addressed as `bars.at(i)`.
2. **Templates and streams:** an animation written once with the normal
   vocabulary, then played many times with different arguments. Each use
   (a *call*) stores a template id and its arguments, about 8–16 B. A
   *stream* is a run of calls placed with the usual combinators. Every
   animation of a Batch's shapes lowers into that Batch's stream, which
   authoring samples (like simulations), so core sees one subject per
   Batch, not one sequence per shape.
3. **Whole-batch animations:** `to_each(|i| ..)` and
   `template.each(..).stagger(..)`. One call covers every shape (a shuffle,
   a sweep, a relayout).
4. **Generated batches:** `generate(|i, t, shape| ..)` computes each shape
   from time and stores nothing per shape. This generalises the
   [particles plan](particles.md).
5. **Instanced shape renderer:** simple shapes (rect, rounded rect,
   circle, ellipse, line, triangle, chevron) are drawn on wgpu as instanced
   quads with edges antialiased in the shader. Each Batch keeps a GPU
   buffer and uploads only what changed. Vello keeps paths, text, SVG and
   complex paints.
6. **Two general core improvements** with benefits beyond this work:
   sampling that touches only clips near the playhead, and actions stored as
   data instead of boxed closures.

Later, once measured as needed: lifetimes with memory planned at compile
time, and serialisation of all of the above.

## Core changes (`motiongfx`)

Core is shared with `bevy_motiongfx` and is a candidate for merging
upstream, so it changes only where the benefit holds for any user of the
timeline, measured with core's own benchmark
([benches/action_storage.rs](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx/benches/action_storage.rs),
whose build/bake/scrub phases already separate the costs). Neither change
removes public API.

### C1. Sample only clips near the playhead (most important)

`queue_actions` visits every sequence of the current track on every sample,
then binary-searches its clips. Skipping gaps (commit 30ea03f) avoids
writing, but not visiting. A scene that animates many fields briefly (most
motion graphics) pays for all of them every frame.

Proposal: a **clip time index** per track, built at compile time. The track
is split into time buckets, and each bucket lists the (sequence, clip)
pairs that overlap it. A sample visits only the sequences listed in the
buckets between the previous and new playhead, and applies the existing
per-sequence logic to them, unchanged: start/end writes, gap skipping,
cuts, sorting the queue for overlapping field paths.

- A frame step touches only nearby clips. A long seek visits more buckets
  and approaches today's cost, which it has to, since it writes every
  crossed sequence's end value.
- Memory: one small entry per clip per bucket it spans.
- **Proof needed:** a core bench with S sequences of short, sparse clips
  (S = 1k, 10k, 100k), scrubbing forward and backward and seeking at
  random. Expected: frame-step cost flat in S instead of linear. Plus a
  dense scene (every sequence always active), which must not get slower
  beyond noise. And the existing seek tests, with randomised seeks
  compared against today's implementation.

### C2. Actions as data

Authoring lowers `.to(v)` through `act_builder(.., target)`, where `target`
is a closure that core boxes (`ActionStorage { action: Box<dyn Action<T>> }`).
Core can't store an action any other way, so every action costs an
allocation, and nothing can read its target back.

Proposal: `ActionStorage` stores

```rust
enum StoredAction<T> {
    To(T),                                       // the common case
    Apply { op: fn(&T, &T) -> T, operand: T },   // offset, multiply, ...
    Custom(Box<dyn Action<T>>),                  // closures, as today
}
```

The existing `act(.., closure)` keeps working through `Custom`, and new
builder methods (`act_to`, `act_apply`) are added alongside.

- Benefits for any user: no allocation for most actions, faster building
  and baking, and targets that tools can read (the editor timeline,
  `motiongfx_scene`, whose `Op::To` is already data but becomes a closure
  today).
- **Proof needed:** the action_storage bench's build and bake phases at
  10k–1M actions, and memory per action. Sampling is unaffected.

### Not in core

Templates, streams, Batches, snapshots, lifetimes and rendering stay out of
core. A stream is sampled by authoring as a time-driven source, the same
way simulations already are. If a later measurement shows that core
should own a compact many-subject clip kind, that becomes its own proposal
with its own benchmark.

## Authoring and 2D changes

### Batch (`motiongfx_2d`)

```rust
let bars = scene.add(Batch::rectangles(n, |i| {
    Rectangle::new(width, height(i)).anchor(anchor::BOTTOM).position(base(i))
}));
bars.at(7).fill().to(WHITE)          // one shape: lowers to a one-off call
bars.position().to_each(|i| base(order[i])).over(SHUFFLE_TIME)
bars.opacity().to(0.0)               // the whole batch: an ordinary core clip
bars.hide() / bars.show()            // visibility; later also its lifetime
```

- Storage is one array per field, sized n. `to_each`'s formula runs once
  while compiling, not per frame.
- A Batch implements `WorldObject` as one subject. Its shapes are written
  only by its stream, so core never holds a sequence per shape.
- Ordinary objects stay as they are. Whether single shapes also move into
  this storage is decided after measuring.

### Templates and streams (`scenery_motiongfx`)

**Shelved (2026-12-02).** Kept for reference; not planned.

- **It is a second evaluator.** Sampling a stream from snapshots and
  replayed calls is a timeline of its own beside core's. It would
  reimplement interruption (a call starting from the shape's value at that
  moment) and would need its own `.back()`, both of which core already
  resolves while baking. The project rules out a competing evaluator.
- **It depends on storage.** `Instance<T>` names a shape inside a Batch, so
  it waits for `scenery_2d` anyway.
- **Its gain starts at scales no scene has reached.** Fixed `.to()` targets
  already cut a change from 3.1 allocations to 0.1 and core build
  instructions by a third.

The useful idea, storing each event compactly and sharing what is common,
goes into core instead, where every world benefits and interruption and
`.back()` keep working: C1 for per-frame cost, and compact clips (C2:
targets as data, a clip as a few plain fields) for build time and memory.
Reconsider templates only if a measured scene at the target scale is still
limited by build time or memory after both.

```rust
let slide = template(|(bar, to): (Instance<Rectangle>, Param<Point>)| {
    bar.position().to(to).over(MOVE_TIME).interrupt()
});
slide.call((bars.at(3), point))      // 8–16 B, no allocation
slide.each(0..n, |i| (bars.at(i), target(i))).stagger(gap)
```

- `template` is standalone, like `signal`. `Param<T>` works like a signal
  in the template's body (`to.map(slot_x)`). `Instance<T>` names one shape
  of any Batch of `T`.
- When compiling, a template becomes a flat list of steps (field, which
  argument names the shape, target argument or constant, start, length,
  easing, interrupt flag). Each template has a fixed maximum length.
- A `Stream` collects calls beat by beat and becomes one `Animation` leaf,
  so the combinators place it like anything else:

  ```rust
  let mut stream = Stream::new();
  stream.beat();                       // start a beat
  stream.push(flash.call(..));         // join the current beat
  let animation = stream.flow(BEAT);   // beats BEAT apart
  ```

- `template.limit(count, window)` keeps at most `count` calls per `window`
  (for notes), applied when compiling.
- **Sampling a stream at t:**
  - values left by finished calls come from the nearest saved snapshot of
    the Batch's arrays, followed by replaying each later call's final
    values (no easing needed);
  - calls still running are the ones that started within their template's
    length before t, found by a binary search per template;
  - forward playback continues from the last frame instead.
- Interruption starts a call from the shape's value at that moment, which
  the replay provides.
- Changed shapes are marked dirty, so bindings and the renderer only see
  those.
- Events (notes) inside templates reach `compiled.events::<E>()` as today,
  so `Score` and the host's audio work unchanged.

This is not a second timeline: streams are placed by core's combinators
and have no scheduler of their own. They store recorded calls, like
`simulate` stores steps.

### Generated batches (`motiongfx_2d`)

```rust
let confetti = scene.add(Batch::circles(400).generate(|i, t, c| {
    let mut rng = Rng::new(SEED, i);
    let life = rng.range(2.5..3.5);
    if t >= life { return false; }     // not drawn
    c.position = launch(&mut rng, t);
    c.radius = 4.0 * (1.0 - t / life);
    true
}));
scene.compile([confetti.play_for(s(3.5))]);
```

Nothing is stored per particle, and the function can run on several
threads. Streams of particles (rain) evaluate only the indices alive at t.
This replaces the planned `Particles` type in [particles.md](particles.md)
with the same pattern.

### Lifetimes (later)

Compile knows when every Batch is shown. It can then:

- allocate each Batch's arrays only while it is live;
- plan one pool per shape kind sized to the **peak number of shapes live
  at once**, with Batches whose lifetimes don't overlap reusing the same
  slots.

That gives no allocation while playing, and memory equal to the peak.
Seeking refills only the shapes live at the new time. Until measured, a
Batch simply keeps its arrays: at 28 B per shape, every row in the
sorting example together is a few MB, and a hidden Batch costs the renderer
one check. This matters for particle-heavy scenes more than for sorting.

## Rendering changes

### Instanced shapes (new crate `wgpu_motiongfx`)

- One pipeline draws all simple shapes as quads. Per shape: transform,
  size, fill, stroke, radius and kind, about 48 B. The fragment shader
  computes the shape's edge for antialiasing.
- Each Batch owns a GPU buffer kept across frames. Only changed ranges are
  uploaded, so a static batch is uploaded once and then just drawn.
- Shapes narrower than a pixel draw at partial coverage, so 80 bars in one
  pixel blend roughly into their average without special handling.
- It draws into a device and target given by the caller. The editor
  renders on zgui's device, as it does with Vello today.
- Blending and edges must match Vello's, so a shape looks the same
  whichever path draws it. This is checked visually side by side.

### Composing with Vello (`vello_motiongfx`)

- Draw order is split into runs: `[simple shapes][Vello][simple shapes]`.
  Each Vello run renders to a texture, blended in order. Typical scenes
  need one to three runs.
- Vello objects that don't change are encoded once and appended each
  frame.
- Batches are first drawn through Vello (phase 2), so the authoring work
  doesn't wait for the new renderer.

## Changing counts

Each bar count is its own Batch. Switching counts is a moment where the old
Batch hides and the new one shows while both look identical, followed by
ordinary animations:

- **More bars:** the new Batch's starting formula places each new bar as a
  sliver of the old bar covering it, at that bar's height and colour, so
  the switch is invisible. Then `to_each` eases the slivers to their own
  sorted geometry.
- **Fewer bars:** the old bars first ease, in groups, to their group's
  combined width, height and colour. When they look like the new bars, the
  new Batch replaces them.
- Nothing else moves: the split or join is the whole transition, so
  titles and the camera stay put.

Both Batches exist only during the overlap. With lifetimes, the n₁ + n₂
peak is the only extra memory. Seeking needs nothing special: a seek into
a Batch's time builds its state from its formula and stream.

## Serialisation and the editor (later)

Everything compiled is plain data, or a reference to a named function:

- **Data:** clips (with C2), templates (their step lists), calls, Batches,
  lifetimes. `motiongfx_scene` already has the matching pieces (`Op`,
  `Block` combinators, `Stage` seeds, a value pool) and would gain
  templates, streams and Batches.
- **Closures that run while playing** (`computed!`, `.map`, `to_each`,
  `generate`) are saved by registered name, or baked to data where the
  result is finite.
- **Expression nodes:** a library of typed nodes (arithmetic, lerp,
  easing, noise, ...) that runs as specialised native code when used from
  Rust, and can also describe itself as a graph for files, the editor and
  scripting. Graphs loaded from files run in an interpreter that processes
  whole arrays per node, so large batches stay fast.
- **Editor timeline:** read from compiled clips and streams. A stream shows
  as one row per template, expandable into its calls.
- **Rust that only builds the scene** (loops, sorting algorithms) produces
  data, so it saves completely. Only closures that run while playing are
  opaque.

## Crates affected

| Crate | Change | Phase |
| --- | --- | --- |
| `motiongfx` | C1 clip time index; C2 actions as data | 1, 5 |
| `motiongfx_2d` | `Batch<T>` storage, `Instance<T>`, `to_each`, `generate` | 2, 6 |
| `scenery_motiongfx` | templates, `Param`, `Stream`, sampling streams with snapshots, `each`/`stagger`/`limit`, stream events | 2, 4 |
| `motiongfx_audio` | `Param<u8>` pitch in note templates; nothing else, since events arrive as today | 4 |
| `wgpu_motiongfx` (new) | instanced simple shapes, persistent buffers, uploads of changed ranges | 3 |
| `vello_motiongfx` | draw Batches (phase 2); compose with the instanced pass; cache static encodings | 2, 3 |
| `scenery_player`, `zgui_editor` | pass device, encoder and targets; editor rows for streams | 3, 8 |
| `motiongfx_scene` | templates, streams, Batches, named functions, expression nodes | 8 |
| examples | sorting rewrite (phase 4); particles example (phase 6) | 4, 6 |

## Order and priority

0. **Measure first.**
   - A core bench with many sparse sequences.
   - Sampling the sorting example at 64 and 1k bars.
   - A render bench with 1k/10k/100k rectangles, CPU encoding and GPU time
     measured separately.

   Everything after compares against these, through `scripts/bench.ps1`.
1. **C1, sampling only near the playhead.** It helps every existing scene,
   is a contained core change, and is the most likely to be accepted
   upstream.
2. **Batch storage, `to_each`/`each`, drawn by Vello.** Every later phase
   builds on it, and it already removes per-shape objects and actions for
   whole-row animations.
3. **The instanced shape renderer.** The largest rendering gain, and
   independent of phases 4–6. Visually checked against Vello.
4. ~~**Templates and streams, then the sorting rewrite.**~~ Shelved; see
   that section. Compact clips in core (C2) take its place.
5. **C2, actions as data.** Independent and can move earlier; it matters
   most for building large scenes and for serialisation.
6. **`generate` and a particles example.**
7. **Lifetimes with planned memory,** once a scene shows the need.
8. **Serialisation, expression nodes, the editor timeline.**

Phases 1 and 3 are independent of each other and can run in parallel.

## Measurements

### Baseline before C1 (2026-11-27)

Release builds on Windows, pinned to the performance cores with
`scripts/bench.ps1`, saved as Criterion baseline `before`. Numbers are
Criterion's estimate, divided down to one frame (120 frames per run) or
one seek (64 per run).

**Core sampling** ([benches/sampling.rs](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx/benches/sampling.rs)):
`queue_actions` plus `sample_queued_actions`, on 20 s tracks.

| Scene | Sequences | Queued per frame | Per frame (`play`) | Per seek |
| --- | --- | --- | --- | --- |
| sparse | 1k | 11 | 2.9 µs | 44 µs |
| sparse | 10k | 109 | 68 µs | 0.52 ms |
| sparse | 100k | 1,094 | 1.23 ms | 8.9 ms |
| bursty | 1k | 45 | 13 µs | 0.13 ms |
| bursty | 10k | 462 | 202 µs | 2.4 ms |
| bursty | 100k | 4,628 | 4.22 ms | 47 ms |
| dense | 1k | 1,000 | 74 µs | 74 µs |
| dense | 10k | 10,000 | 951 µs | 0.91 ms |
| dense | 100k | 100,000 | 26 ms | 27 ms |

`rewind` matches `play` within 4% in every case. Building and compiling
the timeline takes 0.66 ms, 9.1 ms and 140 ms for 1k, 10k and 100k sparse
sequences, and 1.4 s for 100k bursty ones (800k clips).

Reading the table:

- **Cost per queued sequence.** The dense scenes queue every sequence, so
  they show the cost of each one queued and written: about 74–95 ns.
- **Cost of looking at the rest.** The sparse scenes queue 1%, so the rest
  of their time goes to looking at sequences that are not animating: about
  1.15 ms of the 1.23 ms at 100k sequences (about 11 ns each), and 60 µs
  of 68 µs at 10k. The bursty scenes, where every sequence spans the
  track, spend about 3.9 ms of 4.22 ms at 100k this way.
- **What C1 can remove.** C1 can remove roughly that share. If it brought
  frame cost down to the queued sequences alone, sparse would go from
  1.23 ms to about 0.1 ms at 100k and from 68 µs to about 10 µs at 10k,
  and bursty from 4.2 ms to about 0.4 ms at 100k. At 1k sequences the
  whole frame is a few µs and there is little to gain.
- **What C1 cannot remove.**
  - Dense scenes can't improve, since every sequence really is
    animating; they show whether C1 adds overhead.
  - Seeks across much of the track write every sequence they cross,
    which C1 doesn't change.
- **A second target.** About 75–95 ns per queued sequence is a lot for one
  value write. The queue is an `IndexMap` sorted every frame, and every
  write looks up its pipeline. That is separate from C1 and worth its own
  look.

**Real scenes** ([examples/vello_winit_example/benches/sorting.rs](../examples/vello_winit_example/benches/sorting.rs)):
`CompiledScene::sample` (timeline plus bindings), and the CPU side of Vello
encoding.

| Scene | Build | Per frame (`play`) | Per seek | Encode one frame |
| --- | --- | --- | --- | --- |
| `sorting` (64 bars) | 80 ms | 6.7 µs | 52 µs | 14 µs |
| `sorting_counts` (24–1024 bars, about 3,800 in all) | 546 ms | 211 µs | 3.8 ms | 117 µs |

`sorting_counts` creates every row's rectangles up front, so most of its
tens of thousands of sequences belong to rows that aren't on screen, and
sampling costs more CPU per frame than encoding does. How much of the
211 µs is spent looking at idle sequences was not separated before
`sorting_counts` was removed (2026-11-30): varied counts are to return in
`sorting` through Batches, not as a second example. Re-measure C1 on a
many-sequence scene instead.

Conclusion: C1 is worth implementing. It is a contained change, it targets
the cost that dominates sampling once a scene has more than a few thousand
sequences, and the bench and test plan are ready. After implementing it,
run both benches with `--baseline before` in the same session and record
the results here.

### C1 implemented (2026-12-02)

**Design.** Each compiled track keeps a `ClipIndex`
(`crates/motiongfx/src/track/clip_index.rs`): every clip as an interval,
sorted by start and laid out as an implicit interval tree (the cgranges
layout), each node keeping the latest end below it. A query costs
`O(log n + k)` for `k` clips found, with one entry per clip and no bucket
size to tune, however long the clips are. This replaced the time buckets
proposed above, which need a bucket width and list a long clip in every
bucket it spans.

Each frame, `queue_actions` asks the index for clips touching the swept
range (both ends included, as `Range::overlap` is), sets a bit per touched
sequence, and runs the unchanged per-sequence logic over the set bits in
sequence order. A sequence with no touching clip is one whose range lies
strictly inside a gap, which queued nothing before either, so the queue
holds exactly the same entries in the same order as the full scan. A test
checks this against the full scan over 2,000 random scrubs and seeks;
another checks the index against brute force. Track switches still visit
every sequence (rare, and they must write every sequence anyway).

**Memory.** 32 bytes per clip (start, end and reach as `u64` nanoseconds,
sequence index), plus one bit per sequence of scratch in the timeline.

**Instruction counts** (callgrind via `gungraun` in WSL; play and rewind
are 120 frames, seek is 64 random jumps; same scenes as `sampling.rs`):

| Scene | Before | After | Change |
| --- | --- | --- | --- |
| play sparse 1k | 8.66M | 2.05M | −76% |
| play sparse 10k | 88.1M | 21.4M | −76% |
| play sparse 100k | 877M | 210M | −76% |
| play bursty 1k | 29.1M | 9.13M | −69% |
| play bursty 10k | 293M | 92.6M | −68% |
| play bursty 100k | 2,942M | 933M | −68% |
| play dense 1k | 178M | 175M | −1.7% |
| play dense 10k | 1,775M | 1,746M | −1.6% |
| rewind sparse 10k | 89.5M | 22.7M | −75% |
| rewind bursty 10k | 294M | 92.7M | −68% |
| rewind dense 10k | 1,775M | 1,746M | −1.6% |
| seek sparse 10k | 369M | 343M | −7.2% |
| seek sparse 100k | 3,868M | 3,602M | −6.9% |
| seek bursty 10k | 1,271M | 1,270M | −0.1% |
| seek dense 10k | 922M | 907M | −1.7% |
| build sparse 10k | 53.4M | 54.0M | +1.2% |
| build bursty 10k | 429M | 432M | +0.8% |

Reading it:

- The cost of looking at idle sequences is gone. Play still grows with
  the sequence count because these scenes animate a fixed share (1% and
  4%) of their sequences, so the work queued grows too.
- What is left is per queued sample, about 1,600 instructions each at 100k
  sparse. In that profile, writing samples is 57% (lens and action-table
  hash lookups per write), the queue's `IndexMap` inserts and sort 32%, and
  8% is `memset` clearing the queue's hash table, which keeps the capacity
  of the largest frame so far (here the setup's jump to 9 s). These are
  the "second target" above and phase 5 of
  [scenery-plan.md](scenery-plan.md) (a dense sampling plan), not C1.
- Dense scenes and seeks across the track don't lose anything; building
  costs about 1% more.

## Example: the sorting example rewritten

What changes from today's
[sorting.rs](../examples/vello_winit_example/examples/sorting.rs):

- The sorting algorithms don't change.
- Each algorithm has its own bar count.
- `Bars` records template calls instead of building animations.
- Beat length is normalised per sort.

API names are proposals.

### Settings

```rust
struct Algorithm {
    name: &'static str,
    sort: fn(&mut Bars),
    /// How many bars this sort shows. Quadratic sorts get few: their work
    /// grows with the square of the count.
    bars: usize,
}

const ALGORITHMS: &[Algorithm] = &[
    Algorithm { name: "Bubble sort", sort: bubble_sort, bars: 48 },
    Algorithm { name: "Selection sort", sort: selection_sort, bars: 64 },
    Algorithm { name: "Insertion sort", sort: insertion_sort, bars: 96 },
    Algorithm { name: "Comb sort", sort: comb_sort, bars: 512 },
    Algorithm { name: "Quick sort", sort: quick_sort, bars: 2_048 },
    Algorithm { name: "Bitonic sort", sort: bitonic_sort, bars: 4_096 },
    Algorithm { name: "Radix sort (MSD)", sort: radix_msd_sort, bars: 16_384 },
    Algorithm { name: "Merge sort", sort: merge_sort, bars: 32_768 },
    Algorithm { name: "Counting sort", sort: counting_sort, bars: 65_536 },
    Algorithm { name: "Radix sort (LSD, base 4)", sort: radix_lsd_sort, bars: 100_000 },
];

/// Longest time between beats; small sorts keep today's pace.
const BEAT: Duration = ms(20);

/// How long a sort of `n` bars should take: longer for more bars, but no
/// sort runs past 40 s, whatever its count.
fn sort_length(n: usize) -> Duration {
    Duration::from_secs_f64((4.0 + 2.5 * (n as f64).log2()).min(40.0))
}
```

Layout functions take the count, since it changes per sort:
`slot_x(slot, n)`, `bar_width(n)`, `RowLayout::height(value, n)`,
`bar_color(value, n)` (hue = 360 × value / n, so every sorted row is the
same rainbow), and `bar_note(value, n)`.

### How each event looks, described once

```rust
/// The animations every sort is made of. Each is written once; a sort
/// stores only which bar, where and which note.
struct Looks {
    slide: Template<(Instance<Rectangle>, Point)>,
    flash: Template<(Instance<Rectangle>, Color)>,
    note: Template<u8>,
}

fn looks(instrument: &Instrument) -> Looks {
    Looks {
        // Ease-out starts at full speed, so a bar moved again mid-slide
        // turns towards its new place without stalling.
        slide: template(|(bar, to): (Instance<Rectangle>, Param<Point>)| {
            bar.position()
                .to(to)
                .over(MOVE_TIME)
                .ease(ease::cubic::ease_out)
                .interrupt()
        }),
        // Turn white, then fade back to the bar's own colour. A bar lit
        // again mid-fade lights up from where it is.
        flash: template(|(bar, color): (Instance<Rectangle>, Param<Color>)| {
            chain([
                bar.fill().to(WHITE).over(LIGHT_TIME),
                bar.fill().to(color).over(FADE_TIME),
            ])
            .interrupt()
        }),
        // At most two notes per 20 ms, so a 100k-bar sort sounds no busier
        // than a 64-bar one.
        note: template(|pitch: Param<u8>| instrument.note(pitch).over(NOTE_TIME))
            .limit(2, ms(20)),
    }
}
```

### A row of bars

```rust
/// The bars of one sort: `n` bars in one batch. Bar `v` shows value `v`,
/// so a value also names its bar.
struct Row {
    n: usize,
    bars: Handle<Batch<Rectangle>>,
}

impl Row {
    /// A hidden row, sorted. After the first sort it starts as slivers of
    /// `previous`'s bars, so swapping one row for the other is invisible.
    fn new(scene: &mut Scene, n: usize, previous: Option<&Row>) -> Self {
        let bars = scene.add(
            Batch::rectangles(n, |value| match previous {
                Some(previous) => previous.sliver(value, n),
                None => Row::sorted_bar(value, n),
            })
            .hidden(),
        );
        Self { n, bars }
    }

    /// Bar `value` of `n`, standing in its sorted slot.
    fn sorted_bar(value: usize, n: usize) -> Object<Rectangle> {
        Rectangle::new(bar_width(n), FULL_ROW.height(value, n))
            .anchor(anchor::BOTTOM)
            .position(FULL_ROW.base(value, n))
            .fill(bar_color(value, n))
    }

    /// Bar `value` of a finer row of `n` bars, drawn as the strip of this
    /// (sorted) row's bar that covers it: same height and colour, and a
    /// slice of its width.
    fn sliver(&self, value: usize, n: usize) -> Object<Rectangle> {
        let covered = value * self.n / n;
        // Where the new bar falls inside the old one, from 0 to 1.
        let within = (value * self.n) as f64 / n as f64 - covered as f64;
        let old_width = bar_width(self.n);
        let left = slot_x(covered, self.n) - old_width / 2.0;
        let width = old_width * self.n as f64 / n as f64;
        Rectangle::new(width, FULL_ROW.height(covered, self.n))
            .anchor(anchor::BOTTOM)
            .position((left + within * old_width + width / 2.0, FULL_ROW.baseline))
            .fill(bar_color(covered, self.n))
    }

    /// Eases every bar to its own sorted place, size and colour.
    fn settle(&self) -> Animation {
        let n = self.n;
        all([
            self.bars.position().to_each(|v| FULL_ROW.base(v, n)),
            self.bars.size().to_each(|v| Size::new(bar_width(n), FULL_ROW.height(v, n))),
            self.bars.fill().to_each(|v| bar_color(v, n)),
        ])
    }

    /// Slides the bars from sorted into `order`, left to right.
    fn shuffle(&self, order: &[u32]) -> Animation {
        let mut slot_of = vec![0; self.n];
        for (slot, &value) in order.iter().enumerate() {
            slot_of[value as usize] = slot;
        }
        let n = self.n;
        self.bars
            .position()
            .to_each(move |v| FULL_ROW.base(slot_of[v], n))
            .over(SHUFFLE_TIME)
    }

    /// Flashes the sorted bars left to right in about a second, whatever
    /// the count: a climb up the scale.
    fn sweep(&self, looks: &Looks) -> Animation {
        let (n, gap) = (self.n, SWEEP_TIME / self.n as u32);
        all([
            looks.flash
                .each(0..n, |v| (self.bars.at(v), bar_color(v, n)))
                .stagger(gap),
            looks.note.each(0..n, |v| bar_note(v, n)).stagger(gap),
        ])
    }
}
```

### Changing the bar count

```rust
/// With more bars, `to` starts as strips of `from`'s bars (see
/// `Row::new`), takes over, and the strips ease apart. With fewer,
/// `from`'s neighbouring bars ease together into `to`'s bars first. Each
/// part of the row keeps its colour, and the rows swap where they look the
/// same.
fn change_count(from: &Row, to: &Row) -> Animation {
    let (old, new) = (from.n, to.n);
    if new >= old {
        chain([from.bars.hide(), to.bars.show(), to.settle().over(RESIZE_TIME)])
    } else {
        chain([
            from.bars.reshape_each(|v| to.sliver(v, old)).over(RESIZE_TIME),
            from.bars.hide(),
            to.bars.show(),
        ])
    }
}
```

### Recording a sort

`Bars` keeps today's bookkeeping (main row, buffer, where each bar is),
with `bar_at` reduced to an array lookup because values name bars. Instead
of animations it records calls:

```rust
struct Bars<'a> {
    row: &'a Row,
    looks: &'a Looks,
    main: Vec<Option<usize>>,
    buffer: Vec<Option<usize>>,
    /// Where each bar (value) is.
    at: Vec<Loc>,
    split: bool,
    /// Finished parts: runs of beats, and the buffer row opening/closing.
    pieces: Vec<Piece>,
    /// The current run of beats.
    stream: Stream,
    lit: Vec<usize>,
    acted: bool,
}

enum Piece {
    Beats(Stream),
    Move(Animation),
}

impl Bars<'_> {
    fn less(&mut self, i: usize, j: usize) -> bool {
        self.start_beat();
        self.light(Main(i));
        self.light(Main(j));
        self.value(Main(i)) < self.value(Main(j))
    }

    fn swap(&mut self, i: usize, j: usize) {
        if i == j {
            return;
        }
        self.main.swap(i, j);
        self.join_beat();
        for slot in [i, j] {
            let bar = self.main[slot].expect("swapped an empty slot");
            self.at[bar] = Main(slot);
            self.place(bar);
        }
    }

    // `read` and `move_value` follow today's rules, recording calls the
    // same way. The first move ends the current run of beats, pushes
    // `Piece::Move(self.relayout())` to open the buffer row, and moves the
    // beat that decided it after the opening, as today.

    /// Lights the bar at `at` and plays its note, once per beat.
    fn light(&mut self, at: Loc) {
        let Some(bar) = *self.slot(at) else { return };
        if self.lit.contains(&bar) {
            return;
        }
        self.lit.push(bar);
        let n = self.row.n;
        self.stream.push(self.looks.flash.call((self.row.bars.at(bar), bar_color(bar, n))));
        self.stream.push(self.looks.note.call(bar_note(bar, n)));
    }

    /// Slides `bar` to wherever `at` says it is.
    fn place(&mut self, bar: usize) {
        let to = self.layout().base(self.at[bar], self.row.n);
        self.stream.push(self.looks.slide.call((self.row.bars.at(bar), to)));
    }

    /// Every bar to its place in the current layout, over `SPLIT_TIME`.
    fn relayout(&self) -> Animation {
        let (layout, at, n) = (self.layout(), self.at.clone(), self.row.n);
        all([
            self.row.bars.position().to_each(move |v| layout.base(at[v], n)),
            self.row.bars.size().to_each(move |v| Size::new(bar_width(n), layout.height(v, n))),
        ])
        .over(SPLIT_TIME)
    }

    /// The sort as one animation, with beats spaced so it lasts about
    /// `sort_length` (never slower than `BEAT`).
    fn finish(mut self) -> Animation {
        self.end_beats();
        if self.split {
            self.set_split(false);
        }
        let beats: usize = self.pieces.iter().map(Piece::beats).sum();
        let beat = (sort_length(self.row.n) / beats.max(1) as u32).min(BEAT);
        chain(self.pieces.into_iter().map(|piece| match piece {
            Piece::Beats(stream) => stream.flow(beat),
            Piece::Move(animation) => animation,
        }))
    }
}
```

### Putting the scene together

```rust
fn build_animation(instrument: &Instrument) -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    let title = scene.add(Text::new("").position((-SPREAD / 2.0, 320.0)).font_size(28.0).fill(WHITE));
    let count = scene.add(Text::new("").position((-SPREAD / 2.0, 288.0)).font_size(14.0).fill(WHITE));
    let looks = looks(instrument);

    let mut rng = SplitMix64(SEED);
    let mut steps = Vec::new();
    let mut previous: Option<Row> = None;
    for algorithm in ALGORITHMS {
        let n = algorithm.bars;
        let row = Row::new(&mut scene, n, previous.as_ref());
        steps.push(count.set_content(format!("{n} bars")));
        steps.push(match &previous {
            Some(previous) => change_count(previous, &row),
            None => row.bars.show(),
        });

        let mut order: Vec<u32> = (0..n as u32).collect();
        rng.shuffle(&mut order);
        steps.push(title.set_content("Shuffling"));
        steps.push(row.shuffle(&order));

        steps.push(title.set_content(algorithm.name));
        steps.push(wait(PAUSE_BEFORE));
        let mut bars = Bars::new(&row, &looks, &order);
        (algorithm.sort)(&mut bars);
        debug_assert!(bars.is_sorted(), "{} left bars unsorted", algorithm.name);
        steps.push(bars.finish());

        steps.push(wait(ms(200)));
        steps.push(row.sweep(&looks));
        steps.push(wait(PAUSE_AFTER));
        previous = Some(row);
    }
    scene.compile(steps)
}
```

### What it should cost (to verify in phase 4)

- **Building:** each sort runs once, recording 8–16 B per call. Notes over
  the limit are dropped when compiling.
- **Memory:** the largest sorts (counting sort and LSD radix at 65k–100k)
  record a few million calls each, tens of MB, plus snapshots of their
  Batch's arrays. The 48-bar bubble sort records a few thousand calls.
- **Each frame:**
  - the calls running now (at most about 140 ms of them), plus changed
    shapes uploaded to the GPU;
  - nothing at all for rows that aren't shown, and nothing for bars that
    didn't change;
  - with instancing, one draw call for the row.
- **A seek:** copy the nearest snapshot of that row's arrays and replay
  the calls since, about a millisecond at 100k bars.
- **Look at small counts:** the same as today. At large counts, bars
  narrower than a pixel blend into their average, and the sort's working
  area shows as a moving white band.
