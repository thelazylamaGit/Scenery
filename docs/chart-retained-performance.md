# Retained chart axes: measurements and tradeoffs

Measured 2026-12-08 against Scenery 73a6dbb (before), using the same chart
harness for both builds. This measures authoring/compilation and CPU sampling;
there is no painting, GPU work or audio in the measured workloads.

## Implementation

The prepared binding graph already knows time readers, timeline writers and
which nodes depend on them. A compilation-only query follows that graph to
prove a computed scale constant. Its temporary byte flags are discarded; no
new flags or per-frame dependency tracing are added to ordinary bindings.
Constant scales plan from one sample instead of sampling the scene duration.
The proof is conservative: opaque Rust computations with changing upstream
inputs are treated as varying even if their outputs happen to stay constant.

An axis uses an ordinary cached computed fade clock. Inside merged fade
windows its output follows scene time. Between windows it returns one stable
representative time; zero-duration transitions are retained as boundaries too.
Unchanged clock output stops propagation through the existing binding system.
A clock with no transitions is removed from the time-wakeup list entirely.
The scale remains an independent input, so density/positions still update when
needed, and fades can continue after scale motion stops.

A private candidate index is built from the already-planned tick lifetimes.
Overlapping fade visits are merged. Moving its cursor forwards or backwards
changes a retained candidate set only at crossed boundaries. Sampling maps and
styles candidates, skips zero-presence ticks, and deactivates departing nodes
once. It does not reschedule or evaluate animations: core's baked timeline
remains the source of scale motion and arbitrary-time sampling.

This adds no public flags or alternate static chart API. It does not add
visibility culling for arbitrary scene bindings or hidden ancestor groups.

## Reproduction

Run in WSL with Valgrind and gungraun-runner 0.20.1 installed:

~~~sh
bash scripts/callgrind/ab.sh chart-retained 73a6dbb scripts/callgrind/charts \
    scenery_motiongfx scenery_chart scenery_2d scenery_text scenery_audio scenery_render
~~~

The script uses separate before/after targets, the same dependency checkouts,
release builds with one codegen unit, and the working-tree harness for both
sides. WSL Ubuntu, Rust release builds and Callgrind 3.26.0 were used. Saved
profiles for this session are under ~/mgfx-ab/chart-retained/results.

Each scene lasts six seconds. A static scale is accompanied by an unrelated
animated circle. Other cases animate a scale for one second, hold for four,
then return for one. The density case uses spacing-based presence. The many-
retained case pans a width-100 domain over 10,000 units with about eight ticks
visible at once, retaining the discovered keys for the return trip.
Compilation setup constructs the same scene description outside measurement.
Sampling setup compiles outside measurement. Forward and hold cases each
sample 120 times, over [0, 1) and [2, 3) seconds respectively; holds include the
initial jump from the compiled scene's starting state. Seek cases use 120
non-monotonic samples across the six-second scene.

## Instruction counts

Lower is less CPU work. These are complete measured operations, including
existing timeline and binding overhead, rather than isolated tick callbacks.
They are instruction counts, not elapsed-time or frame-rate claims.

| Operation | Before | After | Change |
| --- | ---: | ---: | ---: |
| Compile static axis | 23,806,734 | 2,479,444 | -89.59% |
| Compile zoom | 22,041,939 | 22,134,999 | +0.42% |
| Compile density zoom | 22,779,920 | 22,871,721 | +0.40% |
| Compile many retained ticks | 178,589,310 | 181,790,819 | +1.79% |
| Sample static axis, unrelated animation | 994,875 | 123,691 | -87.57% |
| Sample active zoom | 1,343,081 | 1,087,032 | -19.06% |
| Sample active density zoom | 1,466,204 | 1,364,673 | -6.92% |
| Sample active pan, many retained ticks | 53,798,552 | 743,820 | -98.62% |
| Sample zoom hold | 1,194,857 | 84,683 | -92.91% |
| Sample density hold | 1,194,497 | 84,452 | -92.93% |
| Sample hold, many retained ticks | 54,456,801 | 175,528 | -99.68% |
| Seek zoom | 1,286,528 | 738,791 | -42.57% |
| Seek density zoom | 1,322,765 | 809,610 | -38.79% |

Before indexing candidates, the many-retained active-pan count was 26,143,571:
skipping invisible styling alone still scanned every retained track. The index
reduced that to 743,820 and also improved the small active-zoom cases, which
justifies retaining the extra index code.

Function-level Callgrind inspection confirms the attribution: exclusive
instructions assigned directly to timed_presence in the many-retained active
pan drop from 13,120,107 to 98,694. The new index's update/apply functions are
present in the smaller after profile. Hold profiles stop visiting the axis
updater after the jump settles; their remaining work includes the ordinary
timeline, dirty-binding checks and a scalar fade-clock lookup. Other functions
inlined into presence evaluation have separate source-level attribution, so
those exclusive counts are not its complete inclusive cost.

## Storage and verification

Measured Windows x64 metadata sizes: Event is 24 bytes, ActiveTicks is 80 bytes
(including its vector headers), Option<ActiveTicks> is also 80 bytes, and
PlannedTicks is 56 bytes including the new fade-window vector header.
Buffers additionally hold two events per merged visit, candidate positions,
visibility flags and the peak candidate set. The candidate vector reserves
its measured peak capacity during initialisation at compile time; forward and
backward seeks do not grow it. Permanently present ticks need no event or
position buffers. Merged fade windows release their unused capacity.

The tradeoff is slightly more dynamic compilation and retained metadata for
less playback work. Active clocks still make one scalar window lookup per
time change; held axes do not walk/style/write their ticks. New retained
bookkeeping allocates during compilation, not during playback.

Tests check constant computed sources, indirect bound property/time inputs,
returning zooms, holds, fades continuing after scale motion stops, zero-duration
fades, inactive styling suppression, overlapping visits, seeking and stable
candidate capacity. Affected-package default/all-feature tests, Clippy,
doctests, strict rustdoc and the NVIDIA example build were checked. No workspace-
wide checks ran; no live window or audio playback was checked for this change.

The benchmark harness was formatted, built and profiled in WSL. WSL Clippy
was unavailable (the component is not installed); library Clippy ran on Windows.
