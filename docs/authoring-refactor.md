# Simpler property and animation authoring

**Proposal, 2026-12-17.** This roadmap implements the proposed
[public extension design](authoring-extensions.md). [Current architecture](authoring-architecture.md) documents the
shipped API. [Animation typestate](animation-typestate.md) covers the timing
rules, composition syntax and migration budget.

## What should get easier?

A contributor adding a transformable target should describe where its
transform and opacity live once. Adding a field should require one declaration
of its name, storage path, type and any exceptional behaviour. An external
author should be able to ship a component, a preset or an animatable property
without copying a Scenery macro or importing a private module.

Keep MotionGfx as the only timeline and evaluator. Keep animation, timing
markers and derived authoring metadata out of the engine. Preserve arbitrary
seeks, reactive reads, field identity, overlap diagnostics and existing
animation timing. Judge the refactor by the work needed to add the next
feature and by the resulting public signatures. Count generated code,
compile time and maintenance of new infrastructure in that assessment.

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

### 2. Test the public boundary across the library

- [x] Map direct, deferred, per-use and prepared changes across canvas,
  signals, chart views, grids and layout in the [design](authoring-extensions.md).
- [x] Check that simultaneous whole-position and axis writes on one edit
  part fail and opposite sides can move independently in the facade fixture.
- [ ] First commit (about 2–3 files, 100–200 lines). Add a named-series
  model to the facade tests. Exercise shared lookup, a prepared path with
  a distinct return and repeated backward samples. Document exactly where
  a downstream implementation needs private operations for nested animations.
  Keep the tests runnable with math disabled.
- [ ] Use the same fixture throughout. For each helper require a built-in
  consumer and a downstream example using only public imports.

### 3. Simplify the handwritten field contract

- [ ] Pilot associated state, value and behaviour on field markers and
  a two-parameter typed target. Start with the meter and a built-in field.
  Preserve runtime properties for dynamic fields and measure target sizes.
- [ ] Verify mapping, binding, indexing, arithmetic and diagnostics. Check
  generic models, shadows, background and chart properties before migrating
  signatures. Keep today's interpolation choices explicit.

### 4. Share deferred resolution

- [ ] Implement the resolver and deferred target against named series and
  text selections. Preserve unused-query cost, equivalent-range identity,
  source locations and signal sharing. Test missing targets and backward seeks.
- [ ] Check deferred binding preparation independently. Require cycle and
  overlap diagnostics before advertising reactive capabilities.

### 5. Reuse declarations across property families

- [ ] Pilot fill and stroke first, then transforms and independent opacity.
  Use the same field list mechanism for a third-party group. Test direct
  and nested paths, concrete getters, reactive setters and custom overrides.
  Keep behaviour in ordinary trait defaults. Introduce no group-specific
  implementation macros or mandatory public supertrait.
- [ ] Test renamed dependencies, macro hygiene, docs and duplicate methods.
  Compare expanded code and the work required to add a field. The public
  declaration syntax remains open until this pilot works.

[PropertyKey](../crates/scenery_motiongfx/src/bindings.rs) compares subject,
source type and field path. Preserve canonical paths. An additional projection
through Transform alongside Appearance can hide overlapping writes. Keep
selection resolution deferred and edit sides independent.

| Existing machinery | First action |
| --- | --- |
| [object!, markers!, getter!, setter!](../crates/scenery_motiongfx/src/canvas/fields.rs) | Keep mechanical generation of named items. Allow a missing path to mean the field name. Preserve docs and binding setters. |
| shared!, transformable!, selection_fields! | Remove repeated field lists using shared relative paths. Keep storage-specific resolution local. |
| Math controls! | Keep the small forwarding macro unless a third-party preset actually needs a trait across edit kinds. |
| Mixed animation lists | Use macro_rules! for expression conversion. Test hygiene, single evaluation, left-to-right order and source locations. |
| [Engine kind tables](../crates/scenery_2d/src/kinds/mod.rs) | Keep the single storage registry and exhaustive dispatch while the set of built-in kinds is closed. |

Use ordinary functions for calculations and shared lowering. Use trait
defaults for behaviour built from a small set of required operations.
Generate identifiers and repeated declarations only where Rust would
otherwise require spelling them out.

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
  properties before changing declaration syntax.
- [ ] Then test conventional defaults for common values, with an explicit
  override for a discrete numeric property and a custom interpolation.
  A type may have multiple interpolation implementations. A missing
  implementation should give a clear error. Never silently change behaviour
  because a dependency adds an interpolation impl.
- [ ] Keep runtime checks where a property is selected dynamically. Consider
  checked refinement for a known continuous property. Avoid requiring a
  downstream crate to implement a foreign trait for a foreign value type.
  Test a local field marker or newtype as the escape hatch.

A default-value trait is optional. Explicit field kinds are enough to start
typestate. If inference costs more than it saves, retain the annotations.
Treat adding a required associated type to an existing public trait as a
breaking change. Prototype a companion trait or an adapter first.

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
