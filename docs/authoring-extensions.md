# Public property and animation extension design

**Proposed design, 2026-12-17.** Follow the [implementation roadmap](authoring-refactor.md)
for sequencing. The [extension guide](extensions.md) covers the API available today.

Treat the canvas as a first-party consumer of the public authoring library.
An extension author should be able to implement the animation logic behind a
selection, a chart zoom or a replacement preset using only the scenery facade.
The model still owns storage, rendering and domain rules. MotionGfx owns the
timeline, baking and sampling, including backward seeks.

## One contract for a field

Keep `WorldObject` responsible for looking up state by ID. Give each `Field`
marker one associated state, value and behaviour. A `Target<Id, Field>`
stores the ID and a zero-sized marker. Resolve it to the existing
`Property<Id, State, Value>` when the binding or animation machinery needs it.
Keep runtime properties for dynamically chosen fields. Test the associated
types on generic models before changing all signatures.

### Interpolation selection

A handwritten field supplies a canonical path and an associated behaviour.
Centralise construction from that path. A field must not be able to claim
continuous timing and independently return a discrete property.

| Field behaviour | Construction | Use |
| --- | --- | --- |
| `Continuous<()>` (abbreviated `Continuous`) | `Property::new::<()>` | Ordinary numbers |
| `Continuous<I>` | `Property::new::<I>` where the value implements MotionGfx `Interpolation<I>` | Peniko colours, shadows, a local strategy on a foreign value |
| `Discrete` | `Property::discrete` | Switches including numeric modes |

`I` selects the existing MotionGfx implementation. Keep the interpolation
math there and use the current runtime property representation. A field
author should only need to implement the interpolation function once.
For example, a downstream meter can use the same `f64` for all three cases.

```rust,ignore
properties!(MeterHandle => Meter {
    level: f64,
    #[interpolate(Logarithmic)]
    frequency: f64,
    #[discrete]
    mode: f64,
});
```

Test a positive geometric interpolation from 1 to 100 at linear halfway
(10 versus 50.5 for the ordinary field). Repeat after a backward seek.
An unqualified `Property::new` can become ambiguous when a second marker
exists. Pin known defaults in generated code. Phase 3 uses `DefaultInterpolation` to pin
the generated marker for each supported value. Numbers used by built-in
fields use `()`, geometry and colour use `Peniko`, and canvas-specific
implementations share the public `CanvasInterp` marker. Handwritten fields
can use an explicit local marker without implementing the default trait.
Phase 5B.1 implements these attributes for independent handles.

Field behaviour chooses the path. Easing and springs supply progress.
Decide how an interpolator handles progress outside [0, 1] before promising
spring support. Keep runtime function-based properties and prepared chart
paths available. They need not acquire a static marker.

| Operation | Where to implement it once |
| --- | --- |
| Read, map and track dependencies | `Source` and `BindingSource` implementations for each target representation |
| Write a binding | Existing destination conversion and binding plan, with canonical overlap checks |
| Set, tween, offset and multiply | Shared `Animate` construction with the required value operations |
| Select interpolation | Field behaviour for static fields, checked runtime configuration for dynamic properties |
| Prepare a specialised path | Public prepared-change helper built over the current lowering functions |

A readable source, a binding destination and an animation target have different
requirements. Preserve concrete getter results. Returning only `impl Animate`
from an inherent getter hides capabilities callers use. Keep sealed internals
behind public constructors so downstream authors can use the same operations.

## One declaration per target

**Decision.** `properties!` replaces `object!` and `selection_fields!`.
List built-in canvas capabilities as `impl` entries before object-specific
fields. Each entry requests a trait implementation. Order has no effect.
The independent handle form is available through `scenery::properties`.

The private canvas adapter uses this form for Rectangle.

```rust,ignore
impl Node2d for Rectangle {
    type Kind = RectangleKind;
}

properties!(Rectangle {
    impl Fillable;
    impl GradientFillable;
    impl Strokable;
    impl LineJoins;
    impl Shadowable;

    size: Size,
    width: f64 => size.width,
    height: f64 => size.height,
    anchor: Vec2,
    radius: RoundedRectRadii => radii,
    top_left_radius: f64 => radii.top_left,
    top_right_radius: f64 => radii.top_right,
    bottom_right_radius: f64 => radii.bottom_right,
    bottom_left_radius: f64 => radii.bottom_left,
});
```

#### Capability expansion and storage

Keep storage decisions in the private canvas adapter. The outer macro
creates one `fields` module per node. Inside that module invoke one private
expansion rule per requested capability, alongside the local field list.
Rust permits trait and inherent implementations inside that module.
This avoids reopening the module or running separate capability passes.

| Capability | Storage and expansion |
| --- | --- |
| `Fillable` | Inline on the kind. Emit `fill: Color` and its trait association. |
| `Strokable` | Inline. Emit `stroke_color`, `stroke_width`, their associations and the combined builder. |
| `LineCaps`, `LineJoins` | Inline. Each emits its own discrete field and requires `Strokable`. |
| `GradientFillable` | Shared node storage keyed by node ID. Emit an empty opt-in requiring `Fillable`. |
| `Shadowable` | Shared node storage with indexed shadows. Emit an empty opt-in. |

Inline rules invoke the same field generator as local declarations. Shared
storage rules reuse generic methods and existing descriptors. No inference
from field names, storage flags or public capability registry. Use explicit
rules with crate-qualified paths and a diagnostic for an unknown name.
Use Rust supertraits for prerequisites and coherence for duplicates.
Keep dash pattern and offset local to Line while it is the sole consumer.
Keep joins on rectangles and triangles. Drop unused caps on these closed
outlines after checking painting and callers. Preserve caps and joins for
lines, paths and chevrons, including line tips.

The header names the authoring type. For a node, obtain storage from
`Node2d::Kind` via a local alias. Use `properties!(HandleName => Storage { ... });`
when the authoring and storage names differ and there is no node mapping.
The mapping is explicit because a macro cannot inspect trait implementations.
Resolve the node shorthand in the canvas adapter. Downstream code must be
able to use the explicit form on a local handle without depending on canvas.

- An omitted path means the field's name. `=>` gives the full relative path.
  Use the same tokens for the MotionGfx path and any builder write.
- Unannotated fields use the continuous constructor. `#[discrete]` selects
  a switch even on a number. Require explicit custom interpolation when
  needed. A missing interpolator should fail compilation. No type guessing.
- Generate a concrete getter for every declared field. On canvas builders
  generate a single-input setter per field, including nested fields. Preserve
  docs and caller locations. A target without a builder needs only getters.
- Keep the handwritten field contract usable independently. Generate markers
  and concrete accessors using the target's existing ID or resolver. Canvas
  additionally generates setters on `Object<T, M>`. A local handle needs
  neither a canvas builder nor a stored engine kind. The facade fixture
  verifies `PropertyHandle` and separate marker namespaces in one module.

### Declaration generation and component placement

The nine canvas declarations use the private `properties!` adapter.
The internal `descriptors!` parser feeds the public `properties!` marker
and field expansion. Node fields add a handle getter and builder. Shared
storage such as layout and shadow needs only markers. Deferred selections
add getters that retain the query. All three use relative field paths,
with `=> self` for a subject that stores the whole value, such as opacity
or a selection's fill. Keep the existing marker modules and overlap keys.

`EditPart` uses the same `PropertyHandle` and `properties!` API as downstream
handles. Its ID includes the edit and side. Private getters project into
`Appearance` and forward through `Transformable`. The public animation
interface keeps the presentation state scoped to the edit.

[Component](../crates/scenery_motiongfx/src/canvas/component.rs) owns no
second set of placement fields. Its four default methods call `map_root`
and forward to [Object](../crates/scenery_motiongfx/src/canvas/object.rs).
Only the object setter selects a `Spawn` path and registers the input.
Keep this boundary for `ComponentDefinition`, `Legend` and `LineChart`.
The wrapper supplies one ownership-preserving `map_root` implementation.
Keep the four short defaults explicit unless another wrapper repeats them.
Do not generate targets for the component or require a new placement trait.

Test direct and component placement with fixed and reactive inputs, a later
override and backward samples. Check that children retain their own local
transforms. Placement before insertion is distinct from animation through
the returned root handle after insertion.

### When property implementations should differ

Ask whether the caller can already construct the canonical ID without
accessing the model. An ID may identify optional storage. Its existence
can still need validation. `Target<I, F>` stores that ID. A
`DeferredTarget<R, F>` stores a query until registration or lowering can
find or create the ID. Both then use the same concrete property path.
Only a known ID supports direct conversion to a property and indexing
a compiled scene without another lookup.

| Caller | Identity and genuinely specialised work | Repeated work to share |
| --- | --- | --- |
| Circle and rectangle | The typed kind ID addresses inline fields. Builders write initial values or register inputs. | Keep existing node declarations. |
| Shared node properties | Convert the typed ID to `NodeId`. Keep `gradient()` handwritten with its capability bound. | Seven getters generated from the field lists. |
| Group | The same `NodeId` addresses clip, mask and clip path. Builders install optional storage and accept compound inputs. | Eleven getters generated from the field lists. |
| Shadow | `shadow(index)` constructs a node and index pair. | Five subfield getters generated, reusing that ID. |
| Layout | Whole-layout changes coordinate FLIP. | Nine individual getters generated, reusing the node ID. |
| Equation edit | The preset receives an edit ID and side. The presentation adapter locates that side. | Keep direct field getters on the part. |
| Text and math selections | Literal and split queries can name the same range. Reserve a slot on first read and activate on first write. Only fill has inherited colour semantics. | Resolve identity once per prepared use. Keep field paths and ordinary animation and binding machinery shared. |

Declare each trivial getter with its field. Group direct getters by receiver
and identity conversion. Preserve by-value receivers where builders pass
getters as function pointers. A handle can expose both typed kind and node
IDs, so avoid one blanket identity choice for all fields on `Handle<T>`.
Keep whole-object operations and optional storage creation explicit.
Mark a field whose method is handwritten with `#[custom_method]`.

Keep the distinction between ID and query local to target construction
and resolution. Inherited colour dependencies and baking concern fill
specifically. A query for opacity should not enable that work. The GAT
probe below addresses custom getter construction only. Evaluate it against
the existing ID-only trait before changing the public extension contract.

#### Direct getters

`[Receiver as Id]` in front of a field list adds a by-value getter beside
each marker. The fields are grouped by the type that stores them, which is
the root of their paths and the `State` of their markers.

```rust,ignore
descriptors!([Handle<Group> as NodeId] {
    Clip {
        /// The clip rectangle, in the group's own space.
        clip: Rect => rect,
    }
    Mask {
        mask_rect: Rect => rect,
    }
});

// The getter it generates, next to `clip::Marker` and its `Field`:
impl Handle<Group> {
    /// The clip rectangle, in the group's own space.
    pub fn clip(self) -> Target<NodeId, clip::Marker> {
        Target::new(self.id().into())
    }
}
```

`#[custom_method]` keeps a field's description and leaves out its method.
Three fields use it. `shadow` takes an index, `layout` returns a target that
moves boxes, and `gradient` is limited to `GradientFillable` objects. The
comment above the macro in `canvas/fields.rs` explains the whole syntax.

A generic receiver adds its bound, as the node fields do:
`[Handle<T> as NodeId where T: Node2d]`. Shadow uses
`[ShadowTarget as ShadowId]` and Layout `[LayoutTarget as NodeId]`.

Every direct receiver already has an `id()` that converts to the subject
with `Into`, so the form needs no trait or conversion expression. The ID
is named because a handle addresses both its typed kind and its `NodeId`.
`PropertyHandle` is unsuitable here. It fixes one ID per handle and its
getters borrow, while builders pass `Handle::clip` as a by-value function
pointer. The declarations' doc comments become the getters' docs, resolved
from the marker module, so link other items with a path such as
`super::Object::clip`.

### Handle and marker design for 5B.4b

Proposed after 5B.4 and [deferred](authoring-refactor.md#later-only-if-needed).
The shipped code still uses `descriptors!`,
`PropertyHandle::Id` and the optional `mod` override.

Use two declaration forms for handles and one internal form for storage.
Keep the existing canvas `properties!(Circle { ... })` adapter. It knows
the node kind and builds setters as well as getters. For other handles
use `properties!(HandleType => State { ... })`. Use private
`fields!(State { ... })` when only markers are needed. Keep the syntax
for paths, interpolation and capabilities. A whole-value path uses
`=> self`. Handwrite construction-only and runtime-only operations.

Let the handle choose how a typed field becomes a target. This replaces
the current ID-only contract for custom handles.

```rust,ignore
pub trait PropertyHandle: Sized {
    type Target<F: Field>;
    fn target<F: Field>(&self) -> Self::Target<F>;
}

impl PropertyHandle for EditPart {
    type Target<F: Field> = Target<Self, F>;
    fn target<F: Field>(&self) -> Self::Target<F> {
        Target::new(*self)
    }
}

impl PropertyHandle for TextSelectionHandle {
    type Target<F: Field> = DeferredTarget<Self, F>;
    fn target<F: Field>(&self) -> Self::Target<F> {
        DeferredTarget::new(self.clone())
    }
}
```

A generated getter calls the trait through a fully qualified path. The
field fixes the storage and the handle fixes the target. Keep generic
animation and reactive helpers on capabilities such as `Fillable`. An
unconstrained target family alone guarantees neither operation. Do not
add bounds to every handle to supply operations only some fields support.

Generate field modules in the caller's namespace. A normal Rust module
can group several declarations and preserve the public marker paths.

```rust,ignore
pub mod selection_fields {
    use super::{Color, TextSelection, TextSelectionHandle};
    use crate::properties;

    properties!(pub TextSelectionHandle => TextSelection {
        opacity: f64,
        position_x: f64 => transform.position.x,
    });
    properties!(pub TextSelectionHandle => Color {
        fill: Color => self,
    });
}
```

The second projection reads inherited colour and materialises an override
on write. Both projections use the same selection ID. Keep `Option<Color>`
on the selection. Repeating a field name in one module is an ordinary
Rust name collision. Put independent declarations with matching names in
separate modules. Keep private edit getters and their forwarding impl in
the same module. Check marker visibility for both private and exported
handles. Removing the implicit `fields` module changes downstream paths.

Share the field grammar and marker expansion. A temporary parser emitted
marker-only declarations or forwarded the field names to one getter
expansion. Keep node-specific builder paths and capability opt-ins in
canvas. Check whether sharing that parser with builders reduces code once
docs, visibility and builder paths are included. Avoid adding exported
callback macros just to unify parsing.

#### Compiler checks

Temporary facade integration tests used the real Scenery field expansion,
targets, binding graph and timeline. Five passed with default features and
with math, layout and time. Clippy passed with warnings denied. Direct
and deferred getters inferred their concrete targets. Tests covered mapped
bindings, backwards seeks, a wrapper around a real selection reading both
states, a whole-value marker and two public getters named `level` in
separate modules. The two meter targets matched their ID and query sizes
on this build. These probes did not measure build or playback time.

Two blanket implementations selecting access based on `PropertyHandle`
versus `ResolveTarget<M>` overlapped (E0119). Repeating `level` in one
module failed (E0428). A private marker prevented the parent from using
a public getter. An unconstrained generic target did not support `.map()`.
Retain the positive cases as permanent tests when migrating the actual
public macro and check a renamed facade import, custom interpolation,
private model types, field paths and edit presets.

### What moves out of object!

[fields.rs](../crates/scenery_motiongfx/src/canvas/fields.rs) currently mixes
marker generation, getters, setters and opt-in node behaviour. Keep small
private expansion helpers where necessary. Generate each method once.

| Existing responsibility | Destination and invariant |
| --- | --- |
| `markers!`, `getter!`, `setter!` | Shared field expansion. Preserve concrete marker paths and the distinction between a fixed builder write and registering a reactive input. |
| Generic fill and stroke access | Remove the overlapping generic inherent getters on `Handle<T>`. Express generic access through traits on handles, forwarding to the generated concrete getters. |
| Stroke builder | Keep `stroke(color, width)` as a helper composing `stroke_color(color).stroke_width(width)`. Both inputs remain independently reactive on nodes. Keep cap and join discrete. |
| Gradient, shadow | Keep separate node storage and opt-in implementations. Test gradient clearing and indexed shadows. Neither is an ordinary field of the shape. |
| `Transformable`, `Fillable` | Keep public behaviour and defaults. Forward through the declared accessors without new supertraits. Retain node opacity outside `Transform`. |
| `selection_fields!`, edit accessors | Reuse descriptor generation. Query registration and per-edit side lookup stay in their adapters. Keep the paths rooted in `TextSelection` and `Appearance` respectively. |
| `controls!`, engine kind tables | Retain specialised equation controls and engine dispatch. Neither declares ordinary properties. |

### Uniform access and the breaking changes

The macro owns the inherent getter. Implement shared operations on the
receiver that exposes the property. One `Fillable<M>` replaces the old marker trait and
`Filled<M>`. Handles, text selections and downstream components can all
provide an animatable, readable fill. Generic bindings still require a
writable destination. See `tests/extensions.rs` for
both cases. Stroke follows the same receiver convention. Forward explicitly with `Handle::<Circle>::fill(*self)`
to avoid recursion. Avoid a second trait exposing the same method to the
same receiver. Test direct access without importing a trait and generic
access through the facade. A downstream field named `fill` gets no special
behaviour from its spelling.

Phase 5A renamed the seven engine colour fields and the handle getter to
`stroke_color`. `Strokable<M>` exposes both stroke targets. Node builders
compose the two setters in `stroke(color, width)`. Grid and line series
retain their combined builders. A circle starts with a
transparent stroke of width zero, a line with white of width one. Colour
alone must never silently modify width.

Enable `width` and `height` on rectangle builders and `start_x`, `start_y`,
`end_x` and `end_y` on lines. Test these rules before exposing the setters.

- Fixed writes apply in order. A later exact-path input replaces its
  predecessor, including a fixed value replacing a binding.
- Distinct axes can bind independently. A fixed initial state can seed
  later reactive writes. Simultaneous parent and child bindings must
  produce the existing overlap diagnostic.
- [ObjectDefinition](../crates/scenery_motiongfx/src/object.rs) replaces
  registrations by exact field. A fixed child write after a whole-field
  binding changes initial state only. The binding still drives the whole
  value at sample time. Document and test this in both directions. Never
  silently discard a binding for the other axis.

### Migration inventory

All nine canvas declarations have migrated. The old `object!` macro is gone.

| Batch | Cases to protect |
| --- | --- |
| Circle and rectangle | Direct fields, nested size axes, whole/axis conflicts, custom anchor docs, generic colour and stroke getters, gradient and shadow opt-ins |
| Line, chevron, triangle and path | Endpoint axes, dash arrays, trim and geometry switches, stroke options and builder chaining |
| Text and math | Different authoring types sharing `TextKind`, layout paths, discrete text attributes, selection diagnostics and equation presets |
| Camera | Empty declaration. Remove it only after checking public field module re-exports. |

Audit the remaining manual markers in node, shadow, group, layout and FLIP
code separately. Keep whole-state, dynamic and coordinated changes on their
appropriate existing paths. Chart series forwarding should reuse the root
handle. No new marker is needed for the same underlying write.

### Rust conversion constraint

[Input](../crates/scenery_motiongfx/src/input.rs) accepts both fixed values
through `From<T> for Input<M, T>` and typed targets. A standalone Rust 2024
probe rejected the naive `From<Target<I, F>> for Input<M, F::Value>` shape
with E0119. An equality constraint on `F::Value` alone also failed.
The implementation keeps a defaulted value parameter constrained to
`F: Field<Value = T>`. The `Input` conversion names that parameter explicitly
so coherence checking can distinguish the two conversions. Callers write
`Target<I, F>`. The facade fixture checks ID-sized targets, indexing, direct
builder inputs, mapping, binding and three behaviours on the same value type.


## Resolve identity separately from animation state

| Lifetime | Existing examples | Reusable mechanism |
| --- | --- | --- |
| Known ID | Shape, shadow, background, clip, chart domain | Direct target or runtime property |
| Shared identity resolved on demand | Text query, signal registration | Deferred target returning a concrete ID, with model-specific registration |
| Fresh for each occurrence | Equation presentation, a downstream transition | Factory invoked once per use during lowering |
| Temporary for one compilation | Selection lookup, layout planning | Existing typed `CompileContext::cache` |
| Depends on the baked starting value | Chart follow, smooth zoom, custom path | Prepared change with explicit return handling |

**Deferred targets.** Phase 4 introduced `ResolveTarget<M>` with associated ID and error
types. Use `resolve(&self, &mut M)` for lookup and override
`resolve_animation` for access to `CompileContext` during lowering.
`DeferredTarget<Resolver, Field>` uses the same internal `PropertyStep` as
immediate fields, runtime properties and signals. The step reports errors
at the animation site. The resolver retains query-specific context.
Resolve only used queries. The resolver decides what to cache. Distinct
selectors for the same range must converge on the same canonical ID.
Preserve both the query location and the failing animation location.
Signals register through the same slot table as bindings. Their interpolation
belongs to the signal instance, so they supply a runtime property directly.

### Scene-free text parts

Phase 4C introduced this API for fixed initial content.

```rust,ignore
let (title, letters, words) = scene.add(
    Text::new("Make words move.").font_size(72.).with_letters().with_words(),
);
let emphasis = title.select("move");
```

Each request adds one collection to the output tuple in call order.
Use the existing insertion path and keep the ordinary title handle. Split
only requested collections during insertion. Reject a bound content input
with a caller diagnostic because the builder's stored string can be stale.
The earlier temporary prototype retained a source snapshot. This design
instead borrows the initial string only while segmenting it.

Use Unicode grapheme and word boundaries. Skip whitespace-only graphemes
and preserve the existing word rules. Share byte-range iterators with
`scenery_text` so bulk segmentation avoids constructing a temporary
`TextRange` and cloning the source Arc for every item. Store the text ID
and byte range inline with the query location. Return contiguous collections
supporting indexing and reverse iteration. Each split collects into a boxed slice in
one pass, allowing a final shrink during construction.

A temporary counting allocator around `scene.add` in a fresh default-feature
debug scene counted 17, 23 and 27 allocation or reallocation calls for
10, 1,000 and 10,000 ASCII letters respectively, including scene storage.
On the tested 64-bit build the inline handle occupied 40 bytes by default
and 48 with math enabled. The previous 16-byte handle had a separate heap
query. Inline storage increases the size of fields captured by animation
steps. These counts do not measure elapsed time or total memory.

Keep registration lazy. A renderer probe showed that an unused registered
selection can mask later parent fill changes. Resolve equivalent literal and
range queries to the same selection. Test that animating one out of 1,000
letters registers one selection. See [deferred bindings](#deferred-bindings) for reactive use.
Byte offsets alone do not identify a writable presentation slot.

Retain math's explicit groups, visible term matching and per-edit state.
Splitting raw LaTeX into graphemes would expose control sequences. A facade
test confirmed that `part(0)` and `select("x")` for the same grouped term
share one selection across a replacement and backward seeks.

### Deferred bindings

Deferred properties work through ordinary builder inputs, `.map()`,
`computed()` and `scene.bind()`. Text selections and math parts use
`TextSelectionHandle`. Equation edit presentation slots have separate lifetimes.

```rust
let (_, words) = scene.add(Text::new("one two").with_words());
let mark = scene.add(Circle::new(4.).fill(words[0].fill()));
scene.bind(words[1].opacity(), mark.opacity(), std::convert::identity);
```

#### What the investigation established

- `Source::register` already has mutable world access. It runs during scene
  construction, including recursively inside computed inputs. It returns
  a prepared reader immediately. `BindingPlan::prepare` validates the graph
  later, after animation lowering. Moving validation alone cannot fix lookup.
- A temporary Rust probe resolved a selection opacity source at registration
  and returned the existing concrete `Property` reader. A computed circle
  opacity followed the animation through end, start and midpoint. Literal
  and byte-range queries shared one slot, an unused query created none,
  and a manually resolved destination completed a cycle that validation
  rejected. This exercised valid lookups only. No new syntax or runtime
  changes shipped with the probe.
- The probe exposed a paint bug in the old implementation. A blue title
  animated to red retained blue in a read-only selection. Even reading
  opacity would have masked the new colour. Phase 5B.3b fixes this.

#### Selection inheritance and performance checks

In 5B.3b, `Selection::fill` became an optional override. Text and math
combine explicit colours and opacity in `Selection::apply_paint`. A range
has one animation value even when its glyphs have different colours.
`Text::selection_fill` uses the latest earlier explicit selection covering
the entire range, falling back to the title fill. A partial overlap affects
only the painted glyphs it covers. Disjoint ranges appended in source order
skip duplicate and containing-range scans.

MotionGfx bakes independent parent sequences first. After simulation
histories are ready, Scenery samples once per distinct start time for
inherited fills. Each deferred sequence then bakes once against that
snapshot. Rewinding across its first clip clears the override. An explicit
entrance keeps its existing hold semantics. Ordinary scenes keep the
single-pass bake.

Regression tests check the paint sink as well as the stored values.

- Animate a blue title to red while a word only scales or fades. That word
  must follow the title. Verify the same behaviour for math, retaining
  primitive colours where supplied. A read must have no visual effect.
- Start a word fill animation after the title changes. Start from the
  inherited colour at that instant. Seek before the override and verify
  inheritance resumes. Compare a direct seek with forward playback.
- An explicit fill equal to the parent's current colour still overrides
  future changes. Track whether a writer is active independently of colour
  equality. Preserve the existing last-registered precedence among explicit
  overrides, counting writers only. Test nested and partially overlapping
  ranges with readers registered in either order.
- Share the rule for selecting the winning explicit fill across text spans
  and math primitives. Retain their existing coverage traversals, local
  transform composition and multiplied opacity. Leave node storage and
  general style inheritance alone. A single range can cover differently
  coloured spans. Do not assume a range has one composited pixel colour.
  Test parent-driven fill changes and dependencies.

Callgrind A/B against Scenery `abd67ac` with MotionGfx `94f7710` on
both sides. The authoring harness splits 1,000 ASCII letters, animates
the title and then changes one or all letter fills together. The painting
harness uses pre-shaped text with zero, one or 1,000 opacity selections.

| Instructions | Before | After |
| --- | ---: | ---: |
| Build and compile one fill | 371,336 | 83,677 |
| Build and compile 1,000 fills | 19,049,334 | 12,727,338 |
| Forward sampling, 1,000 fills | 38,814,579 | 38,593,941 |
| Backward seeking, 1,000 fills | 39,560,009 | 39,102,038 |
| Paint plain text | 80,787 | 49,834 |
| Paint one selection | 80,946 | 49,974 |
| Paint 1,000 selections | 203,751 | 157,804 |

The sparse setup case benefits from an ASCII split that skips whitespace.
Unicode input keeps grapheme segmentation. The paint loop checks visibility
once per span. These counts do not establish elapsed time or memory usage.
The comparison excludes the cost of switching MotionGfx revisions.
Distinct staggered fill starts require separate preparation samples and
should be measured separately from simultaneous starts. Delayed overrides
also store a restoration callback on the first sampler.

#### Registration and sampling (5B.3c)

`ResolveTarget::resolve` takes mutable model access. Animation lowering can
also use its scoped cache and register inherited baking. A reactive reader
reserves a stable range on first registration. A writer activates it.
Both routes share the same concrete property ID for the same source and
range. Finish editing the starting text before registering a binding.
Registration captures that source snapshot. Subsequent content changes
disable painting for mismatched ranges until the source returns.

`Source::register` returns a result. Failures propagate through mapped and
tuple inputs. The scene reports the first failure through `try_compile`.
`BindTarget` accepts both existing property conversions and deferred writers.
There is no extra registration queue or selector lookup during sampling.

When preparing the graph, expand inherited fill reads after animation
lowering. Include covering paint owners in precedence order, stopping at
a permanent override. Otherwise include the title. Read-only reservations
do not affect priority. Sampling still computes the inherited colour from
the current overrides, which can change during a backwards seek.

The 5B.3c authoring Callgrind comparison against `a081499` found instruction
changes between −0.29% and +0.35% across 12 existing cases. Compiling
1,000 letter fills rose 0.22%. Forward and backward sampling each rose
about 0.04%. The harness does not isolate the new selection bindings or
measure allocations, elapsed time or paint cost.

#### Property guarantees

Keep `Source` for readable values and `Animate` for building changes.
Computed values and sample time are read-only. `Zoom`, `SmoothZoom` and
`GridZoom` build specialised changes, sometimes coordinating multiple domains.
Their underlying properties are the reactive data. Also, source values
currently require `PartialEq` for change detection while animation values
do not. A global supertrait would tighten custom value requirements.

In 5B.3d, `Fillable<M>::Fill` guarantees both `Animate<M, Value = Color>`
and `Source<World<M>, Value = Color>`. A helper taking `&impl Fillable`
can call `computed(target.fill(), ...)` directly. The facade tests exercise
one preset and one reactive helper on a component, shape and selection,
including an inherited fill restored on rewind. Generic destination writes
still need their own bounds. Generic code maps a value with
`computed(source, f)`.

### Specialised animations after the timing pilot

**Per-use factories.** Let a public constructor run a fallible closure during
lowering, allocate model-owned state and return an ordinary child animation.
The library scopes timing defaults, restores the enclosing context, propagates
diagnostics and lowers the child. For equation edits, let the parent coordinate
its main transition with the actual child duration. Keep matching, reflow,
ink centres and presentation storage in math. Preserve `morph_to`, `append`,
`replace`, `replace_all` and the custom `_with` presets. Cloning an animation
must allocate independent presentation slots on each use. Sampling must
never rerun the factory.

**Prepared changes.** Build on `lower_prepared_change` and
`lower_prepared_change_with_return`. Validate the public helper against chart
follow and zoom, including fitted destinations and reverse paths. Preserve
the distinction between resolving an ID during compilation and preparing a
curve from the value at the start of a baked action. Grid zoom and FLIP
layout can keep coordinated `Step` implementations. Share their timing and
child-lowering operations where a downstream example requires them.

## Downstream integration test and acceptance

Use the existing charts, equation edits and text selections as integration
consumers. Add small cases to [the facade fixture](../tests/extensions.rs)
for individual public helpers. No second chart model is needed. Keep the
current specialised steps working through the timing pilot. Validate deferred
animations with both text selections and the downstream meter.

Compare the same external code with a built-in consumer for each helper.
Require forward, backward and repeated samples, caller locations, overlap
errors and unchanged headless frames. Check direct target size, allocations,
generated code and build costs. Measure setup and sampling separately using
the [repository guidance](../AGENTS.md). Avoid new per-frame dispatch or
allocation for direct fields.
