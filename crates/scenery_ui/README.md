# scenery_ui

A retained UI framework, drawn through `scenery_render`, so every backend
draws it, the CPU included. Its design, and the order it is built in, are
in [docs/scenery-ui.md](../../docs/scenery-ui.md).

Built so far:

- `arena`: the storage nodes will live in. Values stay at the same
  address for as long as they live, keys are 8 bytes (`Option` of one
  too), a stale key resolves to nothing, and removed values are dropped,
  and their slots reused, only at `recycle`, once per frame.
