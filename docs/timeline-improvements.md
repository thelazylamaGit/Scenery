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
