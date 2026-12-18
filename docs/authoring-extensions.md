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
properties!(Meter {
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
The proposed attribute syntax above remains part of phase 5B.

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
    stroke_color: Color,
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

### Declaration generation and component placement

Today `object!` calls `markers!` for descriptors and adds canvas getters,
setters and trait implementations. `selection_fields!` also calls `markers!`.
In phase 3 keep all three working with the new field contract. In phase 5B
`properties!` replaces both higher-level declarations. Factor marker generation
into one internal expansion used by that macro and by descriptor-only cases
such as FLIP bookkeeping. Retire the standalone `markers!` spelling once
those callers migrate. Never generate a builder just to obtain a marker.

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
and reactive inputs. Rename the seven engine colour fields to `stroke_color` in phase 5A.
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
types and a fallible `resolve(&self, &mut CompileContext)` operation.
`DeferredTarget<Resolver, Field>` uses the same internal `PropertyStep` as
immediate fields, runtime properties and signals. The step reports errors
at the animation site. The resolver retains query-specific context.
Resolve only used queries. The resolver decides what to cache. Distinct
selectors for the same range must converge on the same canonical ID.
Preserve both the query location and the failing animation location.
Signals register through the same slot table as bindings. Their interpolation
belongs to the signal instance, so they supply a runtime property directly.

### Deferred bindings

Phase 4 tested a deferred animation driving a **direct** binding source.
In the [meter fixture](../tests/extensions.rs), `FREQUENCY` already has an ID
when `scene.bind(LEVEL, FREQUENCY, ...)` runs. Only the animation needs a
lookup. Phase 4B investigates what happens when the binding itself needs one.

These are proposed use cases. Each line is a separate experiment.

```rust,ignore
scene.bind(circle.opacity(), word.opacity(), |v| v);
let inverted = word.opacity().map(|v| 1.0 - v);
scene.bind(word.opacity(), circle.opacity(), |v| v);
```

Today `Scene::bind` registers the source immediately and takes a destination
convertible to a concrete property. A query needs a `CompileContext` that
exists later. Binding validation happens after baking. Investigate resolving
pending binding queries during compilation with the same model and cache
as animation queries, before dependency and write validation. Check when
builders and computed inputs need their initial values before moving any
registration. Keep immediate sources and signal sharing working as today.

Start with a binding that is the only use of a query. Verify that an unused
query registers nothing and a missing target identifies the query and binding
sites. Then use equivalent text selectors in a binding and an animation.
They must refer to the same selection, including for cycle and overlapping
write checks. Preserve the order of overlapping text ranges. Resolve once
per canonical object where possible, with no query lookup during sampling.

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
bindings with both text selections and the downstream meter.

Compare the same external code with a built-in consumer for each helper.
Require forward, backward and repeated samples, caller locations, overlap
errors and unchanged headless frames. Check direct target size, allocations,
generated code and build costs. Measure setup and sampling separately using
the [repository guidance](../AGENTS.md). Avoid new per-frame dispatch or
allocation for direct fields.
