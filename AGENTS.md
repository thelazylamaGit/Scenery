# Working on Scenery

Read [docs/architecture.md](docs/architecture.md) before changing crate
boundaries or the hosts; [docs/render.md](docs/render.md),
[docs/scenery-2d.md](docs/scenery-2d.md) and [docs/audio.md](docs/audio.md)
hold the design records. Crate READMEs explain individual APIs.

## Project direction

- Scenery is built for motion graphics and timelines: a world that can be
  changed and painted at any time, renderers behind one sink, and hosts that
  play a `Movie`. It depends on no animation library. MotionGfx
  (checked out at `../voxell/motiongfx`) builds on it; never add a MotionGfx dependency
  here (`scenery_render`'s independence test checks).
- `scenery_text` owns font shaping/layout; `scenery_2d` the world, objects
  and painter; `scenery_render` the sink, the display list and `Movie`, and
  the `scenery_render_*` crates the backends; `scenery_audio` sound
  resources, voices, mixing, scores, clock-driven playback and output.
- `scenery_player` is the lightweight player that ships with an animation:
  keep it small in binary size and compile time, with no UI framework.
  `zgui_editor` is the main editor and may grow; it depends on the player,
  never the reverse.
- Keep the API small. Improve the existing API before adding overlapping
  alternatives. Remove what nothing uses. Future ideas in the docs are not
  instructions to implement them.
- Only allocate what a case needs; check type sizes and per-item
  allocations when designing data structures.
- Report misuse with the caller's file and line (`#[track_caller]`).
- Measure before claiming a performance change. A/B CPU work by instruction
  count: `scripts/callgrind/ab.sh` (callgrind in WSL; usage in the script)
  builds a gungraun harness against a revision and the working tree, with
  one codegen unit so unchanged code keeps its counts. Read per-function
  counts before attributing a difference. Use Criterion through
  `scripts/bench.ps1` only for effects counts can't show, against a
  baseline saved in the same session.
- Preserve user edits. Commit finished, verified work in focused commits;
  don't push unless asked.

## Documentation

Follow the Rust API guidelines for doc comments: start with one sentence
saying what the item does, document every public item, and add `# Panics`,
`# Errors` and a short `# Examples` block on main entry points. Comments in
code explain *why*. Performance notes and measurements belong in `docs/`.
Update the architecture note and READMEs when a public API or limitation
changes.

## Verification

```sh
cargo fmt -- --check  # `--all` would also walk a patched zgui checkout
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --workspace --doc
# Every audio backend and the hosts' audio feature:
cargo clippy --workspace --all-features --all-targets -- -D warnings
cargo test --workspace --all-features --all-targets
cargo test -p scenery_audio --no-default-features --all-targets
for F in fundsp rustysynth symphonia cpal; do
  cargo test -p scenery_audio --no-default-features --features $F --all-targets
done
cargo doc --workspace --all-features --no-deps
```

A change to a public API MotionGfx uses (`Movie`, `View`, `Sink`, the
painter, scores, the hosts' `Window`) also needs MotionGfx's checks in
`../voxell/motiongfx` (its AGENTS.md). Report whether windows were visually
checked and whether audio was actually heard: compilation and offline
renders are neither.
