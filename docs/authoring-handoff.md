# Scenery authoring handoff

Resume at [What to do next](authoring-refactor.md#what-to-do-next) in the
roadmap, which owns progress and priorities. The first implementation slice
below has landed and is kept for its reasoning. Check both working trees
and newer commits before editing, and agree on designs before implementing
them.

## Orientation

Read the applicable AGENTS.md files first. Scenery is the main repository
at `C:/Files/Code/Rust/Scenery`. From `voxell/motiongfx` use `../../Scenery`.
The external facade consumer is `../scenery_animation` relative to Scenery.
The next change should fit in `scenery_motiongfx` and its tests.

- [Roadmap](authoring-refactor.md) gives the implementation order.
- [Getter audit](authoring-extensions.md#when-property-implementations-should-differ)
  explains the storage differences. The following section records the
  compiler probes and a proposed custom handle API.
- [Current authoring architecture](authoring-architecture.md),
  [engine architecture](architecture.md) and [extension guide](extensions.md)
  describe the existing systems. [Redesign](authoring-redesign.md) records
  earlier decisions.
- [Animation typestate](animation-typestate.md) is a later phase.
  [Timeline improvements](timeline-improvements.md) are a separate backlog.
  Keep MotionGfx baking, arbitrary-time sampling and backwards seeks.

## Landed versus proposed

- `ca78813` enabled ordinary reactive reads and writes on selections.
  `64f5ac2` made `Fillable::Fill` guarantee both animation and reactive reads.
- `0e0b5e5` completed 5B.4. The internal `descriptors!` macro still exists.
  It shares field expansion with `properties!`. The old `markers!` and
  `selection_fields!` macros are gone. The public selection marker module
  remains. Equation edits use private generated getters.
- `8b2d989` and `f55e586` are investigations and plans. Generic associated
  targets, caller-owned marker modules and a storage-only `fields!` syntax
  are proposals. The temporary probes were removed. The latest audit takes
  priority over the earlier proposal to change the public trait immediately.

## First implementation slice (landed)

1. Read `crates/scenery_motiongfx/src/properties.rs`, `canvas/fields.rs`
   and `canvas/group.rs`. Compare the existing marker-only expansion with
   `impl Handle<Group>`. All eleven getters construct a target from the
   same node ID. Clip, Mask and ClipPath have distinct storage types.
2. Declare each field, path, behaviour and doc comment once. Generate
   direct getters alongside markers with one identity conversion per
   receiver or group. Prefer a small private expansion using the existing
   parser. Show the resulting Group declaration and one expanded getter
   before applying a new syntax across the library. Avoid a keyword per
   special case. Leave the public handle contract alone for this slice.
3. Preserve by-value receivers. Builders pass methods such as
   `Handle::clip` as function pointers. Keep optional storage creation,
   binding registration and compound mask configuration handwritten.
   Preserve public marker paths, discrete clip paths, whole radii and
   four individual corners. Compare field keys and overlap diagnostics.
4. Verify fixed and bound clips, setting radius before clip, mask fields,
   animation and backward seeks. Check existing tests before adding new
   coverage. Review the net duplication removed including helper code.
   Commit this slice independently once verified.
5. Reuse the pattern for five Shadow and nine Layout subfields, then
   eight shared node getters where bounds allow. Keep indexed shadow
   selection, whole-layout FLIP and gradient opt-ins explicit. A single
   handle can address both typed kind IDs and NodeId. Avoid a blanket
   identity choice that breaks one of those paths.

## Decision rules and follow-up

The user values one readable declaration, few keywords, ordinary Rust
traits, public extension parity and measured performance. Redesign an
incidental old API before adding a permanent exception. Explain genuine
blockers before introducing workarounds. Keep estimates in files and lines.

Direct targets already have an ID. Deferred targets hold a query until
registration or lowering. Only text and math selections currently need
the built-in resolver. Keep lazy registration, equivalent range identity,
read-only paint precedence and inherited fill. No deferred work is needed
for Group. The generic associated target and the macro and `Object` renames
are deferred, with reasons in the roadmap.

## Verification starting point

Run from Scenery and follow AGENTS.md for additional checks. Use the
Callgrind harness before claiming performance improvements.

```sh
cargo fmt -p scenery_motiongfx -- --check
cargo test -p scenery_motiongfx -p scenery --features math,layout,time --tests
cargo test -p scenery_motiongfx --features math,layout,time --doc
cargo test -p scenery_motiongfx --no-default-features --tests
cargo clippy -p scenery_motiongfx --features math,layout,time --all-targets -- -D warnings
cargo test -p scenery_examples --examples
cargo check --manifest-path ../scenery_animation/Cargo.toml
```
