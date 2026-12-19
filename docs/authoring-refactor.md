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

## What to do next

Updated 2026-12-19. This order takes priority over the phase numbers below.

1. **Decide how far to check animation timing at compile time** (phases 6
   and 7). This is the largest open choice in the authoring API. Rewrite
   one equation, one layout and one loop-built scene on paper for each
   option in the [timing plan](animation-typestate.md) and compare them
   with today's code. Full typestate stops mixed arrays from working as
   they are, so keeping today's single type is a valid outcome. Agree on
   one before prototyping.
2. **Put `.map()` in one place** (5B.5). It is small and independent, and
   lets generic code call it on anything readable. Leave the renames out.

Start these only when something needs them.

- Text performance, once a real scene shows selections are slow.
- The [inherited fill fix](#inherited-fill-through-a-resolved-id), once an
  extension wraps a selection.
- The capability audit and the deferred proposals in 5B.4b.
- The other 5B.5 cleanup, the separate extension work and the derive.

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

Keep `stroke(color, width)` as shorthand for two independent inputs.
A later object typestate experiment could mark both fields assigned. Leave
style overrides available during the animation timing pilot.

## Implementation order

Keep `scenery_2d` storage and MotionGfx evaluation unchanged. The immediate
goal is a consistent property contract for typed animation callers. Shared
stroke storage, property groups, new chart models and object typestate are
outside this migration.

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
- [x] Extend [the facade tests](../tests/extensions.rs) with a signal-driven
  radius passed directly and through a map to another circle. Check fixed
  inputs, a downstream position binding and indexing across repeated seeks.
  A generic helper binds a rectangle's stroke colour and width to a circle's
  fill and scale. Reuse the whole-size versus axis test in
  `canvas_rectangle.rs` and the facade overlap and meter tests.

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

- [x] Start with the [interpolation contract](authoring-extensions.md#interpolation-selection).
  Couple field paths to `Continuous<I>` or `Discrete` and reuse MotionGfx
  `Interpolation<I>`. Exercise ordinary, custom and discrete `f64` fields
  in the handwritten facade meter. Check target size, conversions, marker
  visibility and ambiguity when a downstream strategy exists.
- [x] Use `DefaultInterpolation` for generated fields and explicit
  `Continuous<I>` for custom strategies. Retain runtime properties and
  the existing prepared-change functions.
- [x] Switch the field trait, target and existing marker generators together
  so every intermediate commit builds. Update `target.rs`, `input.rs`,
  `scene.rs` indexing, `animation.rs` property sources, canvas aliases,
  selection bounds, chart series forwarding and downstream tests. Leave
  dynamic `Property` and the MotionGfx evaluator intact. Update rustdoc and
  the extension guide in the same change. This is a public signature change.

### 4. Share deferred resolution

- [x] Extract the common resolve-and-lower operation from text selections.
  Preserve field behaviour before the target ID is known. Test cache identity,
  unused queries, caller errors and a minimal downstream lookup. Verify
  reactive preparation separately. Leave equation presentation slots alone.
  Text selections use `DeferredTarget`. Signals share the same property step
  and retain their registry. A deferred animation can drive an existing
  binding. Direct deferred sources and destinations remain unsupported.

### 4B. Retire the separate deferred binding prototype

- [x] Investigate [deferred bindings](authoring-extensions.md#deferred-bindings).
  The separate callback API was removed. Only revisit this when deferred
  fields can use ordinary `.map()` and `scene.bind(...)` without introducing
  extra work for direct targets. See the follow-up in 5B.3a.

### 4C. Split fixed text during insertion

- [x] Implement [scene-free text parts](authoring-extensions.md#scene-free-text-parts)
  with the existing field accessors. Verify single and combined requests,
  Unicode ranges, duplicate words, lazy registration and backward seeks.
- [x] Migrate examples and callers. Check allocation counts and handle sizes
  on long text. Carry the resulting accessors into 5B.

### 5A. Align stroke names

- [x] Rename the seven engine kinds' colour field and the handle getter to
  `stroke_color`. Migrate path references, painting, tests and callers in
  one commit. Preserve storage layout, defaults and `stroke(color, width)`.

### 5B. Replace object! and selection_fields! with properties!

- [x] 5B.1. Implement `properties!(Handle => State { ... })` for local
  handles. Test ordinary, `#[discrete]` and `#[interpolate(I)]` markers,
  nested paths, renamed imports and two handles in one module. Compare
  bindings, overlap identity and seeks against the handwritten meter.
- [x] 5B.2. Implement the [canvas declaration](authoring-extensions.md#one-declaration-per-target)
  with leading `impl Capability;` entries for Circle and Rectangle. Generate
  getters and single-input node setters. Preserve the whole `radii` path and
  all four corner paths. All nine canvas declarations now use the adapter.
- [x] 5B.3. Implement [capability expansion](authoring-extensions.md#capability-expansion-and-storage)
  in the canvas adapter. Compile-fail test unknown names, duplicate opt-ins
  and missing supertraits. Check cap removal on rectangles and triangles.
  Compiler probes rejected all four invalid cases. `Fillable<M>` replaces
  both the marker trait and `Filled<M>`. Move generic access to receiver traits and verify [binding rules](authoring-extensions.md#uniform-access-and-the-breaking-changes).
- [x] Check [component placement](authoring-extensions.md#declaration-generation-and-component-placement)
  against direct object setters in `canvas_components.rs`. Keep `map_root`
  and the four forwarding defaults. Only the root owns the bindings.
- [x] 5B.3a. [Probe deferred property registration](authoring-extensions.md#deferred-bindings)
  and audit animation and source implementations. Reading a selection can
  affect paint in the naive implementation.
- [x] 5B.3b. [Selection fill inheritance](authoring-extensions.md#selection-inheritance-and-performance-checks).
  Text and math share optional fill overrides. Sample the inherited colour
  when a fill sequence starts and restore inheritance on backward seeks.
  Keep selection lookup lazy and preserve explicit selection precedence.
- [x] 5B.3c. Resolve selection readers and writers through ordinary inputs,
  computed sources and `scene.bind`. Preserve diagnostics and canonical IDs.
  Compare direct and deferred costs against the baseline.
- [x] 5B.3d. `Fillable<M>::Fill` guarantees animation and reactive reads.
  Facade tests cover a shared preset and computed colour mask on components,
  shapes and selections across seeks. The bound adds no runtime machinery.
- [x] 5B.4. Share descriptor expansion with marker-only callers, selections
  and edit fields. Removed `markers!` and `selection_fields!`. Edit parts
  use private `properties!` getters through the public `PropertyHandle` API.
- [x] Compare expanded output, getter signatures and generic consumers.
  Preserve binding and animation overlap detection. `PropertyKey` compares
  subject, source type and path. Never add a second projection for the same
  storage under a different key.

### 5B.4b. Simplify property declarations

- [ ] Audit capability ownership after the Group pilot. Compare node-level
  opt-ins for gradients and shadows with receiver-level `Fillable` for
  components and selections. Try sharing fill and stroke implementations
  using typed projections into existing inline fields. Count the per-kind
  mapping code and preserve canonical paths, binding identity and builders.
  Keep the existing declaration if the trait adds more plumbing. Evaluate
  [physical storage separately](timeline-improvements.md#fill-and-stroke-storage).
See the [implementation handoff](authoring-handoff.md) for the Group
pilot, constraints and verification commands.

- [x] [Probe trait-driven getters and caller-owned marker modules](authoring-extensions.md#handle-and-marker-design-for-5b4b)
  through the facade. Record coherence, visibility and inference limits.
- [x] Follow the [getter audit](authoring-extensions.md#when-property-implementations-should-differ)
  for Group. Its eleven getters come from the field lists through
  `descriptors!([Handle<Group> as NodeId] { Clip { ... } Mask { ... } })`. See the
  [direct getter form](authoring-extensions.md#direct-getters).
- [x] Reuse the form for Shadow's five and Layout's nine subfields and
  seven shared node getters. `gradient()` stays handwritten with its
  capability bound, as do `shadow(index)`, the whole-layout target and
  `set_active`.
- [x] Take the insertion key and initial write of Group's clip builders from
  the field's own path. `gradient()` and `shadow(..)` keep their own
  insertion, which stores differently.

**Deferred (2026-12-19).** Three proposals wait until something needs them.

- The generic associated target on `PropertyHandle`. Only text and math
  selections resolve their ID late. The change would complicate the trait
  for every handle with a plain ID, save about eight lines of private macro
  and lose the grouped field syntax on selections. Its best use so far is
  the [shared transform](#shared-transform-for-words-and-equation-parts).
- Explicit marker modules in place of the public macro's `mod` override.
  It breaks marker paths, so it belongs with a `PropertyHandle` change.
- Renaming `descriptors!`, the private `properties!` or `Object`. The names
  are internal or already documented.

#### Shared transform for words and equation parts

**Tested, deferred (2026-12-19).** Objects, text selections and equation
parts all store a `Transform` and an `f64` opacity. They differ only in how
those are found. Objects share one `Transformable` impl. The other two each
repeat the transform fields and forward six methods.

A temporary probe shared one implementation between all three.

- `PropertyHandle` gets `type Target<F: Field>` and `fn target<F>()`, so a
  handle chooses `Target` or `DeferredTarget`.
- `WorldObject<SelectionId, M>` and `WorldObject<EditPart, M>` for
  `Transform` and `f64` reach the stored values, so every type uses the node
  field markers.
- An opt-in trait without a model parameter, called `HasTransform` in the
  probe, provides `position()` and the other fields as concrete targets
  that can be read. `Transformable<M>` requires it, with the `Animate`
  bounds as associated type bounds on the supertrait, and has one blanket
  impl.

The probe moved and faded a circle, a word and a wrapped word with one
generic helper, forwards and backwards. Reactive reads and `.map()`, overlap
errors, an equation preset and a downstream type on its own model worked.
The wrapper also kept inherited fill, unlike one that implements only
`ResolveTarget::resolve`. Speed was not measured.

It is deferred because animation authors would see no difference, the
amount of code stays about the same, and it needs a second public trait for
one idea and a breaking change. Fill would not follow the same pattern,
since each shape stores its own. Pick it up when a fourth type needs a
transform, or an extension wraps a selection or animates its own.

### 5B.5. Consolidate reactive operations

- [ ] Keep registration fallible and preserve a single error boundary at
  `try_compile`. Share first-error handling between source and destination
  registration. Moving the error into the plan is worthwhile only if it
  removes plumbing and preserves failure order.
- [ ] Measure direct bindings, selection opacity and inherited fill separately
  for registration, graph preparation and sampling. Check allocations and
  key sizes as well as instruction counts.
- [ ] Rename the readable capability `Source` to `Reactive` and the
  registered reader `BindingSource` to `PreparedSource`. Keep `Animate`
  independent. A computed value can be read without being writable.
- [ ] Put `.map()` on `Reactive` as a default method, following `Iterator`.
  Preserve inference on concrete calls and verify a generic colour helper
  and a downstream implementation. Check tuple sources and model inference
  before deleting the old methods. Keep direct registration and sampling
  costs under test.

#### Inherited fill through a resolved ID

**Known bug, fix deferred (2026-12-19).** A selection without its own fill
inherits the title's. Readers of `word.fill()` follow the title, and a fill
animation starts from the title's colour at that moment. Neither happens
for `Target::new(id)` with an ID from `ResolveTarget::resolve`. With the
title animated from black to white, the reader stayed black and the
animation started from black. No error is reported.

`resolve_read` and `resolve_animation` on `TextSelectionHandle` turn
inheritance on, so a route that skips them loses it. A third-party wrapper
that implements only `resolve` should fail the same way, which is untested.
Scenery and scenery_animation always use the working route.

The proposed fix turns inheritance on where `Spawn` inserts canvas objects,
since every selection starts from a handle made there. `resolve_read` then
no longer needs its `plan` argument. Add failing tests for a reader, an
animation and a wrapper first, then compare compilation counts for scenes
without text. The amount of inheritance code stays about the same.

This replaces the plan to record only the affected reads. That aimed to
avoid work for opacity readers, but the hook costs them one type check per
dependency during compilation and nothing while sampling. It would also
have kept the bug.

#### Separate text performance follow-up

The disjoint prefix skips duplicate and parent scans for nonempty ranges
registered in source order. Reverse and shuffled registration can lose this
benefit even without overlap. Keep this work in text registration and layout.

- [ ] Skip parent searches for zero or one distinct registered range. A
  single selection still inherits the title fill and needs glyph coverage.
- [ ] Preserve the disjointness guarantee for distinct ranges from one
  generated letter or word split of the same source, including `.rev()`,
  shuffled and sparse use. Count only registered ranges. Requesting both
  splits alone should not disable the fast path. Keep duplicate lookup
  separate so repeated and equivalent literal queries reuse the same ID.
- [ ] Fall back to general coverage for mixed and arbitrary ranges. During
  layout preparation, test whether sorting an index by source offset and
  checking adjacent ranges recovers disjoint cases cheaply. Keep stable IDs
  and writer precedence independent of this ordering.
- [ ] Compare ordered, reversed, shuffled, repeated and nested ranges.
  Check handle size, allocations and registration cost before retaining
  extra origin metadata. Verify identical paint and inherited reads.

Measure first layout and remapping separately from
cached paint. Glyph coverage currently tests every selection on a cache
miss. For ordered disjoint ranges, try binary search by byte offset and
visit all intersecting ranges. Preserve multi-range clusters, bidirectional
glyph order, source matching and paint precedence. Check selection bounds
cost separately. Keep this work out of the generic binding graph.

### 6. Enforce field behaviour throughout animation construction

During the timing pilot, audit repeated lowering in `animation.rs`. Keep
the [timeline performance investigations](timeline-improvements.md)
separate from the property migration and typestate work.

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

### 7. Prototype typed builders and composition together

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

- [ ] During the pilot evaluate a per-animation `.interpolate::<I>()`
  override on a continuous change before type erasure. Check custom
  strategies, return timing and extrapolation. Treat `.interpolate_with`
  for non-capturing functions as optional. Neither blocks timing checks.

## Separate extension work after the timing pilot

- [ ] Consider an ergonomic prepared-path constructor only where chart or
  downstream code repeats setup. Prepare once during baking and reuse the
  existing MotionGfx sampler. Keep fitting and following data in charts.
- [ ] Test a per-use factory against cloned equation edits and a small
  external preset. Share child lowering, timing scope and error reporting.
  Verify independent presentation state and keep matching and reflow in math.
- [ ] Use existing chart follow and zoom tests for prepared changes and
  return paths. Keep specialised grid and layout steps where needed.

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
