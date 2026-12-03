# MotionGfx 2D

Objects, styles, geometry, attachments, and 2D camera semantics live here. This
crate depends on Kurbo/Peniko directly, not Vello, Winit, or a GPU. The
`Scene` and `CompiledScene` names are convenience aliases for the shared
`scenery_motiongfx::Scene<Canvas>` / `CompiledScene<Canvas>` lifecycle.
Import `motiongfx_2d::prelude::*` for the common types. `scene.add` returns
a typed `Handle<T>`, such as `Handle<Circle>`, whose methods are all plain
methods, so none need a trait import.
After sampling, `compiled.get(handle)` returns that object's state, such as a
`&Circle` for a circle's handle.
Shapes, paths and text keep their position, scale and rotation together in a
`transform: Transform` field (`compiled.get(dot).transform.position`); builders
and handles still set and animate each part directly (`.position(..)`,
`dot.rotation()`). The camera keeps its own fields, because its scale sizes the
view rather than an object.
The portable model makes no claim that every renderer already supports it.

`Object<T, M>` and `Input<T, M>` are thin local adapters over shared authoring
preparation. They supply shape setters and tuple/geometry conversions without
reimplementing the timeline or dependency evaluator. The default model is
`Canvas`. Constructors normally infer it from `scene.add(...)`; a detached
builder used without a scene may need `let shape: Object<Circle> = ...`.
Components can construct builders without borrowing a scene.

For composite models use `scenery_motiongfx::Scene<MyModels>` and implement
`Model2d` to expose a contained `Canvas` store. The same shapes, signals,
computed descriptions and typed core properties work in that shared scene.
See [the headless composite model test](tests/composite_model.rs).
`bind_mut` collections use the shared `BindMutStorage`/`BindMutHandle` contracts;
the provided 2D collection adapters currently target `Canvas`. A composite
model supplies its own safe borrowing adapter or specific `BindMutTargets`
implementation. It does not need another timeline.


See [architecture and direction](../../docs/authoring-architecture.md) for the shared
authoring design, performance boundaries and future reactive/editor options.

Portable 2D model and typed authoring with rectangles, circles, lines, stroked paths and text,
used by `moving_square`, `insertion_sort`, `commit_graph` and `sine_unit_circle`. `Scene::add` creates stored object
state and returns typed authoring properties. Shape constructors produce
`Object<T>` authoring descriptors; `scene.add` stores their plain state and
registers any driven fields. Handles belong to the scene
that created them; do not mix handles between scenes.

`scene.set_background(color)` sets the renderer's clear/base color,
without creating geometry. It accepts a fixed `Color`, signal, or computed
color; the last call wins, including over an earlier call's signal. The default remains RGB(28, 28, 46). For a fixed initial color, retain the
returned property to animate it with ordinary changes. When using a signal,
animate that signal. The shared Winit host reads `CompiledScene::background()` after
sampling and passes it to `RenderParams::base_color`. Other rendering hosts
should do the same. The background fills the render target regardless of
camera transforms; playback controls retain their own painted background.

`Rectangle::new(width, height)` applies the other defaults internally. Optional
`.fill(color)` and `.stroke(color, width)` calls customize the initial state;
struct literals with `..Rectangle::default()` remain supported. Shared
`colors::{BLUE, ORANGE, WHITE, ...}` constants avoid repeated RGB definitions.
`colors::{hsl, hsv, oklch}` build a colour from hue, saturation/chroma and
lightness/value (all 0 to 1 except hue, in degrees); add transparency with
`.with_alpha(a)` on any colour. Use `oklch` for even-looking gradients. They
return ordinary sRGB colours, converted once when called. To animate one
channel, such as hue, keep it in a signal and fill with
`hue.map(|hue| oklch(0.72, 0.17, hue))`; the colour is only recalculated
when the signal changes.
`Rectangle::from_size(size)` also accepts a tuple such as `(160.0, 160.0)`,
a `Vec2`, or a `Size`.
`.position((x, y))` sets the initial center and `.radius(value)` sets a corner
radius. Object handles expose typed getters: `position().to(point)`,
`position().to_xy(x, y)`, `position_x().to(x)` and `position_y().to(y)`.
Rectangles also have `width()` and `height()`, which animate one side of
`size()`; like `position_x` and `position`, a side and the whole size overlap
if animated at once.

A rectangle's `.anchor(..)` chooses which of its points the position marks
and the point it rotates and scales about, as a fraction of its half-size
(y up): `anchor::CENTER` (the default), `anchor::BOTTOM`, `anchor::TOP_LEFT`
and the other named points, or any `Vec2`. A bar anchored at its bottom edge
grows upwards with just `bar.height().to(h)`:
`Rectangle::new(w, h).anchor(anchor::BOTTOM).position((x, baseline))`. The
anchor is an ordinary field: animate it with `bar.anchor().to(..)` or let it
follow a signal. Because the position stays put, changing the anchor moves
the rectangle so the new point sits at the position, as Motion Canvas's
`offset` does. To turn around a point outside the rectangle, attach it with
`relative_to` to a parent at that point and turn the parent.
`shift(dx, dy)`, `scale_by(factor)` and `rotate(radians)` are relative helpers
using the action-start value. `fill_to(color)` is an animated convenience;
`set_fill(color)` is an immediate scheduled change. Which methods a handle
has follows from its object's capability traits: `Transformable` (position,
scale, rotation), `Fillable`, `Strokable` and `Fadable` (opacity), each
implemented by the object types that have those fields, with one
`impl<T: Transformable> Handle<T>` block (and so on) supplying the methods.
Generic code names the traits as bounds, so
`fn rise_in<T: Transformable + Fadable>(o: Handle<T>) -> Animation` works for
any shape or text. A tipped line's handle holds the line's `Handle<Line>` and
each tip's as public fields (`arrow.line`, `arrow.end_tip`). Each object type declares its fields once, with
`properties::object!`, which generates its builder setters, field markers and
handle getters.
Whole-position and per-axis changes on the same object write overlapping
fields, so running them at the same time is a `compile` error (as is any
overlap on one property); separate axes are independent.

`Scene` owns the objects and gives them identities for MotionGfx targeting;
it is not a renderer or window. A standalone rectangle is just initial state.
Registering it with `Scene::add` returns its typed property handles.
`scene.compile([..])` consumes the scene so baking sees the same objects
and initial state that playback will own. There is one `compile` call per
scene. Animations are values, so build them anywhere (helper functions,
loops, methods on your own components) and pass them in; they all contribute
to the same timeline. Independently compiled `CompiledScene` instances do not
yet have a merge/concatenation API.

`Scene::add` uses the `SceneObject` trait to select registration from the
argument's type at compile time. Additional built-in shapes can implement this
same contract; reusable components can implement it by adding constituent
objects and returning their own component handle. No shape-specific public
insertion method or per-frame registration dispatch is required.

Plain text is an ordinary scene object:

```rust
let title = scene.add(
    Text::new("Insertion sort")
        .position((-400.0, 250.0))
        .font_size(24.0)
        .fill(WHITE),
);
```

`Text` exposes `position`, `font_size`, `fill`, `opacity`, `scale`, `rotation`
and `content` targets. `title.set_content("Sorted")` replaces content at its
point in the timeline without adding duration. Alternatively,
`title.content().to("Sorted").over(s(1))` holds the old content until the
change's end. These are discrete replacements, not glyph morphs.
`CompiledScene::text(handle)` reads sampled text state.

Text position anchors the top of the block. `TextAlign::Left` (default),
`Center`, or `Right` controls horizontal anchoring; positive scene y points up.
Mixed rectangles and text render in their `scene.add` order.

### Shared text styles

```rust
let size = signal(56.0);
let labels = TextStyle::new()
    .font_size(&size)
    .align(TextAlign::Center);

scene.add(Text::new("Radius").style(&labels).fill(INK));
scene.add(Text::new("Area").style(&labels).fill(RED));
// One of the animations passed to `scene.compile`:
size.to(72.0)
```

`TextStyle` is a typed partial preset with optional `font_size`, `align`, `fill`,
and `opacity` inputs. Its constructor applies no defaults. `.style(&preset)`
applies only configured fields; subsequent styles or direct setters override
earlier values and replace obsolete reactive wiring. Content, position,
transforms and parent attachment stay on the individual object.

Styles accept fixed values, signals, computed values and matching property
sources, using the same setters/binding registration as explicit object code.
A fixed style establishes initial values that can be animated per object. For
fields driven by a shared signal, animate that signal instead. The preset itself
is not an animation target or a live theme: changing it after application does
not change already-created objects. Clone a preset to derive a variant.

`ApplyStyle<T>` restricts each preset to compatible object types at compile time.
Currently `TextStyle` implements `ApplyStyle<Text>`; other style families can
opt in when needed. Style and object setters share one property declaration,
and applying a preset goes through existing setters rather than a second
property system. Inputs are retained during construction; no style object or
style-resolution pass is stored in playback. Shared reactive inputs have their
usual binding evaluation costs. No CSS cascade, selectors, layout, automatic
inheritance or new crate is introduced.

`Text::new("5").relative_to(bar).position((0.0, -40.0))` anchors text to a
rectangle's anchor point (its center unless set otherwise). Its position is then a local offset; it inherits the
rectangle's translation, rotation and scale automatically, without extra
animation tracks or cache rebuilds. The text's own position/scale/rotation
remain independently animatable, and its color/opacity stay independent.
The initial anchoring implementation supports rectangle parents in the same
scene, and now circle parents too. Circles can also use `relative_to(parent)`
to build anchored rings and reusable components. Parents must already exist
in the same scene. Only transforms are inherited; color and opacity remain
independent. This is not a layout engine.

`Circle::new(radius)` creates a filled circle. Use `.fill(TRANSPARENT)` and
`.stroke(color, width)` for a ring. Its handle exposes `position` (and
`position_x`/`position_y`), radius, fill/stroke, stroke width, opacity, scale
and rotation. Circle scale
transforms the stroke as well as the geometry, including anchored children.
Text can anchor to a circle using the same `relative_to` method.

`Path::new(points)` creates a polyline; `Path::from_bez_path(geometry)` accepts
arbitrary quadratic/cubic geometry. `.stroke(color, width)` stores its style,
and `.end(0.0)` initially hides it. Animate `path.end().to(1.0)` to reveal it.
`start`/`end` are normalized visible-range fractions. They reuse Peniko's
existing segment-based tracing, not arc-length parameterization. Position,
scale, rotation, opacity and stroke properties are also animatable.

Path source geometry is shared through `Arc<BezPath>` so timeline baking does
not clone large point buffers. Visible geometry is cached separately, outside
sampled state, and rebuilt only when the source or visible range changes.
Moving, fading or changing the stroke style of a path reuses its geometry.

Every scene has one camera, initially centered with frame scale 1 and rotation 0.
`scene.add(Camera::new())` replaces it and returns a handle with typed
`position` (and `position_x`/`position_y`), `scale` and `rotation` targets;
as with the background, the last camera added wins. Animate them like any other property, for
example together inside `all([..])`. Frame scale 0.25 shows a quarter of the normal
width/height, giving four times the magnification. Positive
camera rotation is counterclockwise, so the world rotates clockwise.
Frame scale must remain finite and positive, and position/rotation must be finite.
The shared view transform leaves geometry caches unchanged; all scene objects
receive it, while the host's playback controls remain in screen space.

For an attached view, configure initial state before `compile`:

```rust
let camera = scene.add(
    Camera::new().relative_to(circle).position((0.0, 80.0)),
);
```

The target must already exist in this scene. Attachment follows its sampled
world position, including ancestor transforms, but does not inherit its scale
or rotation. Camera position is an offset in world axes. Resolution happens
when rendering after timeline sampling; it has no accumulated follow state,
so seeking works in either direction. `CompiledScene::camera()` reads sampled
camera state, whose position remains the local offset when attached.
See `camera_zoom` for a Manim-style zoom to a circle's tangent and back.
It interpolates frame scale and position together, then derives magnification
as `1 / scale` during rendering. This matches the reference's frame-size
interpolation. There is one scale value, rather than independent zoom and
frame-scale properties that could conflict.

Text uses real font shaping through [scenery_text](../scenery_text/README.md)
and Vello glyph runs. Fira Sans is embedded by default; `.font_family("...")`
selects a registered family. `TextStyle` shares font/layout/paint inputs just
like explicit setters. `font_weight` accepts numeric values or `FontWeight`
constants; `font_style` selects normal/italic/oblique. Line height is a font-size
multiplier, letter spacing is in canvas units, and wrap width zero is unconstrained.
`tabular_numbers(true)` requests equal-width digits (OpenType `tnum`, present in
the embedded Fira Sans) so animated counters do not jitter; fonts without `tnum`
keep their default figures.
Position anchors the block's top; `TextAlign` anchors its total width horizontally.
It does not set per-paragraph alignment or provide a general layout system.

`text.select("word")`, `select_nth("word", occurrence)` and `select_range(bytes)`
describe deferred fill/opacity animation targets. They don't borrow the scene
and resolve when it compiles. Animate them like any other property:

```rust
use motiongfx_2d::{Scene, Text, colors::ORANGE};
let mut scene = Scene::new();
let title = scene.add(Text::new("Shoes & Cats & Dogs"));
let second = title.select_nth("&", 1); // zero-based occurrence
let animation = scene.compile([second.fill().to(ORANGE)]);
```

Only used selections register; missing literals/invalid UTF-8 byte ranges produce
`CompileError::Animation` from `try_compile`, with source/query/call-site details
(the error's `Target` kind downcasts to `SelectionTargetError`, whose `cause()`
is the `SelectionError`). `compile` panics before playback for the same error. `TextRange` itself remains
a separately checked range utility returning `SelectionError`.
Registration searches initial fixed content, never during sampling. It memoizes
queries during preparation; identical resolved ranges in the same text reuse one
paint state, including independently constructed queries. Reuse the description
for repeated animation; it is Clone, while ordinary object handles remain Copy.
Descriptions share their query through Arc; strings/glyphs are not duplicated per
field. Construction caches/descriptions are not retained by compiled actions.
Different overlapping ranges use registration order (first scheduled use): the
later registered range wins. A selection initially copies the text fill, then
owns fill independently; selection opacity multiplies text opacity.
Changed content disables the selection until the same source returns on a seek.
Partial ligatures paint as whole clusters. Selections are metadata, not additional
scene objects. Whole-object position/scale/rotation continue to work normally.

Built-in object handles store one typed ID, not one per property. Rectangle,
Circle, Text, Line, Path, Triangle and Chevron handles are pointer-sized (8 bytes
on 64-bit targets); the scene-wide camera has a zero-sized ID/handle. This
replaces the previous bundles (Rectangle 104, Circle 88, Text 136 bytes). Typed
getters construct just the requested target without heap allocation, e.g.
`square.position_x().to(100.0)`. The getter itself is also a source/destination
for computations and bindings: `scene.bind(square.position_x(), &x, |x| x)`.
There is no separate public field-selector API needed for normal properties.
Generic runtime-selected properties remain available in authoring. Timing and
rendering performance have not been benchmarked; this is a handle-storage change.

Construction builders retain their original fixed/signal/computed setters. In
`Circle::new(10.0).position(&position)`, position is initial/reactive input;
in `circle.position().to(point)`, it is a scheduled animation target.

Each object's state, handle and fixed field declarations live together in its
own source file (`circle.rs`, `line.rs`, `text.rs`, `triangle.rs`, `chevron.rs`,
etc.). The `properties.rs` macro generates empty field markers and typed target
aliases there. `fields.rs` is only a re-export index for existing advanced paths.
The marker identifies which accessor to supply during preparation; it stores no
value. Each on-demand target stores its object ID, and the sampled object retains its
ordinary position/style values. This is static field identity, not a typestate
state machine, and does not remove bounds checks or introduce object pointers.

Renderer-owned layout is cached by content, font and layout inputs; paint and
transform animation do not reshape. Font size or weight changes can reshape,
while scale reuses glyph layout. Vello separately caches contiguous glyph paint
spans by layout generation and selection IDs/source ranges. Transform, fill and
opacity changes reuse these associations; rendering still reads animated paint
and emits normal glyph commands. Per-part geometry effects can preserve this
mapping when source identity is unchanged; changed glyph correspondence must
invalidate/rebuild it. Source strings are `Arc<str>`, avoiding copies
of their allocations when sampling. Advanced write-in, per-part transforms and
text replacement/matching transitions are future work, not implemented features.

The current renderer compares layout keys and selection IDs/ranges during each
visible text render. Selection ranges themselves are fixed after preparation;
the range comparison is conservative, including for renderer reuse. It does not
repeat substring searches or reshape text for color/transform animation. We are
leaving this mechanism in place until dynamic text effects justify revisiting
it. See [text caching](../../docs/text-caching.md) for costs and rationale.

`Scene::compile` consumes the scene, builds a MotionGfx timeline and
bakes its targets. `CompiledScene::sample` uses the existing MotionGfx sampler;
`Painter` paints sampled state into any `scenery_render::Sink`, such as
`scenery_render_vello::Recorder`, which records straight into a
`vello::Scene`. A `scenery_render::View` says how the canvas fits the viewport. Object state is stored once, with geometry transforms
calculated when painting. The painter caches visible path ranges, text layout
and rounded triangles between frames, rebuilding an entry only when its object
changes; register extra fonts through `painter.fonts_mut()`. There is no
per-frame authoring interpreter. This does not remove ordinary MotionGfx
subject access, interpolation, or Vello command-recording costs.

Use centered logical canvas coordinates, y upward, and counterclockwise
radians. Rectangle scale changes geometry while keeping stroke width fixed.
Fill and stroke colors are independent. `smooth` reproduces Manim's default
normalized sigmoid easing for comparisons.

`Line::new(start, end)` stores endpoints without allocating a path buffer.
Its handle exposes `start`/`end` (and `start_x`, `end_y`, ...), stroke, stroke width,
opacity and `reveal`. Endpoints use positive-y-up coordinates and receive the camera
transform like all other objects.

Lines support `.line_dash([20.0, 20.0])`, `.dash_offset(value)`, and fixed-distance
`.start_offset(value)` / `.end_offset(value)` trimming. Offsets trim the full line
first, then `reveal` selects its visible prefix. The shaft uses native
Vello/Kurbo dashing. Numeric fields are tweenable; entire dash patterns use
discrete replacements.

Stroke builders also expose caps and joins, using Vello/Kurbo's typed enums:

```rust
use motiongfx_2d::{Cap, Join};

Line::new((0.0, 0.0), (200.0, 0.0))
    .line_dash([20.0, 20.0])
    .line_cap(Cap::Butt) // Flat stroke/dash ends; also Square or Round.
    .line_join(Join::Miter) // Sharp stroke corners; also Bevel or Round.
    .stroke(INK, 8.0);
```

Both default to `Round`, preserving existing appearance. They are available on
lines, paths, triangles, chevrons and rectangles, including their inline tips.
Caps apply to open ends and dash ends; joins apply between stroke segments.
They have no effect on fills, and caps have no effect on closed outlines.
Full circles expose neither option: their outline is closed and smooth. Future
open arcs or dashed circles can expose meaningful caps when implemented; no
unused cap/join fields are reserved on `Circle`. Shared stroke-paint code stays
separate from optional cap/join builders. Miter joins retain Kurbo's default miter
limit of 4. A line's stroke settings do not override its tips' own settings.

Like other properties, these accept signals/computed inputs. Handle changes are
discrete, not smoothly interpolated:

```rust
all([
    line.line_cap().set(Cap::Square),
    line.end_tip.line_join().set(Join::Round),
])
```

Round caps/joins derive their rounding from stroke width. They are not a numeric
corner-radius control. A triangle's fill remains sharp with a round stroke join
alone. Use its separate geometry `.radius(...)` to round the actual boundary,
as with a rectangle's `.radius(...)`.
For an open chevron, round caps and joins can round its existing stroked shape
without adding filled geometry.

### Inline endpoint shapes

```rust
let line = scene.add(
    Line::new((0.0, 0.0), (200.0, 0.0))
        .start_tip(Circle::new(6.0).fill(RED))
        .end_tip(
            Triangle::new()
                .size(24.0)
                .angle(0.6)
                .fill(RED)
                .stroke(INK, 2.0),
        )
        .stroke(INK, 4.0),
);
let animation = scene.compile([
    line.start_tip.radius().to(10.0),
    line.end_tip.angle().to(0.9),
    line.end_tip.fill().to(ORANGE),
]);
```

`start_tip` / `end_tip` accept ordinary `Object<Circle>`, `Object<Triangle>` or
`Object<Chevron>` descriptions. No separate `scene.add` is needed. The old
boolean arrow flags and shared `arrow_size` have been replaced by this API.
The returned handle retains the concrete tip types: a circle exposes `radius`,
while triangles and chevrons expose `size` and `angle`. Triangle also exposes
its independently animatable corner `radius`. The line's own fields are on its `line` field (`arrow.line.reveal()`), and
`compiled.get(..)` reads the line from either a plain or tipped handle and
each tip from its own handle. Tipped lines and their shapes also work with `bind_mut`.

`Triangle::new()` and `Chevron::new()` default to a 24-unit axial length and a
pi/3 full opening angle. Their local apex is at the origin, pointing along +x;
the base corners are `(-size, ±size * tan(angle / 2))`. Triangle closes/fills the
outline; chevron is an open stroked outline with no fill; `line_cap` and `line_join` make its ends and apex flat or rounded.
Sizes must be finite/nonnegative and angles strictly between zero and pi.
Setters accept fixed values or reactive inputs, just like other shape builders.
Both shapes are independently usable with `scene.add`, with the same geometry,
styling and render implementation as their attached versions.

Triangle supports true rounded geometry, with the same boundary for fill and
stroke:

```rust
Triangle::new().size(24.0).angle(0.6).radius(2.0).fill(INK)
// On a registered triangle tip:
line.end_tip.radius().to(4.0)
```

Radius defaults to zero (the original sharp triangle), accepts reactive inputs,
and is measured in local canvas units. Negative radii behave as zero; nonfinite
values are rejected. Rendering clamps the effective radius to the inradius
(the largest circle that fits inside the triangle), preventing corner overlap.
The requested radius property is retained, so size/angle changes can change the
effective limit. Corners are circular fillets represented by cubic path curves.
The rounded path stays inside the original triangle. Position still anchors the
nominal sharp apex, so rounding cuts back its visible point rather than moving
the object. Tip shaft trimming uses the actual curved boundary, including local
rotation/scale.

The Vello renderer caches local triangle geometry outside sampled state and
rebuilds it only when size, angle or radius changes. Styles and transforms reuse it. Geometry uses
fixed-capacity storage without a per-frame heap path allocation. Chevron stays
an open stroked shape with cap/join controls and does not expose a radius field.

The portable `Line::layout` places each tip in an outward-facing endpoint frame after offsets and
reveal. Shape position/rotation are local offsets within that frame; scale also
scales its stroke. Circle position anchors its centre; pointed shapes anchor
their apex. The line reserves the inward geometric extent for circles/triangles;
an open chevron lets the shaft meet its apex. Stroke thickness does not expand
that trim calculation. Both tips shrink uniformly when necessary to fit a short
visible segment, without changing sampled shape state or reversing the shaft.
Degenerate/fully trimmed lines and zero reveal hide the tips too.

Tip styles are independent of shaft style. Line opacity multiplies tip opacity;
transparent or zero-width shafts can still show tips. Attachments use shared
shape pools internally, have no independent draw-order entry, and render with
their line (shaft, start tip, end tip). A tip cannot also use `relative_to`:
the line supplies its parent frame. Copying a descriptor creates independent
instances; use signals for shared animated values. Built-in tip geometry uses
stack data with no extra path-buffer allocation. No per-tip update callback is
needed to follow the line. Arbitrary custom-object attachments are not yet
supported.

## Signals and computed properties

```rust
use motiongfx_2d::{computed, signal};

let progress = signal(0.0);
let radius = signal(80.0);
let position = computed!((progress, radius) => {
    let angle = progress * std::f64::consts::TAU;
    return (radius * angle.cos(), radius * angle.sin());
});
let dot = scene.add(Circle::new(6.4).position(&position).fill(YELLOW));
let line = scene.add(Line::new((0.0, 0.0), &position).stroke(BLUE, 2.0));

// Single-source calculations can be inline, without borrowing scene.
scene.add(Circle::new(radius.map(|r| { return r * 2.0; })));
```

`Signal<T>` is writable timeline state; `Computed<T>` is read-only, cached
native math. Both are standalone, cloneable descriptions, not `Copy` IDs or
mutable cells. Pass references to reuse them; retained dependencies are owned
internally. Each scene registers its own independent sampled state. Helpers can
return reactive descriptors without taking `&mut Scene`. Object properties are
sources too, but their handles remain scene-local.

`signal(initial)` is shorthand for `Signal::new(initial)`. Likewise,
`computed(inputs, calculate)` calls `Computed::new(inputs, calculate)`.
`computed!((progress, radius) => { ... })` expands to
`computed((&progress, &radius), move |(progress, radius)| { ... })`.
It removes repeated names while keeping dependencies explicit and fully typed.
For a single expression, omit the block:
`computed!((progress, radius) => progress * radius)`.
Both explicit `return` and Rust's final-expression return work. Position builders
accept either a `Point` or a computed coordinate tuple.

The old scene-owned constructors have been replaced, not retained as aliases.
Signal changes use the same `.to`, `.offset`, `.multiply`, `.over`, `.ease`
and `.spring` methods as object properties.
`signal.set(value)` describes a zero-duration action, not an immediate write.

Storage requires `Clone + Send + Sync + 'static`; comparison-based sources
also require `PartialEq`. Numbers, points and colors have existing tween
interpolation. Arrays, vectors, booleans, strings and custom types can be
stored and replaced with `.set`, or used in computed values. Tweening those
requires a meaningful interpolation implementation; generic array/vector
interpolation is not added here. Large source values may incur cloning and
comparison work; use shared buffers or direct mutation where appropriate.

Circle, rectangle, line, text, path and camera descriptor setters accept fixed
values, signals, computed values and matching object-property sources. Position
also accepts fixed tuples and computed `(f64, f64)` outputs. Constants create
no binding. Repeated setters replace earlier wiring for that field. Signal
relationships are stripped from the descriptor during insertion: stored object
fields remain plain points/numbers/colors, with evaluation in the existing
binding plan. Clone a descriptor to create objects that share the same inputs.

Standalone descriptions register when used by object builders, bindings,
updates, or timeline actions. Unused descriptions never evaluate. Registration
deduplicates shared calculations per scene; playback uses prepared indices,
without description lookups or dependency sorting. No dependency reads are
tracked automatically. Registered calculations evaluate once per changed input
tuple. The plan still reads/compares inputs on each sample and dispatches native
closures; it is not zero-cost or a lazy UI signals framework. Construction adds
shared description allocations and registration maps.

`Path::quadratic(start, control, end)` accepts sources for any control point.
Its exact geometry is cached until those points change; reveal/style animation
does not regenerate the source path. `Line::reveal` exposes a normalized visible
fraction without creating a path buffer, useful for animated grid lines.

## Advanced explicit bindings

```rust
scene.bind(dot.position(), curve.end(), move |reveal| {
    let angle = reveal * turns * std::f64::consts::TAU;
    Point::new(-320.0 + 80.0 * angle.cos(), 80.0 * angle.sin())
});
scene.bind(radius.end(), dot.position(), |position| position);
scene.bind(connector.end(), (curve.end(), dot.position_y()), move |(reveal, y)| {
    Point::new(-240.0 + reveal * turns * 320.0, y)
});
```

Closures that capture local constants/configuration use `move` to own those
captures. They are stored and run when sampling, not while building. A source
supplies its current sampled value, not an implicit progress parameter.
Properties, `Computed<T>` handles, and tuples of two to five sources are
supported. All values are local object state, not transformed world positions.
For a shared calculation use `let orbit = curve.end.map(function)`;
then `scene.bind(dot.position(), &orbit, |position| position)`. Its output is cached
once per changed input for all consumers. Tuples support one to five sources.

`scene.try_compile(..)` returns `Result<CompiledScene, CompileError>` and rejects
cycles, overlapping binding destinations, and timeline writes to bound fields.
`scene.compile(..)` panics on these errors during construction. Both initialize the sampled animation and bindings at
time zero. Bound fields can feed other bindings; execution order is prepared
once regardless of registration order. Ordinary property handles still must
belong to this scene; scene identity validation is not implemented.

`CompiledScene::sample` runs MotionGfx first, then the bindings (including
`bind_mut`) whose inputs may have changed;
rendering reads
the resulting state. Changed inputs execute native Rust closures; unchanged
inputs skip calculation/writes. This adds source reads/comparisons and native
closure dispatch; it is not zero-cost and not a scripting interpreter. Binding
functions must be deterministic functions of their declared inputs. Stateful
dt updaters, automatic dependency tracking and runtime rebinding are not
implemented. The sine example needs none of those: it reveals precomputed
geometry and derives the dot/line endpoints from the same sampled reveal.

## Writing whole objects: `bind_mut`

```rust
let progress = signal(0.0);
let dot = scene.add(Circle::new(6.4).fill(YELLOW));
scene.bind_mut(dot, &progress, |circle, progress| {
    let angle = progress * std::f64::consts::TAU;
    circle.transform.position = Point::new(80.0 * angle.cos(), 80.0 * angle.sin());
});
```

`signal(initial)` returns a typed, standalone animation property. It is
not a drawable or a dependency node. Animate it with the existing `.to`,
`.offset` and `.over` methods, inside any group. Sampled values use scene-local storage;
the descriptions themselves can be reused across scenes independently.
`scene.time()` is an explicit source of sampled `Duration`, clamped to the
timeline range, not elapsed frame time.

`scene.bind_mut(targets, sources, write)` is `bind` with mutable access to
whole objects: `write` receives the objects directly and the source values by
value. Use it to change several objects from one calculation, or to change one
in place (such as `Path::set_quadratic`, which reuses the geometry) instead of
building a new value. For a single property, prefer a builder input or `bind`.
Targets may be one object handle, a tuple of two to four handles, or an array
of one handle type. Group/array order matches the caller's order, even when it
differs from storage order. Duplicate mutable targets and missing sources are
rejected with a construction-time panic. Target borrowing uses safe disjoint
slice access; no `unsafe`, runtime borrow cells, or per-sample target allocation.
Sources may also be tuples, existing bound properties, or shared derived values.

`write` runs when its sources change, and again when the timeline or a binding
writes one of its targets, so it always has the last word on them. Bindings
that read a target run after it and see its writes in the same sample, unless
the `bind_mut` itself depends on them; those read the object as it was before.
`bind_mut`s sharing a target run in the order they were added. Set fields from
the sampled inputs rather than incrementing previous values, so seeking gives
the same result; for state carried over time, use `scene.simulate`. Side
effects inside `write` are not made deterministic by Rust's type system.

The callback incurs a stored function call plus source reads/object selection
and the math it contains; this is a thin native API, not a claim of zero cost.
For expensive work, cache explicitly or use the separate derived-value API.
The Bézier example now uses computed inputs and source-aware builders, with
no `bind_mut`. `Path::quadratic` and `set_quadratic` use exact
quadratic segments, retaining the normal `start`/`end` reveal properties.

## Springs

Any interpolated property or signal supports `.to(value).spring(settings)`,
including colours (channels overshoot briefly and rendering saturates them).
Relative helpers also support `shift(dx, dy).spring(settings)`. A spring sets
its own timing, replacing the scene's tween defaults; combining it with
`.over`/`.ease` panics at that call. Discrete properties (text content,
caps/joins) cannot spring, and `compile` reports it. These changes run through
core spring actions. Import `Spring` from this crate or its prelude. There are
no spring-specific renderer changes.
See [spring options, normalized rest units and limits](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/springs.md).
