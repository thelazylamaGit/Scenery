# scenery_ui

A retained UI framework, drawn through `scenery_render`, so every backend
draws it, the CPU included. Its design, and the order it is built in, are
in [docs/scenery-ui.md](../../docs/scenery-ui.md).

Built so far (step 1, the core):

- `arena`: the storage nodes live in. Values stay at the same address for
  as long as they live, keys are 8 bytes (`Option` of one too), a stale
  key resolves to nothing, and removed values stay readable until
  `recycle`, once per frame, drops them and reuses their slots.
- `Ui`: windows with a content root and an overlay; nodes (`View`,
  `Text`, `Custom`) linked as trees, each record one cache line; mount,
  move (keeping state, across roots and windows) and remove, refused with
  a `TreeError` rather than a panic; preorder walks over the links; dirty
  flags marked up to the first ancestor that already knows.
- Builders: `view()`, `text(..)`, `custom(widget)` and strings, through
  `IntoNode`.
- `harness::Harness`: one window, no event loop or GPU, and an outline of
  the trees for tests.

Next: layout, text and paint (step 2), after per-corner radii.
