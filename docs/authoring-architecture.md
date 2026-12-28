# Native authoring architecture and direction

This note records the current native authoring work as of 2026-11-14. It is a
handoff for contributors and coding agents, not a commitment to implement every
future feature below. Update it alongside architectural changes.

The [authoring refactor proposal](authoring-refactor.md) tracks planned
changes to shared properties, third-party extensions and animation timing.

## Goal and scope

The immediate goal is readable Rust animation code: explicitly create objects,
compose reusable helpers and procedural math, describe changes, then preview
with Vello/Winit. Motion Canvas and Manim are API references, not requirements
to copy JavaScript/Python semantics into Rust.

MotionGfx remains the timeline foundation because it already provides relative
actions, sequencing/parallel/stagger ordering, interpolation, and arbitrary-time
sampling. Cleaner authoring should remove repeated plumbing while retaining
those capabilities. An example reduced to `new_explainer().progress.to(1)` does
not demonstrate a general authoring API.

Longer-term interests include richer text/code animation, interactive effects,
an editor, and potentially scripting with hot reload. The present focus is the
native Rust authoring API. There is no decision to replace it with a scripting
engine, build a complete editor, or introduce ECS.

## Current crate responsibilities

Charts follow the same component model. `canvas::LineChart` assembles public
plot/axis tools into ordinary groups, paths and text and returns typed handles.
Its reveal cutoff and view domains are regular animation properties; contextual
zoom lowers to the existing timeline, with positive-height fitting prepared at
bake time. `ChartView` can be registered independently for custom visualisations.
Following is another prepared view transition, timed together with the ordinary
reveal property. It uses two core actions independent of sample count and
hands control to later domain or zoom actions without permanent bindings.
Series sampling and prefix-maximum queries remain in scenery_chart.
Domains use standard Rust ranges. Upper-envelope and fitting calculations stay
in `scenery_chart`. Fallible target preparation collects diagnostics through the
existing compilation cache during baking, before sampling or planning begins.
Legend metadata and ordinary legend components are public so
project-specific helpers need no crate-private chart access.

Axis planning queries the prepared binding graph for constant computed sources;
that query and its temporary flags exist only during compilation. Constant
scales plan once. Axes use an ordinary cached computed fade clock whose output
is stable between fades, so held scales do not wake tick updates. Clocks with
no transitions are removed from the time-wakeup list. A private index of baked
tick lifetimes maintains the candidate set in either seek direction, without
changing core timeline evaluation. This does not add general scene-visibility
culling to bindings. See [measurements](chart-retained-performance.md).

| Crate | Responsibility and boundary |
| --- | --- |
| [`motiongfx`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx/README.md) | Typed actions, timelines, ordering, baking and sampling; independent of graphics/windowing. |
| [`motiongfx_interp`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx_interp/README.md) | Interpolation support. |
| [`scenery_motiongfx`](../crates/scenery_motiongfx/README.md) | Shared `Scene<M>`/`CompiledScene<M>` lifecycle, registration/property preparation, sequences, signals/computations and native binding/update execution. Optional timeline audio adapters; no window dependency. Its `canvas` module is the 2D model: builders, typed handles, styles and field targets for `scenery_2d`'s objects, a painter and `PaintedScene`. |
| [`scenery_expr`](../crates/scenery_expr/README.md) | Expressions over inputs named by ID, and the programs they compile to. No Scenery dependency. `scenery_motiongfx`'s feature `expr` connects signals and properties to them. |
| [`scenery_script`](../crates/scenery_script/README.md), [`scenery_script_rhai`](../crates/scenery_script_rhai/README.md) | Scenes written as scripts. The first lists every function for any language and keeps a script's scene and signals; the second converts Rhai's values, operators, closures and errors. See [scripting.md](scripting.md). |
| [`peniko_motiongfx`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/peniko_motiongfx/README.md) | Geometry/color interpolation and path-related integration; not a window host or complete scene renderer. |
| [`scenery_text`](../crates/scenery_text/README.md) | Shared Parley font/layout contexts, registered and system fonts, positioned glyphs, UTF-8 cluster ranges and layout bounds; no scene/window/GPU. |
| [`scenery_2d`](../crates/scenery_2d/README.md) | Standalone typed world, node hierarchy, change tracking, shapes and Text with selections. `World::update` owns text layout; its font context is allocated lazily. Its Painter borrows the world and writes any render sink. The examples author it through `scenery_motiongfx::canvas`. See [scenery-2d.md](scenery-2d.md). |
| [`scenery_audio`](../crates/scenery_audio/README.md) | Independent sound resources, direct-trigger controller, voices, mixer, neutral timed scores, the clock-driven `Player` and CPAL output. No MotionGfx dependency. `scenery_motiongfx::audio` adds sound animations and compiled-scene scores. |
| [`scenery_render`](../crates/scenery_render/README.md) | The `Sink` a frame is painted into and the `DisplayList` that records one (one vector per primitive kind, side tables). Backends are the `scenery_render_*` crates: `_vello` records into a `vello::Scene`, `_vello_cpu` draws on the CPU, `_wgpu` draws instanced (in progress). Also the `Movie` a player shows (duration, background, update to a time, paint) and the `View` that fits a canvas to pixels. Among the crates under `crates/`, only `scenery_motiongfx` depends on MotionGfx. The root `scenery` facade combines authoring and preview. `scenery_2d`'s `Painter` paints a world into any sink, and `canvas::PaintedScene` is a compiled scene as a `Movie`. See [render.md](render.md). |
| [`scenery_player`](../crates/scenery_player/README.md) | Plays any `scenery_render::Movie`: playback clock, play/pause and scrubbing controls, sound and capture to PNG, as an app on `scenery_ui_winit`. `NextMovie` replaces the movie while its window is open. With feature `audio`, `Window::audio(score)` plays a `scenery_audio::Score` from the clock. No MotionGfx dependency. |
| [`scenery_present`](../crates/scenery_present/README.md) | Shows display lists in any window with `raw-window-handle`'s handles, with any backend: surfaces, the GPU device and pipeline cache, or a CPU pixel buffer. |
| [`scenery_ui`](../crates/scenery_ui/README.md) | A retained UI framework: nodes, CSS styles, layout, input and signals, painted into any sink. Opens no window. See [scenery-ui.md](scenery-ui.md). |
| [`scenery_ui_winit`](../crates/scenery_ui_winit/README.md) | Opens a winit window on a `scenery_ui` interface: event loop, resize/DPI handling, pacing, cursors, input. |
| [`motiongfx_scene`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx_scene/README.md) | Serializable scene/timeline documents, named registries and compilation into core actions. Distinct from live `scenery_motiongfx::Scene<M>`; not currently a dependency of native authoring. |
| [`bevy_motiongfx`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/bevy_motiongfx/README.md) | Separate Bevy integration, a member of the fork's workspace (with `bevy_examples`) but built only when a change touches it. The Vello/Winit authoring path does not require Bevy. |
| [`velyst_motiongfx`](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/velyst_motiongfx/README.md) | Existing Bevy/Velyst/Typst integration, excluded from the fork's workspace pending dependency compatibility. Not yet the text implementation for this Vello host. |

The shared-scene/model/renderer separation is implemented. See
[backend-separation.md](backend-separation.md) for its contracts, validation and
remaining integration limits. There is no separate signals or language-binding
crate; further splits should have concrete responsibilities.

Implementation entry points:

Animated chart axes use a private post-bake compile pass to sample their
scale sources through the existing timeline and bindings, then create
retained tick nodes and label layouts. Playback projects those nodes
through the current scales and applies planned presence; it never creates
tick objects. `prepare_with` remains the earlier pre-timeline setup hook.
See [charts.md](charts.md) for the policy and source comparison.

- [Standalone source descriptions](../crates/scenery_motiongfx/src/source.rs),
  [signals and storage](../crates/scenery_motiongfx/src/signals.rs), and
  [prepared dependency evaluation](../crates/scenery_motiongfx/src/bindings.rs).
- [Generic descriptors](../crates/scenery_motiongfx/src/object.rs),
  [2D builders](../crates/scenery_motiongfx/src/canvas/object.rs),
  [reactive input registration](../crates/scenery_motiongfx/src/input.rs),
  [shared finalisation/sampling](../crates/scenery_motiongfx/src/scene.rs), and
  [painting](../crates/scenery_2d/src/paint/mod.rs) into a
  [sink](../crates/scenery_render/src/sink.rs).
- The [player](../crates/scenery_player/src/lib.rs) and the [window
  host](../crates/scenery_ui_winit/src/lib.rs) it runs on.

## Shared model boundary

Authoring owns `Scene<M>`, `CompiledScene<M>`, and `World<M>`. World wraps an
application-selected model with signal storage and sampled time. Model crates
implement `WorldObject<ModelId, M>` for each object type, using their own IDs;
one blanket impl turns that into core's `SubjectSource` for `World<M>`.
2D handles are one generic type, `Handle<T>` (typed by the object, not a
type-state). Capability traits (`Transformable`, `Fillable`, `Strokable`,
`Fadable`) are implemented by object types, and bounded inherent impls such
as `impl<T: Transformable> Handle<T>` give every matching handle its methods,
so concrete code needs no trait imports and no getter exists twice. The
traits require `WorldObject<T::Id, Canvas>`, so a function over
`Handle<T>` with `T: Transformable` can call `.to(..)` on its fields without
its own `where World<M>: SubjectSource<..>` clause; generic code for a
composite model `M` adds `T: WorldObject<T::Id, M>`.
Shared code never enumerates graphics/3D types or invokes a renderer.

The 2D convenience aliases specialise that lifecycle to `Canvas`. Local
`Object<T, M>` and `Input<T, M>` wrappers add inherent builders and geometry
conversions over generic `ObjectDefinition` / `Input` preparation in authoring.
They satisfy Rust's inherent-implementation/orphan rules while keeping one
preparation implementation. Detached builders may need an explicit
`Object<Circle>` type when no scene provides inference.

`Model2d` exposes a contained Canvas store in composite models. Ordinary
2D objects and another model can share signals, computed relationships and one
core schedule. This is tested with actual 2D objects plus a small second model.
There is no 3D renderer or automatic Bevy adapter. Custom mixed callback targets
still require a safe model adapter; provided 2D array/tuple borrowing targets
Canvas. No ECS or general dynamic world registry is introduced.

There are no 2D extension traits on `Scene`/`CompiledScene`. Sampled state
is read with the shared `compiled.get(handle)`, typed by the authoring
`ObjectHandle` trait that 2D handles implement. The camera is an ordinary
node (`scene.add(Camera::new())`), and can have a parent and children.
Several cameras can coexist; the first added is active until
`World::set_camera` selects another.

The background is a model setting, not an object: the colour a renderer clears
with. Authoring's `Background` trait lets a model name its colour type (and
how to blend it); `Canvas` uses Peniko's. Scenes whose model implements it get
`scene.set_background(..)` (fixed, signal or computed; the last call wins; the
result animates with `.to(..)`) and `compiled.background()` as ordinary
methods, so authoring stays free of graphics types.

## Construction, sampling, rendering

1. Constructors such as `Rectangle::new` return `Object<T>` descriptions.
   Fixed styles/defaults are initial state. Reactive setters retain typed inputs.
   Adding endpoint shapes produces a typed `LineWithTips` construction wrapper.
   Its handle exposes ordinary line properties and the concrete shape handles.
2. Built-in field targets use `Target<I, F>` and zero-sized field markers.
   A target stores its object ID; field accessors/interpolation are supplied by
   the marker type when expanded into the general `Property` representation.
   Object handles themselves now store just one ID; getter methods construct
   individual targets on demand. Rectangle/Circle/Text/Line/Path/Triangle/Chevron
   handles measure 8 bytes on 64-bit targets, replacing the prior property bundles
   (104/88/136 bytes for Rectangle/Circle/Text). Camera handles use the same
   node ID representation. No extra target fields or pointer allocations are retained in
   handles. Actions, bindings and springs use existing preparation/playback;
   generic runtime paths keep Property. This is a storage reduction, not a
   measured frame-time/build-time improvement. Index/scene safety rules remain.
   Local handles implement `PropertyHandle` and can use `properties!` to
   generate named markers and concrete target getters. The macro expands
   into the same `Field` contract as handwritten markers.
   Canvas declarations live beside their owning objects (`circle.rs`, `line.rs`,
   `text.rs`, etc.). The private canvas `properties!` adapter in `fields.rs`
   shares descriptor generation with the public `properties!` macro. Each marker defines a canonical path and associated
   state, value and behaviour. Smooth fields select a MotionGfx marker through
   `DefaultInterpolation`. Discrete fields switch at the end of the change.
   Marker types describe field identity, not typestate transitions. `PhantomData`
   stores no marker value or object reference; actual object IDs still take space.
   `scene.add(description)` stores the object once, registers driven fields,
   and returns typed handles. For example, `square.position_x()` is a property
   target, not the current numeric x value. `Scene` is an object collection and
   construction context, not the renderer, window, or timeline itself.
   `component(root, |scene, root| ..)` describes reusable construction under
   an explicit root. Its closure receives a borrowing `ComponentScene`;
   `add` inserts under the root and `add_to` chooses another parent.
   Placement setters on the description delegate to the root's ordinary
   setters through default methods on `Component`. Implementations declare
   their `Root` node kind and provide one owned `map_root` hook; the hook
   preserves the remaining description without cloning its root.
   Insertion returns the closure's output, such as a struct of
   handles. No extra group, timeline or per-frame component evaluator is
   created.
3. `scene.compile(animations)` lowers a list of `Animation` values into one
   core timeline, validates native relationships, bakes action targets, and
   initialises sampled state. `try_compile` returns construction errors
   instead of panicking. Animations are values, so reusable functions and
   components return them; there is no merge API for compiled scenes yet.
   See [the authoring redesign](authoring-redesign.md) for the representation.
4. Sampling applies the core timeline, then evaluates the bindings whose
   inputs may have changed, in the prepared dependency order.
5. The host shows a `scenery_render::Movie`. For MotionGfx scenes that is
   `scenery_motiongfx::canvas::PaintedScene`, whose `Painter` updates the
   sampled world and paints it into a `scenery_render` sink; the Vello recorder writes them as
   scene commands. The painter's caches initialize lazily on first painting and
   remain outside sampled/baked subject state.
   Geometry/text caches can reuse prepared data, but this is not automatic
   retained-layer rendering or partial-screen invalidation.

Timeline baking resolves relative targets and action data. It does **not** bake
every frame of arbitrary Rust procedural code. For seekable effects, calculate
state from sampled inputs/time. A simulation that accumulates `dt` needs its own
reset/replay/checkpoint strategy; neither callbacks nor signals supply that.

Object construction retains fixed/signal/computed builder setters. Typed getters
such as `position()`, `position_x()`, `radius()` and `fill()` return targets, not
sampled values. `.to(point)` accepts a typed Point (or tuple conversion);
`.to_xy(x, y)` is coordinate convenience. Relative helpers `shift`, `scale_by`
and `rotate` describe changes using action-start values. `fill_to` animates;
`set_fill` and `set_content` are immediate scheduled replacements. There is no
`.instant()` API. Generic `.set(value)` is still available on targets.
A shared `.spring(settings)` modifier works for absolute, relative, signal and
selection changes. Explicit tween timing/easing conflict with spring timing;
mixing them panics at the call site, without adding playback checks.
Per-property spring helpers and explicit field-selector closures are unnecessary.

## Preview startup

See [Scenery's architecture](architecture.md#preview-startup).

## Signals and computed values: current contract

```rust
let progress = signal(0.0);
let radius = signal(80.0);
let position = computed!((progress, radius) => {
    let angle = progress * std::f64::consts::TAU;
    return (radius * angle.cos(), radius * angle.sin());
});
scene.add(Circle::new(&radius).position(&position));
scene.add(Circle::new(radius.map(|r| r * 0.1)).position(&position));
```

- `signal(initial)` and `Signal::new(initial)` describe writable timeline state.
- `computed(inputs, calculation)` and `Computed::new(...)` describe read-only
  calculations. `.map(...)` is the single-source form and also works on typed
  object properties. Computed values are not directly animatable; animate inputs.
- `computed!((a, b) => expression)` expands to
  `computed((&a, &b), move |(a, b)| expression)`. It always generates `move`.
  Blocks with explicit `return` also work. Listed inputs become sampled values;
  other variables are ordinary captures. Dependencies are not inferred from reads.
- Descriptions are standalone so helpers can build reactive objects without
  `&mut Scene`, including inline inside `scene.add(...)`.
- Descriptions use shared ownership, not `Copy` scene-local IDs. Borrowing into
  a retaining builder clones a shared handle; moving transfers that handle.
  Neither duplicates the calculation. This is setup work, not a per-frame clone.
- Registration prepares dense scene-local signal slots and computed indices.
  A shared computed description registers once per scene; standalone dependencies
  remain alive even if the original local handles are dropped. Independent scenes
  have independent sampled values/caches. Captured interior-mutable state inside
  user closures can still be shared; calculations should be pure.
- Descriptions used only by timeline actions are registered too. Unused standalone
  computed descriptions do not evaluate.

This replaced the older scene-owned `scene.signal`/`scene.computed` API. The old
small `Copy` IDs were cheaper to construct/reuse. The new representation adds
description allocations, reference-count operations and registration maps for
composability. Playback uses prepared sources, not description traversal. Compile
time, binary size and timing differences have not been benchmarked.

### Evaluation and rendering are separate

Each binding, `computed` value and `bind_mut` declares what it reads. When the
plan is prepared, it records which timeline sequences each node reads (grouped
by subject and source type, so this is one lookup per sequence, not a scan of
every pair), which nodes read the sample time (`scene.time()` and
simulations), and which nodes read each other. On each sample it marks the
nodes reading a sequence the timeline just wrote (`Timeline::queued_keys`, the
same set it sampled, including seeks and track changes), plus the time readers
if the time moved, and walks the prepared order running only marked nodes. A
marked node first compares its input with the last one and skips if it is the
same. A `computed` value that recalculates also compares its result with the
cached one, as Leptos's memos do, so a rounded, clamped or thresholded value
that comes out the same wakes nothing downstream. Only a node whose output may
have changed marks the nodes reading it. A `bind_mut` is marked one of two
ways: by its source, when it compares its input like any node, or by something
else writing one of its targets, when it writes again regardless to keep the
last word. The first sample after preparing runs everything.

So an idle binding costs nothing per sample, and an animating one costs the
timeline write plus its closure and write. What remains per sample is a lookup
for each written sequence of a watched subject type, a check of the time, and a
pass over the order's marks. This is declared-dependency tracking, not
automatic subscriptions, lazy demand-driven evaluation, or a general effects
system. Only the thin timeline conveniences lower away to ordinary MotionGfx
actions; do not call the signal system zero-cost. Large inputs can make
cloning/comparison expensive.

The timeline also skips a sequence while the playhead stays inside a gap
between two of its clips: the value written on entering the gap still holds,
so nothing is written and nothing reading it is marked. Without that, every
sequence whose clips span the current time was rewritten each sample, so
"written" meant little for signals animated in many short bursts.

Measured on the sorting example (64 bars, each fill a `computed!` of two
signals animated in short flashes), sampling the whole scene at 60 fps, release
build, best of 5: 35.4–35.9 µs per frame with the old evaluator, 37.8–38.6 µs
with change tracking alone (every signal sequence was still rewritten), and
6.6–6.7 µs with gaps skipped too (18.0 µs before the fills used signals at
all). The 2D authoring benchmark's playback, A/B against the same code without
these changes and run four times, moved between −6% and +7% per case, within
this machine's noise.

Comparing `computed` results and `bind_mut` inputs, measured pinned to the
performance cores in one session: a stepped `computed` (`floor(t * 10)`)
feeding 1,000 `bind_mut`s went from 7.6–7.8 µs to 0.53 µs per frame, and the
sorting example stayed at 6.7–7.0 µs. The authoring bench's playback, whose
bound circles follow a smoothly changing value so nothing is skipped and each
recalculation pays one extra comparison, moved 0% to +3%.

For a circle driven by a position signal, the binding checks that input and
updates stored position only on change. Rendering subsequently reads the stored
circle and emits drawing commands whenever the host renders a frame. Skipping
a calculation does not omit that circle from the picture.

## Which API to use

Reusable appearance settings use typed partial styles. `TextStyle` currently
contains optional typed inputs for font family/size/weight/style, spacing, wrapping, alignment, fill and opacity;
content/transforms/parent attachment remain object-specific. `Object::style`
accepts a compatible `ApplyStyle<T>` implementation and applies only configured
fields through the existing object setters. Later styles/setters win, including
replacing obsolete source wiring. Style/object setters are generated from the
same property declaration. Styles are construction-time presets, not scene
objects or retained CSS rules, and add no style-resolution pass in playback.
Signals/computed inputs retain their normal sharing/evaluation semantics.
Changing a preset afterward does not update existing objects; animate shared
inputs for coordinated changes. Only `TextStyle` is implemented so far; add
other concrete style families when needed, keeping unsupported properties off
their APIs. This does not introduce selectors, inheritance or a layout engine.

Targets for values that can be animated whole are nested: the whole value
is a target, and its parts are targets on it. Box shadows follow this
(`card.shadow(0)` whole, `card.shadow(0).blur()` one value). Agreed as the
convention, not yet applied elsewhere: `mask().feather()`,
`clip().radius()`, `position().x()`, a line's `start().x()`,
`size().width()`. Single values stay flat (`stroke_color()`, `stroke_width()`,
`font_size()`), as do chart domains (`x_domain()`, `y_domain()`).

### One shared `Style` (agreed direction, not implemented)

`TextStyle` becomes one `Style`, CSS's rule: a flat set of any properties
(layout, size, transform, opacity, fill, stroke, shadows, text, later clips
and masks), each fixed or following a signal. It replaces the style
families above rather than adding one.

- **Storage and targets stay split by concern** (`layout()`, `shadow(i)`,
  `fill()`, `width()`), as browsers store computed style in structs by
  concern (box, position, font, background, border, effects). `Style` is
  authoring only: no node stores one, so it costs nothing per object.
- **Building:** `.style(&s)` applies the fields `s` sets, then later
  setters win: the style is the class, setters the inline style. A field
  the kind lacks panics at the caller's line (`#[track_caller]`) instead
  of failing to compile as `TextStyle` on a `Circle` does today.
- **Animating:** `card.style().to(&selected)`, `.set(..)` and `.from(..)`
  expand into an `all` of each set field's own change, so each keeps its
  declared behaviour (`new` fields interpolate, `discrete` ones switch, the
  layout's fields blend boxes as one layout change). Timing, `.back()` and
  `.interrupt()` apply as to any group. `card.style()` can't be read or
  followed whole; its parts can.
- **A style is a set of values, not class membership.** `.to(&selected)`
  changes only the fields `selected` sets; nothing records which style a
  node "has", so there is no cascade, and a field `selected` doesn't set is
  left alone rather than reverting as a CSS class swap would. Go back with
  `.back()`, or `.to(&normal)` where `normal` sets the same fields.
- **Size and position are fields** (`width`, `height`, `position`,
  `rotation`, `scale`, `opacity`), as CSS has `width`, `height` and
  `transform`. Constructors keep their required geometry
  (`Rectangle::new(w, h)`, `Circle::new(r)`) as shorthand for those fields;
  content (a text's string) isn't style.
- **Names must mean one thing across kinds** before this lands: a
  `Circle`'s `radius` is its size, a `Rectangle`'s is its corners, so the
  rectangle's becomes `corner_radius` (CSS's `border-radius`). Lists keep
  their length (`.to` between shadow lists of different lengths panics, as
  indexing past a list does).

Line tips reuse ordinary circle/triangle/chevron descriptions. `scene.add(line)`
registers the tips automatically in shared shape pools, without independent
draw entries. The line renders them at its endpoints, handles orientation and
shaft trimming, and multiplies their opacity by its own. Typed `LineTipHandle`
exposes shape-specific properties (`radius` versus `angle`/`size`) without
runtime variant checks in authoring code. Standalone and attached shapes use
the same definitions/renderers. No ECS or general hierarchy is introduced.
Vello circle and wedge renderers expose internal painting entry points
with explicit parent transform and inherited opacity. Standalone calls pass
opacity `1.0`; endpoint attachments pass the line opacity. Each renderer
multiplies its own opacity exactly once. Triangle also receives its cached
geometry; the shared wedge painting implementation avoids duplicating triangle/chevron
fill/stroke logic. No default-opacity wrappers or general render-context
framework are needed for these arguments.
See [line tips](../crates/scenery_2d/src/kinds/line.rs) for geometry,
short-line fitting and current attachment limitations.

Rectangles have an `anchor`: the point their position marks and they rotate
and scale about, as a fraction of their half-size (y up), centre by default.
It combines placement and pivot, as Motion Canvas's `offset`, After Effects'
anchor point and Unity's `pivot` do, because the common case (a bar growing
from its baseline) needs both. Fractions rather than canvas units keep an edge
anchor on that edge while the size animates. It is an ordinary animatable,
signal-capable field; changing it with the position fixed moves the rectangle,
and no helper compensates because the size and rotation it would need are
only known when sampling. `Rectangle::local_rect` owns the anchored geometry so
renderers only draw it, and children added with `add_to` hang off the anchor point.
It is on rectangles only: lines and paths have no box to take fractions of, so
it is not part of `Transform`. Pivoting about an outside point uses a parent.

Lines, paths and chevrons expose `line_cap` (`Cap`). These shapes,
triangles and rectangles expose `line_join` (`Join`). Both are properties with round defaults, reactive inputs and discrete timeline changes.
These configure Kurbo stroke styles; they do not round filled geometry.
Triangle `.radius(...)` rounds its actual filled/stroked boundary, independently
of stroke joins. Open chevrons round their stroke with caps/joins and have no
geometry radius. Keep that distinction when extending shapes.
Full circles expose neither cap nor join settings: their outline is closed and
smooth. Stroke paint and optional cap/join builder code are shared separately.
Future arc/dash features can opt into applicable controls without adding unused
state now. Triangle already has filled, closed polygon geometry; it is not
implemented as a thick chevron stroke. Both retain common vertex/style/
registration code, while [wedge.rs](../crates/scenery_2d/src/geometry/wedge.rs)
builds circular fillets in a closed path for Triangle only. Effective radius is
clamped to the inradius, leaving the requested typed property unchanged.
The nominal apex anchor is preserved: rounding clips back the visible point.
Per-triangle geometry caches in the Vello `Renderer` sit outside cloned/sampled Triangle
state and rebuild on size/angle/radius changes during rendering. Tip trimming
uses the cached curved boundary. No per-frame heap path allocation is needed;
ordinary cache checks, bounds/transforms, and Vello recording still take work.

- Use ordinary timeline properties for authored changes: `.to`, `.offset`,
  `.multiply`, `.set`, `.to_with` and `.from` (written once, in the sealed
  `Animate` trait every animatable value implements by building its own
  step), `.over`, `.ease`, `.spring`, combined with
  `chain`, `all`, `any`, `flow`, `wait` and `marker`. Constructing an animation alone
  does not schedule it (it is `must_use`); passing it to `scene.compile` does.
- `flow(interval, [..])` starts children `interval` apart and delegates to core
  `ord_flow`, reserving the latest child end. Children can be changes or nested
  groups, built from any iterator.
- Use reactive builder inputs for relationships between objects/values. Share
  common calculations through computed descriptions instead of repeating work.
- `scene.bind` is advanced explicit wiring after object creation. Builder inputs
  normally register equivalent relationships automatically.
- `scene.bind_mut` is `bind` with mutable access to whole objects, for
  changing several objects from one calculation or one object in place (such
  as rewriting a path's geometry). It runs when its source changes or
  something else writes one of its targets, so it has the last word on them,
  and bindings reading its targets run after it. Keep it for those cases, not
  as the default for every animated property.
- What a value depends on decides the API: authored time is the timeline;
  other values right now are signals, computed values, builder inputs, `bind`
  and `bind_mut`; its own past is `simulate`. One-off happenings such as sounds
  are timeline `event`s that hosts act on during playback; nothing runs side
  effects while sampling, which also happens for seeks, tests and exports.
- `scene.simulate` / `simulate_with` are sources that advance in fixed steps
  from their previous state (collisions, forces, feedback). They run once at
  `compile` and are looked up by time, so seeking stays exact. See
  [simulations.md](simulations.md); deterministic particles are planned in
  [particles.md](particles.md).
- The callback `Sequence` API and its `animate!` macro were removed once every
  example and test used `scene.compile`; `computed!` remains.

Rust checks source/output/property types. Preparation checks binding cycles,
missing properties, overlapping binding writers and timeline writes to bound
fields. A `bind_mut` may share objects with bindings and other `bind_mut`s,
which it then writes after; because it writes whole objects, a binding that it
depends on reads its targets as they were before it wrote, instead of forming a
cycle.
Ordinary graphics handles do not enforce scene identity; mixing handles between
scenes is unsupported and may alias a valid local ID. Purity, numerical validity,
and simulation determinism are not guaranteed by the type system.

## Analytical springs

Springs are core actions, with analytical response maths in motiongfx_interp
and thin property/signal `.to(value).spring(settings)` descriptions in authoring. Physical
(stiffness) and timed (duration) settings are distinct types sharing a bounce, with
presets modelled on SwiftUI's. Neither spring change exposes over/ease.
They start at rest, use finite normalized settling tolerances, and reconstruct
from absolute elapsed time. The public SpringCurve sampler also drives graphs.
See [spring contracts](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/springs.md) for exact units, defaults, validation and examples.
Timed mode calibrates frequency to fit conservative rest envelopes within an
exact requested duration; the existing sampler and timeline need no new mode.

Springs reserve their full settling duration (the exact requested time for timed
mode) using existing track ordering. `prepare()?.duration()` gives that reserved time
(fallible, since it prepares the curve); `TimedSpring::duration()` is the
infallible exact value, letting non-springable siblings such as colors tween in
step via `.over(spring.duration())`. Authoring springs any interpolated
property; only discrete properties are refused, when compiling.
There is no spring-specific overlap policy.
Track compilation is unchanged; authoring turns the clips core would drop for
overlapping a later write into `compile` errors with both lines.
Invalid spring settings are reported by Scene::try_compile as
CompileError::Animation, with the animation's file and line.

Rest delta/speed are normalized (0.001 and 0.01/s), deliberately independent of
start-to-target distance so existing ordering can schedule before target baking.
They are not Motion-style absolute pixel/property-unit thresholds. Preparation
uses a conservative energy bound for physical settlement, and analytical
tail envelopes for timed calibration. There is no initial velocity,
live settings change, or interruption support.
Future takeovers must preserve the earlier clip until takeover and seed the next
motion from its sampled position/velocity without changing the original time scale.
The spring_curves example plays the three presets side by side with ordinary
`.to(...).spring(...)` actions, with a shared time axis, settings and settling
readouts, and response markers synchronized with the balls.

## Reference examples and current limits

See the [example guide](../examples/scenery_examples/README.md) for commands.
Useful comparison cases:

- `moving_square`: direct native property changes.
- `insertion_sort`: ordinary Rust procedural construction/sorting builds a
  timeline, anchored labels follow bars, and one `all([..])` per pass moves
  them together.
- `commit_graph`: a reusable `Commit` component whose methods return
  animations, parallel pulses and a `flow` stagger.
- `sine_unit_circle`: fixed trace geometry revealed by a shared progress signal.
  `.map`/`computed!` positions feed object builders directly, reconstructing the
  orbit/connector on seeks without explicit `scene.bind` calls.
- `bezier_explainer`: standalone signals, shared computed points, exact dynamic
  quadratic geometry, reusable grid construction, and timed chapter changes.
- `radius_area`: inline `.map` inputs and computed text/geometry from one signal.
- `lissajous`: precomputed procedural paths, per-curve range signals, reactive
  reference dots and nested diagonal timing on one timeline. Nested `flow`
  groups delegate to core `ord_flow`, alongside `all` (`ord_all`) and `chain`
  (`ord_chain`), without manual delay calculations. A `marker("loop")` after
  the intro configures `LoopFrom`; no separate timeline
  or custom renderer is used for either chapter. It uses standard canvas fitting
  on resize. Headless seek/timing regressions are in the example support folder.
- `camera_zoom`: camera transforms without changing the underlying objects.

Native `Text` now uses Parley shaping and Vello glyph runs. The independent
`scenery_text` crate retains source/cluster mappings and advance/line bounds;
`scenery_2d` owns text and selection state, and each text's layout; Vello owns
glyph rendering. Worlds start with the application's fonts
(`scenery_text::fonts`): those it registers, Fira Sans Regular with the
`fira-sans` feature, and the system's only if it calls
`fonts::use_system_fonts`. More can be registered for one with
`World::fonts_mut`.

Layout keys contain content and font/layout inputs plus font registration revision.
Paint, opacity and transforms do not reshape. Paint spans map contiguous glyph
ranges to selection IDs once per layout/selection-structure change; per-frame
paint reads do not redo glyph/source overlap matching. These associations are
independent of transforms and can survive future glyph geometry changes when
source identity is preserved. Glyph-correspondence changes must invalidate them.
Invalid numeric styles produce no glyphs. Static font faces do not offer continuous weight morphing; variable-font
coordinates are preserved when supplied by Parley. No benchmark is claimed.

The current cache keys are compared during rendering, not explicitly invalidated
by setters. Selection ranges are fixed in the public authoring API; their
per-render comparison is conservative, including for renderer reuse across
animations. This implementation remains unchanged for now. See
[text-caching.md](text-caching.md) for exactly what is checked, why shaping and
paint associations are cached, and what to revisit with future dynamic effects.

Typed literal/byte-range selections animate fill, opacity, position, scale and
rotation without independent draw nodes. `text.select("word")`, `select_nth` and
`select_range` return deferred descriptions. Only used selections register
while lowering actions. `TextSelectionHandle` implements `ResolveTarget<M>`
and each accessor returns `DeferredTarget<TextSelectionHandle, F>`.
The shared property step resolves the source, reports any error at the
animation site and lowers the change. Signals use the same step with
their existing registry so bindings and animations address the same slot.
Call `.with_letters()` or `.with_words()` on fixed text before insertion.
These replace the scene-taking handle methods. Insertion borrows the stored
string and returns the handle followed by boxed slices in request order.
Known ranges store byte offsets inline. Literal selectors share an `Arc<str>`
for the search string. Lowering
receives a CompileContext with model access, signal registration and
construction-only typed memoization. These registration maps drop before playback.
Missing/invalid queries report CompileError::Animation with query/source/call location
before baking or sampling. Equivalent resolved ranges reuse the same target;
distinct overlaps use writer order, later wins. Binding registration reserves
a range for a reader without claiming paint priority. Missing binding queries
propagate through nested sources and surface at try_compile.
Selection descriptions share one query allocation across their paint fields;
prepared actions retain only ordinary property IDs/accessors, not descriptors.
Selections use the initial fixed source snapshot, validate UTF-8 boundaries,
and expand to whole clusters. Changed source disables them; backward seeking to
the same source restores them. Selection fill inherits from a covering override
or the title until a writer supplies a colour. No automatic edit remapping,
text matching, write-in, code highlighting or Typst adapter
is implemented. These are future extensions, not reasons to add another timeline.
Legacy immediate 5x7 lettering remains for preview chrome and two low-level demos;
it is not an authored font mode. Full layout, 3D and a general effect stack remain
outside the current scope.

Shape morphing, animatable gradients/shadows/blur and
richer text/code transitions have been discussed as future capabilities. Their
designs are not locked in by this document. Keep graphics effects associated
with their owning object where appropriate, and preserve the core timeline
instead of introducing a separate scheduler without a demonstrated need.

## Sound events

Sounds are part of the animation, not a host setting; see
[audio.md](audio.md). Authoring has one generic leaf,
`event(payload, length)`, for things that aren't property changes. Markers
and events both lower to core **cues** (numbered points that core's
combinators shift exactly like clips), so authoring never recomputes
offsets. Core has no named markers; authoring maps each cue to its marker
name or event payload after compiling, and `compiled.events::<E>()` reads
events by payload type. `scenery_motiongfx::audio` makes the payloads (`note`,
`play`) and collects them with `score(&compiled)`; `scenery_audio` renders
offline and plays live from the host clock. Sampling ignores events, so seeking and
visual sampling are unchanged. Sound plays during forward playback only.

## Future options, not implemented commitments

### Interrupting animations across aliasing paths

`.interrupt()` cuts a running animation of the same property (implemented).
Cutting only the `x` of a running `position` animation, and springs that keep
their speed when cut, are designed in [interruption.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/interruption.md).

### More fine-grained updates and idle rendering

The current `signal`/`.map`/`computed!` authoring shape can be preserved while
improving evaluation internally. Profile first. Potential improvements:

1. Dirty propagation that skips unaffected nodes is implemented (see
   "Evaluation and rendering are separate"). Every write path participates:
   timeline sequences, the sample time, bindings and `bind_mut` targets.
2. Separate visual invalidation could let the host avoid unnecessary redraws
   during pauses/static holds. Resize, exposure, controls, camera, interaction
   and background changes still need appropriate redraws.
3. Renderer command/layer caching is another optimisation, separate from signal
   caching. Unchanged objects still have to appear in each resulting picture.

Large graphs and interactive/idle scenes may benefit most. Continuous animation
can change most inputs each frame; tracking adds bookkeeping and is not
automatically faster. No automatic effects/subscriptions or partial redraw
system is currently promised. Adding arbitrary side effects would also require
a lifecycle/seeking policy, not just another signal constructor.

### Large scenes

Batches of shapes, template streams for many events, an instanced shape
renderer, and the two core sampling and storage changes they rely on are
proposed in [large-scenes.md](large-scenes.md). Not implemented.

### Scripting, hot reload and documents

A Rhai script can describe a scene, covering circles, lines, text and signals
so far; see [scripting.md](scripting.md). `scenery::Window::run_file`, behind
`hot-reload`, shows a scene anew as its file is saved, in any language with a
function from text to `CompiledScene`; `run_live` takes scenes from anywhere.
Rust scenes still need a build.

- `scenery_motiongfx`'s feature `expr` lets an `Expr` drive a number, bool,
  point, colour or text property in place of a closure.
- `scenery_script` describes each function once, for every language.
- `scenery_script_rhai` is the only crate that knows about Rhai.

A script can execute loops/helpers once to construct a native timeline. That
does not make arbitrary script functions run as compiled Rust per frame. Native
per-sample procedural calculations would need representable operations/data,
code generation, or explicitly accepted script callbacks/interpreter costs.
Expressions are that data. They can't be saved yet.

Evaluate `motiongfx_scene`'s existing serialization, registries and compiler
before inventing a second document/timeline format. It does not currently store
the authoring closure graph, and is not required just to shorten native code.
Do not claim a future node editor, or hot reload of Rust code, is already
supported.

Native authoring/rendering separation leaves room for alternate hosts/backends.
A browser/Wasm host and language bindings still need implementation and testing;
the current Winit host is the native reference, not proof of browser parity.

## Keeping this record useful

Document API specifics in crate READMEs and source docs, with working examples.
Update this note when a boundary or decision changes. Label proposed features
as proposals and record actual limitations; avoid treating old conversational
sketches, unmeasured performance estimates, or this future-options section as
implemented functionality.

## Scenery migration status

Authoring foundations and audio extraction are implemented; see
[the migration record](scenery-integration.md). Scenery's world remains independent.
Public graphics handles/builders, `scenery_winit`, playback controls and the
editor are the next migration steps. Personal examples and the editor may
live in a separate application repository depending on the integration;
repository placement is not a dependency requirement. No repository was created.

## Display equation edits

The optional canvas `Math` marker shares the engine's `Text` storage and
selection targets. Only plain text requests the Parley font system.
MathRax prepares the initial equation at construction. Each edit lowers to
a fallible change on the equation field. MotionGfx baking resolves the
previous destination, typesets the next expression and pairs primitives.
An instantaneous set retains the new layout and selection identities.
Animated edits allocate one presentation slot per use while lowering.
The preset builds ordinary property tracks for reflow, outgoing and incoming
terms and optional movement towards the incoming group. The equation track
spans the resulting fragment, including any waits. Its active plan chooses
the slot for that edit. Seeking samples the tracks directly. A whole-edit
return uses the previous snapshot and a single return progress value.
The painter interpolates
glyph origins and rule bounds and composes selection transforms around
their current ink centres. See [the tracker](text-animation.md) for limits.
