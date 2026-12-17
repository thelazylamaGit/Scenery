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
2. Implement `Field` on a local marker per field. Choose `Property::new`
   for interpolation or `Property::discrete` for switches, even when both
   store numbers. Use one canonical path per field so overlap checks work.
   A typed `Target` supplies animation, mapping and binding support.
   Use `.set()` for a switch. A bound field follows its source, so drive
   the source during that scene.
3. For a change that validates its starting value or destination during
   baking, implement `Step` and pass the supplied context and timing to
   `lower_fallible_change`. Use `lower_prepared_change` for a custom path.
   Wrap the step with `Animation::from_step`. Mark forwarding constructors
   with `#[track_caller]` to preserve the author's location.

Scenery resolves selections and edit instances during compilation.
MotionGfx bakes and samples the tracks. Custom storage alone adds no
drawing code. Compose existing canvas objects for visible output.
