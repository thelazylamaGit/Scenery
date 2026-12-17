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
`f64` fields with different behaviour and a custom interpolator. Add defaults
only where stable and unambiguous. A new dependency must never change timing.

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

## Reuse declarations across property families

Write the expanded Rust first. A reusable field list is data for generating
named markers, getters and applicable setters. A trait provides behaviour
consumers can write against. Only introduce a public trait when generic code
needs it. Keep `Transformable` movement and fade defaults and `Filled` colour
helpers. `Fillable` and `Strokable` currently associate markers with node kinds.
Preserve generic handle access and allow a selection to implement colour
operations without becoming a node.

Use one declaration mechanism for fill, stroke, transforms and user-defined
lists. Avoid a separate implementation macro for each family. Single fields
can be declared directly. Keep opacity independent of the transform list
because nodes store it separately. A composite can forward to a child handle
instead of declaring a second path to the same state.

### How a group name resolves

The earlier `properties!` sketches used two invocations of one proposed macro.
`group` meant "declare a reusable list" and `use Fill` meant "expand that list
here". Those tokens have no built-in Rust lookup behaviour inside a macro.
Independent invocations of `macro_rules!` cannot query a table of earlier
declarations. Drop that syntax from the initial implementation.

For the prototype use ordinary Rust macro imports and a callback. The list
passes its entries to the generator supplied by the caller. The same generator
consumes every list. This abbreviated example shows the expansion protocol,
not a proposed requirement for users to write callbacks.

```rust,ignore
// In the crate defining the reusable list.
#[macro_export]
macro_rules! transform_fields {
    ($emit:path, $root:ty $(, $prefix:ident)*) => {
        $emit! { $root, [$($prefix)*]
            position_x: f64 => position.x,
            scale: f64 => scale,
        }
    };
}
```

```rust,ignore
// In a consumer with a generator named getters.
use groups::transform_fields as transform;

transform!(getters, Transform);
transform!(getters, Appearance, transform);
```

`as transform` renames the imported macro. The last argument in the second
call is a storage path prefix. Both getters are named `position_x()`.
The first reads `self.position.x` and the second reads `self.transform.position.x`.
The prefix changes which memory is accessed. It does not rename a method.
Likewise a fill list applied under `style` selects `style.fill`.

A standalone two-crate Rust 2024 probe compiled and ran these two calls with
a getter generator. Pass the bracketed prefix as a single token tree through
the field repetition, then unpack it per field. The probe only exercised
lookup, aliasing and nested access. The Scenery pilot must still generate
typed paths, preserve docs and setter overrides, diagnose collisions, and
work with a renamed facade dependency and a downstream-defined list.
Keep the callback machinery out of ordinary field declarations. Export only
what cross-crate expansion needs. Use hygienic paths and a local handle or
extension trait when the consumer cannot add inherent methods to a foreign type.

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

## First experiment and acceptance

Extend [the facade fixture](../tests/extensions.rs) with a tiny model of named
series. Reuse one series through two queries and give two occurrences of a
cloned transition independent presentation state. Include a prepared zoom
whose return differs from its forward path. First write down which operations
the public API permits. `CompileContext::model_mut`, `cache`, `report` and
prepared lowering are already public. `Animation::lower`, scoped timing
internals and the sealed change builder currently limit composition. Record
the exact missing operations before adding a public helper. Keep blocked
cases as documented expectations until the corresponding slice compiles.

Compare the same external code with a built-in consumer for each helper.
Require forward, backward and repeated samples, caller locations, overlap
errors and unchanged headless frames. Check direct target size, allocations,
generated code and build costs. Measure setup and sampling separately using
the [repository guidance](../AGENTS.md). Avoid new per-frame dispatch or
allocation for direct fields. Defer typestate and derives until this works.
