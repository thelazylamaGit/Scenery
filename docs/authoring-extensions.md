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

A field author supplies a canonical path and a behaviour. Have the behaviour
construct the property from the path so a discrete marker cannot accidentally
request continuous interpolation. Start with explicit choices, including two
`f64` fields with different behaviour and a custom interpolator. Use a fixed
continuous default in the declaration macro. A new dependency must never
change timing.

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
It is the only property declaration authors learn. Keep explicit field lists,
including the few repeated transform paths. Drop the callback list proposal,
`property_group!` and the public group registry. Repeated declarations are
acceptable where they show which fields a target exposes. Repeated
implementations of binding, timing, lookup or interpolation belong in shared
Rust code.

The following is the intended syntax for the pilot. It is not shipped.

```rust,ignore
impl Node2d for Rectangle {
    type Kind = RectangleKind;
}

impl GradientFillable for Rectangle {}
impl Shadowed for Rectangle {}

properties!(Rectangle {
    size: Size,
    width: f64 => size.width,
    height: f64 => size.height,
    anchor: Vec2,
    radius: f64,
    fill: Color,
    stroke_color: Color => stroke,
    stroke_width: f64,
    #[discrete]
    line_cap: Cap,
    #[discrete]
    line_join: Join,
});
```

Keep the current engine storage. Repeat fill, stroke colour, width, cap and
join wherever those fields exist. Reserve empty opt-in traits for features
that already share storage. Move the existing gradient methods into generic
implementations for `T: GradientFillable`, following `Shadowed`. Keep
indexed shadows and node gradients out of the ordinary field list.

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
  neither a canvas builder nor a stored engine kind. Prove the ID accessor
  and module naming with two targets in one module before exporting the macro.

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
| `Transformable`, `Filled` | Keep public behaviour and defaults. Forward through the declared accessors without new supertraits. Retain node opacity outside `Transform`. |
| `selection_fields!`, edit accessors | Reuse descriptor generation. Query registration and per-edit side lookup stay in their adapters. Keep the paths rooted in `TextSelection` and `Appearance` respectively. |
| `controls!`, engine kind tables | Retain specialised equation controls and engine dispatch. Neither declares ordinary properties. |

### Uniform access and the breaking changes

The macro owns the inherent getter. Implement shared operations on the
receiver that exposes the property. Use the existing `Filled<M>` contract
for generic colour animations on handles and selections. Give stroke the
same receiver-based treatment. Use associated output types where generic
consumers need mapping or binding. Forward explicitly with `Handle::<Circle>::fill(*self)`
to avoid recursion. Avoid a second trait exposing the same method to the
same receiver. Test direct access without importing a trait and generic
access through the facade. A downstream field named `fill` gets no special
behaviour from its spelling.

Rename the handle getter `stroke()` to `stroke_color()` and migrate those
callers. Keep two-argument builder calls unchanged, including grid and line
series. Test the shorthand against the two generated setters for both fixed
and reactive inputs. The engine field stays named `stroke`.
 Preserve defaults. A circle starts with a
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

The nine current `object!` callers fall into these batches. Ship each batch
with its tests. Keep the old macro private only during migration and delete
it and unused helpers with the last caller.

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
Use this representation for the first in-crate trial.

```rust,ignore
struct Target<I, F: Field, V = <F as Field>::Value> {
    id: I,
    marker: PhantomData<fn() -> (F, V)>,
}
```

Keep `V` in the conversion's input type and require `F: Field<Value = V>`
on construction and operations. The probe accepted fixed and target inputs
with the two-argument spelling and an ID-sized target. This isolated result
does not establish compatibility with every Scenery bound. Verify real
`Input`, `From<Target> for Property`, indexing, `Source`, `BindingSource`
and `PropertySource` implementations together. Preserve ordinary calls such
as `Circle::new(other.radius())` without conversions.


## Resolve identity separately from animation state

| Lifetime | Existing examples | Reusable mechanism |
| --- | --- | --- |
| Known ID | Shape, shadow, background, clip, chart domain | Direct target or runtime property |
| Shared identity resolved on demand | Text query, signal registration | Deferred target returning a concrete ID, with model-specific registration |
| Fresh for each occurrence | Equation presentation, a downstream transition | Factory invoked once per use during lowering |
| Temporary for one compilation | Selection lookup, layout planning | Existing typed `CompileContext::cache` |
| Depends on the baked starting value | Chart follow, smooth zoom, custom path | Prepared change with explicit return handling |

**Deferred targets.** Pilot `ResolveTarget<M>` with associated ID and error
types and a fallible `resolve(&self, &mut CompileContext)` operation.
`DeferredTarget<Resolver, Field>` supplies the shared animation construction
and caller diagnostics currently repeated in selection-specific steps.
Resolve only used queries. The resolver decides what to cache. Distinct
selectors for the same range must converge on the same canonical ID.
Preserve both the query location and the failing animation location.
Check signal registration against this pattern without changing how signals
are shared between bindings and animations.

Deferred mapping and binding need a separate preparation test. Resolve early
enough to register dependencies and detect cycles, overlapping writes and
missing objects. Animation lowering alone cannot supply these guarantees.
Keep these operations unavailable until the binding plan can support them.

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
current specialised steps working through the timing pilot. Extract shared
resolution and factory APIs separately once a consumer demonstrates the gap.

Compare the same external code with a built-in consumer for each helper.
Require forward, backward and repeated samples, caller locations, overlap
errors and unchanged headless frames. Check direct target size, allocations,
generated code and build costs. Measure setup and sampling separately using
the [repository guidance](../AGENTS.md). Avoid new per-frame dispatch or
allocation for direct fields.
