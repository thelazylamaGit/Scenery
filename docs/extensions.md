# Extending Scenery

The [working example](../tests/extensions.rs) imports only scenery. Start
with `scenery::prelude::*`. The lower-level contracts live in
`scenery::authoring`, with MotionGfx paths and track types available through
`scenery::motiongfx`.

## Package a motion

Return `Animation` from a function and combine ordinary animations with
`all`, `chain` or `flow`. For method syntax, define a local trait like
`Pop` and implement it for `Handle<T>` with `T: Node2d`. Callers import
that trait to use the method. Use `Transformable` operations for motions
that should also work on selections or parts of an equation.

With the math feature, pass the same `fn(Replacement) -> Animation` to
`replace_with` and `replace_all_with`. The example slides the two sides
independently and includes `edit.reflow()` to move surrounding terms.
Leave timing to the caller when the entire preset should take one duration.
Append and morph have their own controls.

## Assemble a visual

Return `impl Component<Output = Badge>` from a constructor. Inside
`component(Group::new(), ...)`, add children to the supplied scene and
return a local struct containing the handles callers should control.
Scenery parents the children and applies placement to the group. Keep the
root handle too if callers need to animate the group later.

## Animate your own data

1. Give each stored object a stable ID. The example has one meter, so a
   unit struct suffices. Implement both accessors of `WorldObject` so they
   resolve the same object. Use `authoring::Scene::<Meter>::new()` for a
   default model or `with_model` for an existing value.
2. Declare getters with `properties!` as shown below, or implement `Field`
   on a local marker. Set `State`, `Value` and `Behaviour`,
   then implement `path()` with the canonical MotionGfx path. Replace old
   `Target<Id, State, Value, Marker>` annotations with `Target<Id, Marker>`.
   Choose `Continuous` for ordinary numbers, `Discrete` for switches or
   `Continuous<I>` for your own MotionGfx interpolation marker. For a
   built-in default use `Continuous<<T as DefaultInterpolation>::Marker>`.
   A typed `Target` supplies animation, mapping and binding support.
   Use `.set()` for a switch. A bound field follows its source, so drive
   the source during that scene.
3. For a change that validates its starting value or destination during
   baking, implement `Step` and pass the supplied context and timing to
   `lower_fallible_change`. Use `lower_prepared_change` for a custom path.
   Wrap the step with `Animation::from_step`. Mark forwarding constructors
   with `#[track_caller]` to preserve the author's location.

### Declare fields on a local handle

The [facade fixture](../tests/extensions.rs) uses this pattern with a
local ID, model and interpolation strategy.

```rust,ignore
use scenery::{authoring::PropertyHandle, properties};

struct Gauge(Id);
impl PropertyHandle for Gauge {
    type Id = Id;
    fn property_id(&self) -> Id { self.0 }
}

properties!(Gauge => Meter {
    level: f64,
    #[interpolate(Logarithmic)]
    frequency: f64,
    #[discrete]
    mode: f64,
});
```

`gauge.frequency()` returns `Target<Id, fields::frequency::Marker>`.
Use `level: f64 => meter.level` for a nested path. For a second declaration
in this module, choose another namespace with
`properties!(mod panel_fields; Readout => Panel { level: f64 => meter.level });`.
Getters and markers are private by default. Write `pub Gauge => Meter`
to expose them from a library with public state, ID and strategy types.

The example meter uses three numeric fields. Its frequency uses a local
`Interpolation<Logarithmic> for f64` implementation for positive endpoints.
This leaves generated fields on their declared defaults. In the same crate
raw constructors that rely on marker inference can become ambiguous.
Use `Signal::new::<()>(10.0)` or `Property::new::<()>(id, path)` to
select ordinary numeric interpolation explicitly.

## When a field's object is known only at compile time

Implement `ResolveTarget<M>` on your query. Its `resolve` method returns
the canonical object ID or a typed error. For example, the [meter
fixture](../tests/extensions.rs) looks up a named meter and animates its
frequency using the same field marker as the direct handle.

```rust,ignore
let frequency = DeferredTarget::<_, Frequency>::new(MeterByName("main"));
let change = frequency.to(100.).over(ms(500));
```

Only animations included in the scene run the lookup. Equivalent queries
must return the same ID for overlap detection. Use `context.cache` for
expensive lookups shared within a compilation. Include the query location
in your error if it matters. Scenery records the animation location and
retains the concrete error for downcasting.

A deferred animation can drive a field that existing bindings follow.
Use a concrete target for `.map()` and `scene.bind()` because sources
register before animation queries resolve.

Scenery resolves selections and edit instances during compilation.
MotionGfx bakes and samples the tracks. Custom storage alone adds no
drawing code. Compose existing canvas objects for visible output.
