# Scenery integration migration

Authoring foundations and audio extraction are implemented. `motiongfx_authoring`
now lives in `scenery_motiongfx`; the old graphics builders still use it from
`motiongfx_2d`. The complete Scenery graphics API is the next milestone.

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
  are preserved. (A test-only Circle prototype against `scenery_2d::World`
  was removed after the repository split; `motiongfx_2d` exercises the same
  object-definition seam.)

`scenery_motiongfx` may ultimately remain beside `bevy_motiongfx`. The editor
and personal examples can be a separate application depending on it. This
milestone does not create or push any repository.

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
