# Scenery integration migration

Authoring foundations, audio extraction and the 2D authoring layer are
implemented. `motiongfx_authoring` lives in `scenery_motiongfx`, and its
`canvas` module authors 2D objects on `scenery_2d`; `motiongfx_2d` is gone
(phase 9 of [the plan](scenery-plan.md)).

## Implemented boundaries

- `scenery_audio`: shared sound resources, synth/SoundFont voice factories,
  decoding, neutral timed scores, offline mixing, direct-trigger `Controller`,
  audio-thread `Mixer` and CPAL stream ownership. No MotionGfx dependency,
  including `motiongfx_interp`.
- `scenery_motiongfx::audio`: note/sample animations, compiled-scene event
  collection, forward/backward score playback, speed, anchoring and the CPAL
  convenience wrapper. Features forward all four audio backends.
- Existing host and sorting example import the integration's audio module.
  Window clock synchronization remains in the old host pending phase 11.
- Generic authoring, compile errors, caller locations and arbitrary seeking
  are preserved; `canvas` builds on the same object-definition seam any
  model uses.

`scenery_motiongfx` may ultimately remain beside `bevy_motiongfx`. The editor
and personal examples can be a separate application depending on it. This
milestone does not create or push any repository.

## The canvas layer against `motiongfx_2d`

Phase 9 kept the builder and handle API, so the examples changed only their
imports, with three exceptions: `radius_area` builds its line tip with
`LineTip::rounded_triangle`; `bezier_explainer`'s labels are children of their
points, so they inherit the points' opacity and draw right after them (53 of
its 59 frame fingerprints changed, all from that order; pixel-identical at 49
full-size frames); and the 2D layer has no `bind_mut` targets, which nothing
used. Every other example kept every frame fingerprint.

Reading a sampled value is indexing with the field that animates it,
`compiled[dot.opacity()]`, or with a handle for the object's own data,
`compiled[title].selections()`. Position and opacity live on the world's
nodes, not in each object, so the old `compiled.get(dot).opacity` had no
equivalent.

Instruction counts, WSL Ubuntu, callgrind, 2026-12-04, against `338d506`
(`motiongfx_2d`) with the same core checkout:

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Frame: sample and paint 1k moving circles, 60 frames | 70,038,942 | 68,940,753 | -1.57% |
| Add 1k circles | 746,470 | 1,173,716 | +57.2% |
| Add 10k circles | 6,725,049 | 11,573,119 | +72.1% |
| Compile 1k | 64,826,068 | 64,396,848 | -0.66% |
| Compile 10k | 645,289,909 | 644,248,884 | -0.16% |
| Sample forward, 1k | 94,477,906 | 95,190,649 | +0.75% |
| Sample forward, 10k | 250,891,213 | 252,906,183 | +0.80% |
| Seek backward, 1k | 105,971,242 | 106,746,284 | +0.73% |
| Seek backward, 10k | 365,331,187 | 367,864,930 | +0.69% |

The first port cost the frame 5.2% and sampling 1.9%. Painting rebuilt each
circle's local transform, sine and cosine included, though `update` had just
composed it into the world transform; it now paints from that (scenery_2d
painting 10k flat -8.9%, 10k nested -21.5%). A sampled write cost about 54
instructions in a call that didn't inline: the change bitsets grew on every
write, and the canvas forwards and kind accessors weren't `#[inline]`. They
now grow when a row is added and everything inlines into core's sampling
loop.

What remains per sampled write is the generational ID check (about 3
instructions) and two change bits; core's lens lookup, about 200
instructions a write in both versions, was far larger (phase 5's dense
sampling, below, now resolves it once when baking). Adding an object costs
a node row in each column (~200 instructions), a hierarchy entry (~145), a
kind row (~110) and setting the initial transform and opacity (~145); adding
and compiling together is unchanged at 1k and +0.6% at 10k.

After replacing the per-row change bitsets with one flag per column set
(nothing read the rows; see scenery-2d.md), against the same `motiongfx_2d`
baseline on 2026-12-05 (`534ec21` plus the change):

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Frame, 1k, 60 frames | 70,038,942 | 68,224,708 | -2.59% |
| Add 1k circles | 746,470 | 1,034,449 | +38.6% |
| Add 10k circles | 6,725,049 | 10,201,174 | +51.7% |
| Compile 1k | 64,826,068 | 64,327,829 | -0.77% |
| Compile 10k | 645,289,909 | 643,874,717 | -0.22% |
| Sample forward, 1k | 94,477,906 | 94,499,908 | +0.02% |
| Sample forward, 10k | 250,891,213 | 251,143,790 | +0.10% |
| Seek backward, 1k | 105,971,242 | 105,987,926 | +0.02% |
| Seek backward, 10k | 365,331,187 | 365,513,582 | +0.05% |

Adding remains the gap. Per object at 10k: about 54 instructions growing
around ten columns (node fields, tree, slots) where `motiongfx_2d` grew one
list per kind, about 85 in the tree insert, and about 63 pushing node rows.
Adding is about 1.6% of adding and compiling together.

Tried and reverted (2026-12-05, against `11f0698`): storing the tree's
parent column as `Option<NonZeroU32>` (4 bytes instead of 8) and skipping
the children reset for new slots. Adding moved +0.002% at 1k and -0.44% at
10k, while the extra subtraction on every parent read cost the frame
+0.30% and 10k sampling +0.14%. Reserving for arrays was also considered
and left out: it needs a public trait for a capacity hint, covers only
array adds and only the node columns, and the measured workload adds one
object at a time.

Core's dense sampling (phase 5, fork `ab7cc2d` and `f373803`, [sampling.md](https://github.com/thelazylamaGit/motiongfx/blob/5e99dce/docs/sampling.md))
builds each clip's sampler (its segment, curve, lens and subject) as the
clip bakes, so a sampled write no longer looks anything up. Against the same
`motiongfx_2d` baseline, 2026-12-05:

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Frame, 1k, 60 frames | 70,038,942 | 38,095,911 | -45.6% |
| Add 1k circles | 746,470 | 1,034,520 | +38.6% |
| Add 10k circles | 6,725,049 | 10,200,126 | +51.7% |
| Compile 1k | 64,826,068 | 66,253,169 | +2.2% |
| Compile 10k | 645,289,909 | 659,068,700 | +2.1% |
| Sample forward, 1k | 94,477,906 | 39,235,022 | -58.5% |
| Sample forward, 10k | 250,891,213 | 114,428,346 | -54.4% |
| Seek backward, 1k | 105,971,242 | 46,270,448 | -56.3% |
| Seek backward, 10k | 365,331,187 | 184,280,580 | -49.6% |

Compiling pays one sampler allocation per clip, which sampling recovers
within about four frames. `CompiledScene` no longer keeps the registry.

Adding objects with their placement in one step (`scenery_2d::Insert`, which
also brought `add_to` for children) removed the separate transform
and opacity writes, each a second lookup: adding 1k circles fell from
1,173,416 to 1,108,046 instructions (-5.6%; +48.4% against `motiongfx_2d`)
and 10k from 11,573,729 to 10,921,513 (-5.6%; +62.4%). Compiling, sampling,
seeking and the frame stayed within 0.2% of `4999eaa`. Run with:

```sh
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/Scenery/scripts/callgrind/ab.sh canvas-frame 338d506 scripts/callgrind/frame motiongfx_2d scenery_motiongfx scenery_audio scenery_text scenery_render scenery_render_vello scenery_2d'
```

(`338d506`'s harness imported `motiongfx_2d`; the comparison used a
`Cargo.before.toml` and a feature to switch the imports, since removed.)

## Authoring instruction counts

Baseline: `0f19f48`, before the authoring/audio move. The unchanged
`scripts/callgrind/authoring` harness creates 1k/10k circles, one tenth with
computed radii, then authors moves, scales, colours, opacity and springs plus
a shared signal animation. Painting/GPU work are excluded. Compilation and
sampling are measured separately; each sweep samples 120 steps. Owned state
is returned to keep destruction outside the measured region.

| Case | Before 1k | After 1k | Change | Before 10k | After 10k | Change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Object creation | 781,438 | 777,355 | -0.522% | 7,071,981 | 7,027,602 | -0.628% |
| Author/lower/compile/bake | 68,381,923 | 68,336,437 | -0.067% | 761,282,866 | 680,309,875 | -10.636% |
| Forward sweep | 105,942,173 | 104,181,033 | -1.662% | 276,625,135 | 274,893,698 | -0.626% |
| Backward sweep | 118,872,246 | 116,304,835 | -2.160% | 403,269,959 | 395,598,681 | -1.902% |

The initial rename increased forward-sampling instructions slightly. Profiling
located the hot work in core's queued-field sort. Comparing two sample times
on the same side of the playhead needs no duration subtraction; equal times
can return immediately. The replacement comparator retains exact distance
ordering. A reference comparison includes `Duration::MAX`, and randomized
queue tests still compare with the original absolute-distance rule.

Compilation also scanned every binding writer for each destination/read.
A temporary index now groups writers by object, borrowing existing keys and
preserving registration order. One hash table plus one flat chain array
avoids a vector allocation per object. It is discarded after preparation;
there is no new per-frame lookup, allocation or persistent index. On x86-64,
chain entries are 24 bytes and hash entries contain a borrowed key and index
(16 bytes before table metadata). A full-scan equivalence test covers typed
IDs, distinct source types, repeated destinations and registration order.
Object setup also removes one redundant binding-replacement pass.

### Compile cost after springs (2026-12-05)

With each distinct spring prepared once (`79b922b`), compiling 1k circles
takes 45.2M instructions. About a third of that is lowering animations into
fragments: the authoring layer itself, roughly 3,300 instructions per
action. Sorting is about 29%, and baking and vector growth most of the rest.

Binding preparation sorted every animated sequence of every track by
(subject, source type), so that each bound property could binary-search for
the sequences it overlaps. That was one sort of all 5,000 sequences for 100
bound radii: 3.4M instructions. It now asks each track directly
(`Track::subject_sequences`, fork `5971171`), which binary-searches the
order the track already keeps, with no sorted copy:

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Compile 1k | 45,185,728 | 41,574,055 | -8.0% |
| Compile 10k | 447,985,071 | 402,170,985 | -10.2% |
| Sample forward / seek backward | | | ±0.01% |

A scene that binds no animated properties never ran the sort, so it gains
nothing. The fork's compile then also sorted each track's sequences twice. Sorting
them once looked cheaper, but measured 8.7% to 17.7% slower (fork
`5e99dce`, `docs/compile-order.md`), so both sorts stayed until the move to
upstream's 0.5 core, which has no tracks or sequences.

These results measure authoring foundations on the existing Canvas backend.
They do not establish the performance of the future Scenery graphics port.

```powershell
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh authoring-native 0f19f48 scripts/callgrind/authoring motiongfx motiongfx_interp motiongfx_authoring:scenery_motiongfx motiongfx_audio:scenery_audio motiongfx_2d peniko_motiongfx scenery_text scenery_render scenery_render_vello scenery_2d'
```

## Audio instruction counts

The same baseline revision, `scripts/callgrind/audio`, 100 sample events,
48 kHz, with no device and no synth backend. Before/after harness manifests
select the old audio crate or the new integration; the authored workload
and measured operations are identical. These are instructions, not timings.

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Collect compiled-scene score | 15,741 | 15,549 | −1.220% |
| Offline rendering | 3,457,204 | 3,457,205 | +0.00003% |
| Live advance + callbacks | 3,877,986 | 3,876,846 | −0.029% |

Measured with one codegen unit per crate (`ab.sh` sets it): with the
default partitioning the unchanged engine's render body reported +0.49%.
Score construction takes events in start order, as the timeline produces
them, and checks that order only in debug builds. The hot controller and score queries are `#[inline]` so live playback
inlines across crate boundaries as it did inside one crate; with the player
in `scenery_audio`, `schedule_at` and `collect_finished` are
`#[inline(always)]`, since LLVM otherwise kept them out of line (+0.095%). The
offline renderer and voice engine keep their original algorithms. This
workload does not benchmark synthesis or decoding.

```powershell
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh audio-fix 0f19f48 scripts/callgrind/audio motiongfx motiongfx_interp motiongfx_authoring:scenery_motiongfx motiongfx_audio:scenery_audio scenery_2d scenery_text scenery_render peniko_motiongfx'
```

## Frame instruction counts across the split

`scripts/callgrind/frame`: 1,000 animated circles sampled and painted into a
display list for 60 frames, the per-frame work of the player and editor.
Against `9d6ad32`, the last revision before the hosts took a `Movie`, with
the view opaque to the optimiser as a window's is:

| Path after the split | Before | After | Change |
| --- | ---: | ---: | ---: |
| `PaintedScene` through `Movie::paint` | 69,929,472 | 70,052,262 | +0.176% |
| Same frame calling the painter directly | 69,925,552 | 70,055,942 | +0.186% |

The `Movie` wrapper costs nothing; both paths sit 2 instructions per circle
above the old code, in the paint loop's generated code now that
`View::screen_transform` comes from another crate. Without its `#[inline]`
the difference grows to +0.31%. With a compile-time constant view the old
private `screen` folded further (+0.41%), which a window never allows.

`ab.sh` supports `old_name:new_name` crate arguments and optional
`Cargo.before.toml` / `Cargo.after.toml` harness manifests for import changes.

## Verification and next work

Run the exact package-limited commands in [AGENTS.md](https://github.com/thelazylamaGit/motiongfx/blob/main/AGENTS.md), including
individual audio features, all-feature host/editor checks, core tests,
no-default-features core checking and diagnostics clippy. The manifest guard
includes `scenery_audio` and excludes only the `scenery_motiongfx` integration.
See [the Rust review](scenery-integration-review.md).

Next: implement full Scenery handles and builders, node-field sources,
selection queries and world update/lifetime hooks; port graphics with parity
and authoring measurements; then split windowing from timeline controls,
move the editor and examples, and add a Scenery-only simulation. Phase 8's
open M7/morphing/gathering questions are recorded in [scenery-2d.md](scenery-2d.md).
No window was visually checked and no audio was heard during this milestone.
