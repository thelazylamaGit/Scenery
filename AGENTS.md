# Working on Scenery

Read [docs/architecture.md](docs/architecture.md) before changing crate
boundaries or the hosts, and
[docs/authoring-architecture.md](docs/authoring-architecture.md) and
[docs/authoring-redesign.md](docs/authoring-redesign.md) before changing how
animations are authored and compiled. [docs/render.md](docs/render.md),
[docs/scenery-2d.md](docs/scenery-2d.md), [docs/layout.md](docs/layout.md),
[docs/audio.md](docs/audio.md), [docs/scenery-ui.md](docs/scenery-ui.md),
[docs/scripting.md](docs/scripting.md) and [docs/svg.md](docs/svg.md) hold the engine's design records.
[docs/scenery-editor.md](docs/scenery-editor.md) plans an editor for scripts
and how it and the player share the work; read it before adding to either.
[docs/line-tips-proposal.md](docs/line-tips-proposal.md) is an idea not
started. [docs/platform-issues.md](docs/platform-issues.md) lists known window,
swapchain and shader problems from the platform or dependencies, and when
each is worth patching. Crate READMEs explain individual APIs;
example source is the reference for working usage.

## Project direction

- Build a concise, strongly typed Rust motion-graphics authoring experience,
  inspired by Motion Canvas and Manim: procedural code, reusable components,
  and seeking through orchestrated animations.
- The engine is built for motion graphics and timelines: a world that can
  be changed and painted at any time, renderers behind one sink, and hosts
  that play a `Movie`. Engine crates depend on no animation library; only
  the crate named for MotionGfx (`scenery_motiongfx`) and the examples use
  MotionGfx. The exception is `motiongfx_interp`, curve and spring maths
  with no timeline, whose easings `scenery_ui_style` uses
  (`scenery_render`'s independence test checks).
- `scenery_text` owns font shaping/layout; `scenery_chart` chart maths
  (scales, ticks, formats, curves; no scene types); `scenery_2d` the world, objects
  and painter; `scenery_render` the sink, the display list and `Movie`, and
  the `scenery_render_*` crates the backends; `scenery_audio` sound
  resources, voices, mixing, scores, clock-driven playback and output.
- `scenery_player` is what a movie is viewed in, and ships with an
  animation: keep it small in binary size and compile time. It is an app on
  `scenery_ui` and `scenery_ui_winit`, which opens its window;
  `scenery_present` shows frames in any window. `scenery_ui` depends on
  neither winit nor wgpu.
  Keep window/GPU setup and playback controls out of animation
  descriptions.
- MotionGfx comes from [the fork](https://github.com/thelazylamaGit/motiongfx)
  (checked out at `../voxell/motiongfx`). `scenery_motiongfx` owns the shared
  scene, sampling and compiled-scene sound; its `canvas` module authors 2D
  objects on `scenery_2d`, and `canvas::PaintedScene` makes a compiled
  scene a `Movie`. Keep core's timeline,
  interpolation, baking and sampling as the foundation; don't add a
  competing timeline or evaluator. A change that needs core goes in the
  fork, as its own upstreamable change.
- Animations are values (`Animation`), combined with `chain`/`all`/`flow`/
  `wait`/`marker` and passed to `scene.compile(..)`.
- Prefer explicit object creation and understandable animated properties.
  Short examples must still describe their objects, math, and animation;
  hiding a demonstration behind an example-specific binding is not an API
  gain.
- Keep the API small. Improve the existing API before adding overlapping
  alternatives, a general UI framework, ECS, or a new reactive framework.
  Remove what nothing uses. Future ideas in the docs are not instructions
  to implement them.
- Only allocate what a case needs; check type sizes and per-item
  allocations when designing data structures.
- Preserve user edits. Commit finished, verified work in focused commits;
  don't push unless asked.

## Authoring and correctness

- Reactive inputs are standalone `signal(..)`, `.map(..)`, `computed(..)`
  and `computed!`. Prefer expression closures for simple math; explicit
  `return` is welcome in multi-statement calculations.
- Borrow named reusable signal/computed descriptions in builders; inline
  temporaries can move. Explain ownership clearly to users new to Rust.
- Preserve arbitrary-time sampling, including backward seeks.
- Report mistakes with the caller's file and line: `#[track_caller]`
  panics for misuse visible while building, collected `compile` errors for
  problems found while compiling.
- Measure before claiming a performance change (setup, sampling and
  rendering are separate costs). A/B CPU work by instruction count:
  `scripts/callgrind/ab.sh` (callgrind in WSL; usage in the script) builds
  a gungraun harness against a revision and the working tree, with one
  codegen unit so unchanged code keeps its counts. Read per-function counts
  before attributing a difference. Use Criterion through `scripts/bench.ps1`
  only for effects counts can't show, against a baseline saved in the same
  session.

## Documentation

Follow the Rust API guidelines for doc comments: start with one sentence
saying what the item does, document every public item, and add `# Panics`,
`# Errors` and a short `# Examples` block on main entry points. Comments in
code explain *why*. Performance notes and measurements belong in `docs/`.
Update the architecture notes and READMEs when a public API or limitation
changes.

## Forks

MotionGfx, MathRax and softbuffer are path dependencies on the sibling
checkouts, so changes to them build here without pushing. winit is patched
to its checkout under `[patch.crates-io]`, so that `accesskit_winit` and
`ui-events-winit` use it too; a project that depends on Scenery needs the
same patch in its own `Cargo.toml`.

## Verification

Check what a change can affect, and no more: the crates it touches, and
those that use what it changed. For a slider, say:

```sh
P="-p scenery_ui_primitives -p scenery_ui_components -p scenery_ui_winit"
cargo fmt $P -- --check  # `--all` would also walk patched checkouts
cargo clippy $P --all-targets -- -D warnings
cargo test $P  # doc tests included
cargo doc $P --no-deps  # when doc comments changed
```

Test behaviour, not tunable values: a duration, size or colour picked for
its look should be free to change without breaking a test. Measure it in the
test, or compare before and after.

Don't run again what passed on the same code. Add a crate's features only
if the change touches code behind them (`--all-features`), and for
`scenery_audio`, or what `scenery_motiongfx` does with it, each backend:

```sh
cargo test -p scenery_audio -p scenery_motiongfx --no-default-features --all-targets
for F in fundsp rustysynth symphonia cpal; do
  cargo test -p scenery_audio --no-default-features --features $F --all-targets
  cargo test -p scenery_motiongfx --no-default-features --features $F --all-targets
done
```

The whole workspace (`--workspace`) is for a change that reaches most of it:
the public API of a crate that many use, a shared dependency or the
toolchain.

A change that needs a MotionGfx core change is verified in both
repositories (the fork's AGENTS.md). A large feature gets an example app that shows it
and what its code looks like. Every example has a headless
build-and-sample test; avoid assertions that merely repeat an example's
authored sequence. Report whether windows were visually checked and
whether audio was actually heard: compilation and offline renders are
neither.
