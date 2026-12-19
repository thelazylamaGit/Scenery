# Potential MotionGfx and timeline improvements

Keep MotionGfx as Scenery's timeline. Scenery consumes the authoring tree
during compilation, then MotionGfx samples directly into the world. A
specialised replacement has no demonstrated advantage for equivalent
semantics. Keep these investigations independent of the property migration.

## Scenery

- In Phase 6 trace one ordinary change, a prepared path and a return through
  `animation.rs`. Share repeated timing, registration and diagnostics only
  where the cases have the same semantics. Preserve external `Step` authors'
  access to lowering and the source location of errors.
- Count allocations and measure the size of `Animation<M>` before considering
  inline storage for common steps. Compare construction and compilation
  separately. Preserve cheap cloning, heterogeneous arrays, iterators and
  downstream models.
- Compare simultaneous and staggered inherited starts. Each distinct start
  currently requires a preparation sample. Check whether targeted sampling
  is warranted before introducing a general dependency scheduler.

## Fill and stroke storage

Sharing a Rust stroke type or a typed field projection can leave values
inline on each shape. Moving values to separate dense arrays changes memory
layout and ID lookup. Treat that as an independent engine decision.

MotionGfx's `Timeline::sample_queued_actions` dispatches queued samplers.
Each writes through a subject and lens. Separate arrays alone do not make
that queue traverse contiguous addresses. Painting in `scenery_2d` reads
geometry and style together in scene order. Preserve stacking, clipping,
overlapping writes, reactive dependencies and backwards seeks.

If profiling points to scattered writes, first try grouping independent
queued writes by storage and field, retaining the sparse path. Compare
existing storage against one dense prototype only if paint or sampling
profiles justify it. Use the same mixed shapes with a few animated colours
and then most colours animated. Include a paint-only control and measure
sampling, paint preparation, end-to-end time and memory including ID maps.
Use elapsed time for locality effects that instruction counts miss. Avoid
scanning static fills or strokes just to find animated ones.

## MotionGfx

- Compare the current boxed sampler per clip with typed batches indexed
  from the existing queue. Measure memory, allocation count, indirect calls
  and cache behaviour. Preserve queue order when field paths overlap.
  Avoid a fixed list of Scenery types in core.
- Review independent sequence baking when a second consumer needs it.
  Check the delayed first sampler's restoration callback and scratch reuse.
  Preserve held entrances, interruptions, return values and single execution
  of user calculations. Keep each improvement independently upstreamable.

## Evidence required

Use the same scenes and features on both sides. Pin both checkouts because
Scenery's A/B harness uses the same local MotionGfx dependency for each
Scenery revision. Compare setup, baking, forwards, backwards and shuffled
seeks for sparse and dense tracks, nested fields and reactive signals.
Record Callgrind instruction counts and per-function attribution. Use
Criterion for effects those counts cannot capture. Verify sampled values
and rendered output before interpreting a speed difference.
