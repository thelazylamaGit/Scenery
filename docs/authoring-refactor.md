# Simpler property and animation authoring

Follow the [public extension design](authoring-extensions.md) for the
planned changes. The [current architecture](authoring-architecture.md)
and [extension guide](extensions.md) describe the shipped API.
[Animation typestate](animation-typestate.md) covers timing and composition.

## What should get easier?

A contributor should declare each field once per target, with its name,
storage path, type and any exceptional behaviour. An external author should
be able to ship a component, a preset or an animatable property without
copying a Scenery macro or importing a private module.

Keep MotionGfx as the only timeline and evaluator. Keep animation, timing
markers and derived authoring metadata out of the engine. Preserve arbitrary
seeks, reactive reads, field identity, overlap diagnostics and existing
animation timing. Judge the refactor by the work needed to add the next
feature and by the resulting public signatures. Count generated code,
compile time and maintenance of new infrastructure in that assessment.

## When an existing API needs an exception

First identify what the exception lets an author do. If it only preserves
an earlier API choice, redesign that API before complicating the shared
implementation. For example, separate stroke colour and width setters
remove a generator exception. Deferred selection lookup still earns its
place because unused queries should register nothing.

### Object builders and timing typestate

Keep ordinary builder inputs replaceable in the first migration. Applying
a style and then overriding its colour is useful. The [timing
pilot](animation-typestate.md) addresses single-use animation settings
such as duration. It does not track every property on an object.

A future `outline(color, width)` extension could enforce single assignment
if the underlying builder tracks both fields. Require both unset and return
the builder with both set. Then neither `stroke` nor `stroke_width` is
available, and setting either first rules out `outline`. A helper returning
the unchanged builder type cannot enforce this. Before adopting such a rule,
test style overrides, conditional construction, third-party helper signatures
and compile time. Keep the rule confined to construction so a handle can
still animate the same fields after insertion.

## Implementation order

### 1. Establish the public extension contract

- [x] Build a small downstream fixture using only documented public imports.
  Start with an integration test. Use a separate consumer manifest when
  checking renamed dependencies, default features and optional derives.
  Record private APIs it would need, explicit generic arguments, conversions
  and lines of hand-written glue. Keep the fixture as a regression test.
- [x] Cover a reusable label-and-shape [component](../crates/scenery_motiongfx/src/canvas/component.rs)
  exposing handles, a Pop-style extension trait on existing handles, and a
  replacement preset shared by `replace_with` and `replace_all_with`.
  Test a free function and a trait method. Compile with and without math.
- [x] Exercise a user-owned model and ID through [WorldObject](../crates/scenery_motiongfx/src/scene.rs),
  [Field and Target](../crates/scenery_motiongfx/src/target.rs), a reactive
  binding and a custom [Step](../crates/scenery_motiongfx/src/animation.rs).
  Include a discrete number alongside a continuous number. Require useful
  diagnostics at the consumer's call site and direct seeks in both directions.

The [extension guide](extensions.md) covers three entry points. Start with functions and
extension traits for animation libraries, use components for composite
visuals, and use custom model storage and steps for specialised data.
Keep low-level traits out of the everyday prelude unless method lookup
requires them. Document what authors can implement, what Scenery implements
for them and which invariants remain internal.

#### Baseline at 9486423

The [facade integration test](../tests/extensions.rs) passes with default
features disabled both with and without math. The component and trait take
about 25 lines together. The model, ID, two markers, typed constants and
fallible step take about 60 lines. No private imports or explicit conversions
are needed. Each target names four types once. The step converts its target
with `.property()` and names the model in its context. The canvas prelude
specialises Scene and Animation, so the custom model uses qualified names.
The discrete choice still lives inside the marker's property constructor.

The sibling scenery_animation manifest already tests the default player
and editor with math and only scenery as a direct dependency. Its headless
test paints a morph backwards. It does not exercise dependency renaming
or derives. Check those separately if public macros or derives are added.

### 2. Establish the baseline before changing signatures

- [x] Audit the [architecture and migration inventory](authoring-extensions.md)
  across all nine `object!` callers, manual markers, chart views, grids,
  signals, layout and the facade. The existing edit test covers conflicting
  position writes and independent sides.
- [x] Probe conversion coherence. Preserve the explicit value parameter
  internally with a default so `Target<Id, Field>` remains ergonomic.
- [ ] **Next commit, tests only** (1–2 files, roughly 60–120 added lines).
  Extend [tests/extensions.rs](../tests/extensions.rs) using the current API.
  Pass a radius target directly into another circle's builder alongside a
  fixed input. Map it to a derived value, bind another field, index sampled
  results and seek end, start, midpoint, end. Test generic fill and stroke
  access. Reuse the existing whole-size versus axis test in
  `canvas_rectangle.rs` and the facade overlap and meter tests.
  No new public API in this commit.
- [ ] Add a second facade fixture for named series (1–2 files, about
  100–200 lines). Use the public `Step`, `CompileContext::cache` and
  `lower_prepared_change_with_return`. Verify repeated lookup, missing
  names with caller location and a distinct return path. Record which
  child-lowering operations still require private access. Add cloned
  transition assertions when the factory lands in phase 6.

Run these focused checks before and after each slice from the Scenery root.
Import only the scenery facade in downstream tests.

```sh
cargo test -p scenery --no-default-features --tests
cargo test -p scenery --no-default-features --features math --tests
cargo test -p scenery_motiongfx --features math,layout --tests
cargo clippy -p scenery -p scenery_motiongfx --all-targets --features math,layout -- -D warnings
cargo fmt -- --check
```

### 3. Migrate the handwritten field contract

- [ ] Use the meter's two numeric fields and circle radius to validate
  associated state, value and behaviour. Keep a custom interpolation case.
  Verify storage access, conversion inference and size before migration.
- [ ] Switch the field trait, target and existing marker generators together
  so every intermediate commit builds. Update `target.rs`, `input.rs`,
  `scene.rs` indexing, `animation.rs` property sources, canvas aliases,
  selection bounds, chart series forwarding and downstream tests. Leave
  dynamic `Property` and the MotionGfx evaluator intact. Update rustdoc and
  the extension guide in the same change. This is a public signature change.

### 4. Share deferred resolution

- [ ] Implement one deferred target against named series and text selection.
  Preserve unused-query cost, equivalent-range identity, source locations
  and signal sharing. Test missing targets and backward seeks.
- [ ] Test reactive preparation independently. Require cycle and overlap
  diagnostics before exposing deferred mapping or binding.

### 5. Replace object! with properties!

- [ ] Implement the [explicit declaration syntax](authoring-extensions.md#one-declaration-per-target)
  with a downstream meter, circle and rectangle. One invocation per target.
  Generate uniform getters and single-input node setters. Keep the
  handwritten meter as a comparison.
- [ ] Migrate stroke builders and callers together. Split colour and width,
  preserve defaults and chart validation, and leave rendering APIs alone.
  Move generic access onto receiver traits. Verify the [builder and binding
  rules](authoring-extensions.md#uniform-access-and-the-breaking-changes)
  before exposing rectangle and line axis setters.
  Prove the same generator handles renamed dependencies, local handles,
  nested paths and multiple declarations without private imports or collisions.
- [ ] Migrate the remaining batches in the design inventory. Fold selection
  declarations and edit fields into the same machinery. Delete `object!`,
  `selection_fields!` and dead helpers. Keep the declaration surface small.
- [ ] Compare expanded output, getter signatures and generic consumers.
  Preserve binding and animation overlap detection. `PropertyKey` compares
  subject, source type and path. Never add a second projection for the same
  storage under a different key.


### 6. Expose reusable animation construction

- [ ] Use a cloned downstream transition and equation edits to test a
  per-occurrence factory. Verify independent state, scoped timing, child
  duration, caller diagnostics and custom replacement presets.
- [ ] Validate prepared changes against chart follow, zoom and custom
  return paths. Keep specialised grid and layout steps where needed.
  Check headless frames and setup and sampling costs before broad adoption.

### 7. Enforce field behaviour throughout animation construction

- [ ] Carry a timing kind from field markers through targets and the
  [animation construction path](../crates/scenery_motiongfx/src/animate.rs).
  Start with today's explicit continuous and discrete choices. Check
  signals, selection properties, generic transform helpers and runtime
  properties against the behaviour chosen in phase 3.
- [ ] Test the continuous default, with an explicit
  override for a discrete numeric property and a custom interpolation.
  A type may have multiple interpolation implementations. A missing
  implementation should give a clear error. Never silently change behaviour
  because a dependency adds an interpolation impl.
- [ ] Keep runtime checks where a property is selected dynamically. Consider
  checked refinement for a known continuous property. Avoid requiring a
  downstream crate to implement a foreign trait for a foreign value type.
  Test a local field marker or newtype as the escape hatch.

### 8. Prototype typed builders and composition together

- [ ] Follow the [timing plan](animation-typestate.md). Pilot one continuous
  field, one discrete field, a selection, an equation edit and a group.
  Preserve separate forward and return timing. Use the existing runtime
  description after composition. No extra timeline or per-frame dispatch.
- [ ] Require a real generic consumer for each new public capability trait.
  Start with `Springable` for a modifier shared by multiple supported
  producers. Inherent methods are sufficient for a single builder family.
  Test whether users can name the result of a configurable preset without
  spelling out every marker. Check completion in macros and in ordinary Rust.
- [ ] Use standard conversions and small mixed-list macros alongside
  homogeneous arrays, iterators and plain vectors. Verify a heterogeneous
  loop, a conditional producing different stages, an empty list and nested
  groups. Keep tuple support and a bespoke collection out of the first pilot.
- [ ] Migrate the public producers and consumers in one coherent release
  after the pilot. Include charts, layout, audio, signals, selection handles,
  examples, tests and docs. Document which APIs still accept finished
  animations and which return configurable builders.

## Where a procedural macro might pay off

The strongest candidate is an optional derive on a **user-owned model
struct**. For example, a proposed `#[derive(Animatable)]` could generate
field markers and a local typed target facade for opted-in fields.
Allow field attributes for renamed accessors, skipped fields, discrete
overrides and custom interpolation. Keep world storage, identity, validation
and sampling hand-written. A derive cannot add inherent methods to
Scenery's foreign `Handle<T>` in another crate. Generate a local wrapper
or extension trait where necessary.

A second candidate is delegation from a composite component to its root
handle. Try a plain trait with one required root accessor first. A derive
is worthwhile only if several components repeat the same substantial
forwarding code. Defer extension-trait sugar, reflection, serialisation and
scripting metadata until there is a consumer. Avoid an animation DSL.

- [ ] Hand-write and test the expanded implementation in the external
  fixture first. Ensure the same functionality works without the macro.
- [ ] Compare two or more realistic models against a declarative macro.
  Count the new crate, generated public API and diagnostics in the cost.
- [ ] If justified, isolate the derive in an optional proc-macro crate and
  re-export it from the authoring layer. Test generics, where clauses,
  visibility, renamed dependencies, missing bounds, conflicting attributes,
  generated name collisions, rustdoc and editor navigation. Verify feature-off
  consumers avoid the new dependency. Keep generated paths public and stable.

Two Bevy patterns are useful here. [IntoScheduleConfigs](https://docs.rs/bevy/latest/bevy/ecs/schedule/trait.IntoScheduleConfigs.html)
provides conversion into a common representation with shared configuration
methods. [SystemParam](https://docs.rs/bevy/latest/bevy/ecs/system/trait.SystemParam.html#derive)
can derive a composite from fields that already support the underlying
contract. Borrow the separation between public contracts and optional
generation. Scenery can retain its existing world and MotionGfx scheduler.

## When to change scenery_2d

[Kind](../crates/scenery_2d/src/kinds/mod.rs) is sealed. Public
[Node2d](../crates/scenery_motiongfx/src/canvas/handle.rs) still requires
a stored kind, and some [object construction](../crates/scenery_motiongfx/src/canvas/object.rs)
helpers are crate-private. A component made of existing objects and a new
native drawable have different requirements.

First try the component and custom model APIs. Change the engine only for
a demonstrated storage or painting requirement shared by consumers.
A new drawable extension point needs its own design for typed IDs, storage,
hierarchy, bounds, dirty tracking, ordering and sink dispatch. Simply
unsealing a trait would leave those responsibilities unresolved.
Do not introduce a MotionGfx dependency into engine crates.

## Acceptance and measurement

For each phase compare the same downstream fixture before and after.
Record handwritten declarations per target, public generic bounds, explicit
conversions and expansion size. Compare clean and incremental builds,
editor completion, target sizes, allocations and release binary size.
Use the [callgrind harness](../scripts/callgrind/ab.sh) for setup and sampling
instruction counts. Run the [Scenery checks](../AGENTS.md) and preserve
headless frame equivalence for behaviour-preserving work.

Stop generalising if an adapter only renames existing code, makes common
helpers harder to write or requires a private path downstream. Keep the
smallest change that removes actual duplication. Estimate later phases
from the pilot diff. The timing plan's line budget covers timing alone.
