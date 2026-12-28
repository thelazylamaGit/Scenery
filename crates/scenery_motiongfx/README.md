# Scenery MotionGfx

MotionGfx authoring, signals and compiled-scene audio integration, over any
object model. The `canvas` module is the 2D model: circles, rectangles, text
and the rest as nodes of a `scenery_2d` world, with a painter and
`PaintedScene`. See [the integration](../../docs/scenery-integration.md).

With feature `expr`, a property can follow an expression in place of a
closure, for calculations that come from a script or file; see the `expr`
module and [scripting](../../docs/scripting.md).

Node builders accept `.stroke(color, width)` or separate `.stroke_color(color)`
and `.stroke_width(width)` inputs. Animate or bind these independently via
`handle.stroke_color()` and `handle.stroke_width()`. Colour preserves width.

`canvas::Plot` maps data through `scenery_chart` scales, builds lines and
areas with its curves, and clips the data to the plot. `Axis` draws each
`Side` as separate axis, tick and grid paths and a vector of text labels,
so each part can be styled and added under a group. Import scales and
`Curve` from `scenery_chart`. The existing `Axes` keeps its function
plotting and explicit tick spacing API.

`Plot::follow(&source)` follows computed plots and rebuilds line/area
geometry through `bind_mut`, using the series' visible window. An axis's
`.follow(&scale)` produces an `AnimatedAxis` that can be added directly.
Compilation samples the existing baked timeline to discover tick keys and
their lifetimes; a dependency-proven constant scale needs only one sample.
Playback changes retained nodes' positions and opacity only when their inputs
change or a planned fade is running. Static axes stop their clock; held axes
skip tick updates. A retained lifetime index visits candidate ticks and
deactivates departing ticks once, without scanning every retained tick.
The index reserves playback storage during compilation.
Labels keep their font size and strokes keep their width. `.look(..)` uses
a tick's presence, level and spacing to style it with `TickLook`; `.density`
can select spacing-based presence instead of timed density fades. Ticks
moving past the plot's edge show by position, not time: `.plot_edge(..)`
fades them over a band past the edge (`PlotEdge::Fade`, 16 canvas units by
default) or shows them through a window, the plot widened by half a tick
spacing and feathered along the axis (`PlotEdge::Window`), as a scrolling
price chart does,
so a view looks the same however it was reached. Ticks become inactive at
zero presence.
See [retained chart measurements](../../docs/chart-retained-performance.md).
Fixed `Plot` and
`Axis` parts retain their existing construction path.

`canvas::LineChart` composes these tools into a multi-series component. Pass
points directly for one line, a `LineSeries` with a name, stroke and optional
fill/gradient, or an array or `Vec` of series sharing its scales and view. `.size(..)`
sets the inner plot rectangle; labels extend outside it.

Each axis is a `ChartAxis`, holding everything about that axis: its scale
(`ChartAxis::linear()`, `log()`, `pow(..)`, `time()`), its range, and its ticks,
labels and grid. A range is either set with `.domain(..)`, fixed or bound to a
source, or automatic: the extent of all the data, widened to `.include(..)`
values, with `.padding(..)` beyond the data, and `.end_on_ticks()` to widen it
until both ends land on ticks (D3's `nice`). Styling set on the chart,
`.grid(color)` and `.labels(&style)`, applies to both axes unless an axis sets
its own; `.grid(None)` on an axis turns its lines off. Chart label styles are
fixed because their text is planned; legends accept ordinary reactive text
styles.

An axis's ticks are re-chosen as its view zooms, about 100 canvas units apart;
`.ticks(..)` changes that. `Ticks::spacing(110.0)` re-chooses them at another
spacing, `Ticks::fixed(110.0)` keeps the step the starting view takes at that
spacing, `Ticks::every(10.0)` (or `Interval::months(3)` on a time axis) keeps a
given step, and `Ticks::at([0.0, 50.0])` keeps given values. Kept ticks don't
fade as the view zooms, so a large zoom out crowds them; an axis that zooms far
wants spacing. `.end_on_ticks()` ends on kept ticks when an axis has them.

```rust
use motiongfx::prelude::ms;
use scenery_motiongfx::canvas::{ChartAxis, prelude::*};
let mut scene = Scene::new();
let chart = scene.add(
    LineChart::new([Point::new(0.0, 2.0), Point::new(100.0, 20.0)])
        .size((800.0, 400.0))
        .grid(Color::from_rgb8(40, 44, 56))
        .y(ChartAxis::linear().include(0.0).padding(0.1).end_on_ticks()),
);
let full = chart.full_range();
scene.compile([
    chart.reveal().set(full.start),
    chart.reveal().to(full.end).over(ms(1000)),
    chart.zoom().fit_y().to(40.0..60.0).over(ms(1000)),
]);
```

`reveal()` is the last drawn **data x coordinate**, not a percentage or a
scheduled action. `view().x_domain()` and `view().y_domain()` are the chart's
camera: read them, bind them, or animate them. An animation moves a domain as
a direct zoom, about the point both ends show at the same place with the scale
changing at a steady rate, so an edge they share stays still;
`.smooth()` animates one along a path that pulls back to show context (D3's
`interpolateZoom`). They also work as sources for custom marks and linked
views. `ChartView::new(..).register(&mut scene)` exposes the same view controls
without requiring a `LineChart` or creating nodes. Source-bound chart domains
cannot also be animated; the existing binding checks report competing writers.

`chart.zoom()` animates the x domain with the chart's data in mind. It is
direct by default; `.smooth()` pulls back mid-way, as D3's zoom does (curvature
√2, or `.curvature(rho)`), staying over the data unless `.unbounded()`. Y stays
where it is unless `.fit_y()`: then y heads for the range fitted to the data at
the zoom's end and stays above all the data in view on the way, so a zoom out
retraces the zoom in. `.fit_y_to(FitY::Arriving)` lets go of data on its way
out of view instead, so zooming in brings y down with x, cutting off the top
of that data as it leaves; `.fit_y_to(FitY::Target)` zooms y with x like a
camera, regardless of the data. A fitted
zoom to x with no data returns a target-preparation error from `try_compile`.
Each zoom starts from the view at its start in the timeline and works out its
path once while compiling, with `.to_with(..)`, `.from(..)`, `.set(..)`,
timing, springs and `.back()` as for any value.

Y covers all the data by default; `LineChart::fit_y()` fits the first view to
the data in it instead. Fitting uses the y axis's settings: a fitted range
starts where its automatic range over all the data would, and pads above the
highest value in view, so it moves only its top. Multiple series use their
shared upper envelope. This fits linear observations; curves that overshoot
may need extra room. Filled series require a baseline that maps to a finite y
coordinate (for example, a positive baseline on a logarithmic scale).

The `time` feature adds `ChartAxis::time()`, `scale::time()`,
`date("2007-01-01")` and `dates("2007-01-01", "2008-01-01")`. Calendar values
are UTC Unix milliseconds; numeric and calendar domains use the same view
properties and animations.

`chart.follow().to(end).over(duration).ease(curve)` reveals and follows a
series in one eased traversal, using the x domain at the action's start as
its window. The view stays still until the endpoint reaches either edge.
An optional `.anchor(0.5)` keeps it centred; `.anchor(0.8)` leaves space
ahead. Explicit anchors require the starting reveal and view to be aligned,
otherwise `try_compile` reports `ChartFollowError` instead of jumping.
Anchors are fractions of the plot width, including on nonlinear x scales.

Following holds y fixed unless the follow asks to `.fit_y()`, with the y
axis's settings. Its prepared running high covers all revealed series, holds
through dips and retracts when following backwards; it never rises for data
not yet drawn. A differing initial y domain blends into that fit over the
traversal. It fits linear observations; decorative spline overshoot may need
additional headroom.
Follow writes the ordinary reveal and whole-view properties through two
timeline actions, supports `.interrupt()` and `.back()`, and leaves subsequent
domain/zoom actions in control. Permanent bindings on those properties remain
competing writers. There is no group-clock change or per-observation clip list.

Markers and readouts remain ordinary objects. For example,
`chart.series[0].point_at(chart.reveal())` is a retained computed data point
that can drive a `Circle` position through `chart.plot()` and a quote's text.
It samples observations linearly and clamps to the data ends. It shares the
validated data and does not rescan or copy the series each frame.

`.legend(Legend::new())` generates rows from named series, binding sample colour
and width to their line handles. Explicit `Legend::entries(..)` replaces those
generated entries; legends can also be inserted independently. Labels, sample
cells, gaps and placement are configurable. Returned row, text and path handles
support ordinary animation. `LineSeriesHandle::legend` exposes initial metadata
for fully custom legends; names are display text, not series identity.

Chart components use the public `Insert`/`Component` mechanism and the existing
timeline. Custom components can reuse the plot source, scales, axes, metadata and
view handles without private hooks or a separate chart registry. See
[`nvidia_stock`](../../examples/scenery_examples/examples/nvidia_stock.rs).

`Grid::new(columns, rows)` draws a grid in a fixed `.frame(size)`, seen through
a view of its cells that zooms and pans as a chart's does:
`grid.zoom().to((0.0..64.0, 0.0..64.0))` focuses on the top-left 64 by 64 cells
without moving the frame, and `.smooth()` zooms are kept over the grid. Objects
added under the grid (`scene.add_to(grid, ..)`) are placed in cell units,
`grid.center(column, row)` being a cell's centre, so they follow the view, and
their strokes keep their widths (`Object::fixed_strokes`). `.lines(..)` takes a
`GridLines`: `every(cells)` (a line at every cell edge by default), `divided(cells,
parts)` with fainter lines between, `adaptive(spacing)` re-stepped by powers of
two as the view zooms, or `layered(spacing)` with fainter levels always showing.
`.border(color, width)` outlines the grid's edge; for a rounded or outlined
frame, add the grid under a group with a rounded clip. See
[`grid_zoom`](../../examples/scenery_examples/examples/grid_zoom.rs).

The `audio` feature provides `scenery_motiongfx::audio`: samples and instruments
whose `play`/`note` methods produce ordinary `Animation`s, and `score(&compiled)`,
which collects them for offline rendering or for `scenery_audio`'s clock-driven `Player`. `fundsp`, `rustysynth`,
`symphonia` and `cpal` forward Scenery's backend features and enable `audio`.
There are no default features. Direct triggering and device/mixer ownership
belong to [scenery_audio](../scenery_audio/README.md).

```rust
use motiongfx::prelude::ms;
use scenery_motiongfx::{Scene, chain, wait};
use scenery_motiongfx::audio::{Sample, score}; // feature: audio

let click = Sample::mono(48_000, vec![0.1; 480]);
let scene = Scene::<()>::new().compile([
    chain([wait(ms(100)), click.play()]),
]);
let samples = score(&scene).render(48_000);
```

See [architecture and direction](../../docs/authoring-architecture.md) for crate
boundaries, design rationale, limitations and future options.

Native, typed setup conveniences over existing MotionGfx. Animations are
values: build them anywhere, return them from functions, store, clone and
reuse them, then pass a list to `scene.compile(..)`, which lowers them to
ordinary core actions. Playback is plain core sampling; there is no separate
evaluator.

```rust,ignore
let mut animation = scene.compile([
    square.position_x().to(100.0).over(ms(300)),
    wait(ms(200)),
    all([
        square.rotate(0.4).over(ms(500)),
        chain([
            square.fill_to(ORANGE).over(ms(200)),
            square.scale_by(0.5).over(ms(300)),
        ]),
    ]),
    flow(ms(100), bars.iter().map(|bar| bar.shift_y(40.0))),
    marker("end"),
]);
```

## Animations

`Animation<M>` is one change, group, wait, marker or event (`M` is the scene's
model; `canvas` exports `Animation` with it filled in). The list passed
to `compile` runs in order, like `chain`.

- Changes come from properties, signals and object handles: `.to(value)`,
  `.set(value)` (instant), `.offset(delta)`, `.multiply(factor)` and
  `.to_with(|start| target)`, whose target is calculated from the value at
  the change's start. Relative targets are resolved once while baking, never
  per frame. They are the `Animate` trait's, shared by every animatable
  value and in the canvas prelude; generic code can take
  `impl Animate<M, Value = f64>`.
- `.from(start)` is an entrance: it animates from `start` to the value at
  the change's start. The property's first change in time also sets its
  value before it begins, so parts of a staggered entrance wait at their
  start: `flow(ms(40), letters.iter().map(|l| l.opacity().from(0.0)))`.
  Later ones jump to their start when they begin.
- Split fixed text at insertion with
  `let (title, letters, words) = scene.add(Text::new("Hi you").with_letters().with_words());`
  Request either split or both after styling. The boxed slices follow request
  order. Only animated selections register paint state. Bound content cannot
  be split because its initial value is unavailable at insertion.
- Moving or fading a selection preserves its inherited colour. A selection's
  first `.fill().to(...)` starts from the colour at that point in the scene.
  Seeking back before it restores inheritance. A `.from(...)` entrance
  holds its explicit starting colour as usual.
- Objects and text selections share `Transformable`: `position`, `scale`,
  `rotation` and `opacity`, and the moves built from them, `shift(x, y)`,
  `shift_x`, `shift_y`, `scale_by`, `rotate`, `fade_in()` and
  `fade_out()`. A helper written over it works for a circle or one letter:
  `all([letter.fade_in(), letter.shift_y(-40.0)]).over(ms(300))`.
- `chain([..])` runs children one after another; `all([..])` starts them
  together and lasts as long as the longest; `any([..])` starts them together
  and ends with the shortest (the rest keep running); `flow(interval, [..])` starts
  them `interval` apart. Groups accept any iterator, so
  `all(items.iter().map(|item| item.fade_in()))` builds one per item.
- `wait(duration)` pauses. Inside `all` it doesn't delay siblings; use
  `.delay(duration)` on an animation for that, or `.wait(duration)` to hold
  after it.
- `.back()` returns every property an animation changes to where it would
  have settled, all together after it ends: `fill.to(WHITE).back()` flashes
  and fades back. Timing after `.back()` applies to the return. See
  [returning](#returning-with-back).
- `marker("name")` names a point in time, read back with
  `compiled.marker("name")` (for example a loop point). Names must be unique.
- `event(payload, length)` puts a payload for another crate on the timeline,
  such as a sound from `scenery_motiongfx::audio`. It lasts `length` (or `.over(..)`),
  so the next step in a `chain` starts after it. `compiled.events::<E>()`
  lists every event whose payload is an `E`, with its start time and
  length. Sampling ignores events, and `.interrupt()` never cuts one.

`.over(duration)` and `.ease(function)` time one change. Without them, the
scene defaults apply: one second and the normalized sigmoid `smooth` easing,
changeable with `scene.defaults(duration, ease)` at any point before
`compile`. On a group, `.over(..)` and `.ease(..)` are the defaults for the
changes inside that set none, so `chain([a, b]).over(ms(400))` takes 800 ms;
a group inside can set its own. Waits and markers have no timing, so timing
them, or springing a group, panics at the caller's line. An event takes
`.over(..)` as its length but panics on `.ease(..)` and `.spring(..)`.

Markers and events both lower to core *cues*: numbered points that core's
`chain`/`all`/`any`/`flow` shift exactly like clips, so their times cannot
drift from the changes around them. Authoring keeps what each cue stands
for (a marker name or an event payload) and resolves them after compiling.

`Animation` is marked `must_use`: building one without passing it to
`compile` or a group does nothing. Its `Debug` output shows the tree and the
file and line of each change.

Each change shares its description behind an `Arc`, so cloning an animation
is cheap; compiling costs one allocation per change. See the
[measurements](../../docs/authoring-redesign.md#11-measurements).

## Custom steps

A model can add its own kinds of change by implementing `Step<M>` and
wrapping it with `Animation::from_step`. During `compile`, `Step::lower`
receives a `CompileContext<M>`, which gives model access, construction-only
caches and `report(error)`; steps resolve their target, then call
`lower_change` or `lower_prepared_change`, which also record how to return
it, so `.back()` works on custom steps with nothing more.

When only the object ID depends on the scene, implement `ResolveTarget<M>`
on the query and return `DeferredTarget<Query, Field>` from its accessors.
The shared step handles changes and errors. Text selections use this API.
The former `SelectionProperty<T, F>` is now
`DeferredTarget<TextSelectionHandle, F>`.

## Fields and targets

Implement `PropertyHandle` for a local handle and declare its getters with
`properties!(Gauge => Meter { level: f64, #[discrete] mode: f64 });`.
Use `#[interpolate(MyStrategy)]` for a field-specific MotionGfx strategy.
See the [extension guide](../../docs/extensions.md#declare-fields-on-a-local-handle).

`Property<I, S, T>` stores a subject ID, a typed field path and how the
field interpolates: smoothly, or discretely (jumping to the target at the
end, for text content and caps/joins). Built-in model fields instead expose
`Target<I, F>`. Each `Field` supplies its `State`, `Value`, `Behaviour` and
canonical `path()`. The target stores only its subject ID. Use `.property()`
or `.into()` for the runtime representation.

For a handwritten field choose `Continuous` for standard numeric interpolation,
`Continuous<I>` for a MotionGfx `Interpolation<I>` implementation, or `Discrete`
for a switch. Built-in field declarations use `DefaultInterpolation::Marker`
for smooth values. See the [extension guide](../../docs/extensions.md).

This crate has no Vello, Winit, or scene-document dependency. Custom Rust
subject types can expose their own typed `Property` fields.

## Shared scene lifecycle

`Scene<M>` owns an application-selected model `M`, one native binding plan,
including its `bind_mut` writers. `World<M>` wraps the model with
scene-local signal storage and sampled time. Models implement
`WorldObject<ModelId, M>` for each object type using model-owned typed IDs;
a blanket impl provides core's `SubjectSource` for `World<M>` from it.
Implementing `SubjectSource` for `World<M>` directly still works for one
concrete model, but conflicts with the blanket impl when generic over `M`.
There is no rendering dependency, closed list of shape kinds, or per-sample
type registry in this shared layer.

`scene.add` and `scene.add_to` take anything implementing
`scenery_2d::Insert<Scene<M>>`, which registers state and returns typed
handles; arrays and tuples of objects return arrays and tuples of handles. A
handle is an index into its scene; use it only with that scene and its
compiled result. `ObjectDefinition<T, M>` supplies reusable
descriptor/property wiring; model crates may wrap it to expose their own
inherent builders and input conversions. `Input<M, T>` prepares
fixed/signal/computed/property inputs. `SampleTime` provides the clamped
sample time as an explicit source through `scene.time()`.

Canvas builders use `.child(..)` for children whose handles you do not
need, or `scene.add_to(parent, ..)` when you do. Both accept one object,
an array or a tuple. Children inherit their parent's placement and opacity.

Reusable components describe construction with an explicit root:

```rust
use scenery_motiongfx::canvas::prelude::*;

struct Commit { dot: Handle<Circle>, ring: Handle<Circle> }

impl Commit {
    fn new() -> impl Component<Output = Self> {
        component(Circle::new(18.0), |scene, dot| {
            let ring = scene.add(Circle::new(22.0).opacity(0.5));
            Self { dot, ring }
        })
    }
}

let mut scene = Scene::new();
let commit = scene.add(Commit::new().position((100.0, 20.0)));
let compiled = scene.compile([commit.ring.scale().to(2.0)]);
```

`component(root, build)` stores the closure inline until insertion. Inside
it, `scene.add` adds under the root and `scene.add_to` chooses another
parent. Use `Group::new()` as the root when parts are siblings. Component
placement setters accept the same fixed or reactive inputs as object
setters, and apply to the root. Adding returns the closure's value, keeping
the handles available for ordinary animation. There is no automatic group
or component macro.

Custom `Component` implementations declare their `Root` node kind and implement
`map_root(self, update)`: move the root into the supplied function, store its
result, and return the component. Position, scale, rotation and opacity have
shared default implementations through this hook. It consumes and returns the
root directly, without cloning, boxing or a temporary replacement.

`scene.try_compile(animations)` runs preparation hooks, lowers the animations
into the core registry and timeline, validates the binding plan, bakes
relative targets, and samples time zero. `compile` is the panicking
convenience: animation mistakes are bugs in the source, so by default it
panics with every problem found, each with its file and line. Use
`try_compile` to handle them instead (tests, tools). `CompiledScene<M>::sample(time)`
applies the core timeline, evaluates bindings, then runs direct callbacks in
registration order. `model()` exposes a read-only sampled model; `state()`
also exposes shared time and registered signal inspection. Renderers consume
these views separately and own their own caches/resources.

`BindMutTargets<M>` builds a `scene.bind_mut` writer with model-specific safe
target borrowing, and names each target object so the plan can order the
bindings that read it. A `bind_mut` runs when its source changes or something else
writes one of its targets, after any binding of the same objects, and must
assign from sampled inputs for arbitrary-time seeking. Mutable models and
writers remain native Rust; this does not add a scripting runtime. Invalid
`bind_mut` sources or targets panic at the `scene.bind_mut(..)` call.

`prepare_with<Key>(...)` is an integration hook for final configuration such
as last-setter-wins backgrounds. It runs during construction and is keyed by
type only there. It is not a per-frame system registry.

See [headless shared model tests](tests/shared_scene.rs) and the
[`canvas` module](src/canvas/mod.rs) for complete adapters.
`BindingPlan<W>` remains usable without this scene lifecycle.

## Errors

`try_compile` returns `CompileError::Binding(BindingError)` or
`CompileError::Animation(Vec<AnimationError>)`. Each `AnimationError` has the
file and line of the animation and a `kind`:

- `Spring(SpringError)`: invalid spring settings;
- `DiscreteSpring`: a spring on a discrete property;
- `Target(..)`: a target that could not be resolved, such as a missing text
  selection (downcast it to inspect the concrete error);
- `DuplicateMarker`: a marker name used twice, with both locations;
- `Overlap`: two changes to the same property (or a point and one of its
  axes) running at the same time. Core would keep only the later-written
  one, so this is reported at the earlier one with the later one's line.
  Run them one after another with `chain`, animate different properties, or
  mark the later one `.interrupt()` to let it take over (below).

Both enums are `#[non_exhaustive]`, so matches need a `_` arm.

## Interrupting

`.interrupt()` lets an animation take over from a running animation of the
same property instead of overlapping it. The running one is cut where the new
one starts: up to there it follows its own timing, and the new one starts
from the value it had reached. On a group, every change inside may take over.

```rust,ignore
// Heads for 100 but turns back towards 0 after 200 ms.
all([
    x.to(100.0).over(s(1)),
    x.to(0.0).over(ms(500)).delay(ms(200)).interrupt(),
])
```

Only an animation that started earlier is cut; two starting together still
overlap. Animations of a point and one of its axes still overlap for now.
Cutting doesn't change group timing. A cut hands over the value but not the
speed, so give animations that interrupt often an ease-out curve
(`cubic::ease_out`): with an ease-in curve they stall until the last one. See [interruption](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/interruption.md).

## Returning with `.back()`

```rust,ignore
// Flash white over 40 ms, fade back over 100 ms; a retrigger takes over.
fill.to(WHITE).over(ms(40)).back().over(ms(100)).interrupt()
```

A property returns to the value it would have settled at without the
animation: its value before it, or, if the animation interrupted an earlier
one that also returns, where that one would have returned to (so a flash lit
again mid-fade still ends on the original colour); if it cut any other
animation, where that one was heading. Sounds and markers aren't returned.
`.interrupt()` and `.back()` work in either order. Core provides the same
with `TimelineBuilder::back` and `TrackFragment::with_back`. See
[back](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/back.md).

## Spring changes

`.spring(settings)` animates any interpolated property, signal or relative
helper (`square.shift(100.0, 0.0).spring(settings)`) with a core analytical
spring instead of a tween; the spring decides the duration. It cannot be
combined with `.over()`/`.ease()` or `.set()`: doing so panics at that call.
Scene defaults are simply replaced by the spring's timing. Discrete
properties cannot spring; `compile` reports that.

A spring is set by its speed and its bounce (0 for no overshoot, up to 1).
`Spring::physical(stiffness)` takes its speed from a stiffness and ends when it
settles; `Spring::timed(duration)` settles in exactly that time. Both accept
optional normalized rest tolerances. `spring::presets` holds `SMOOTH`, `SNAPPY`
and `BOUNCY`, modelled on SwiftUI's springs:

```rust,ignore
ball.position_x().to(200.0).spring(presets::SNAPPY)
ball.position_x().to(200.0).spring(Spring::timed(ms(500)).bounce(0.4))
```

Springs reserve their full settling duration (exactly the requested time for
timed mode). `TimedSpring::duration()` returns that time infallibly, so sibling
tweens can match it:

```rust,ignore
let spring = Spring::timed(ms(650)).bounce(0.65);
flow(ms(300), [
    square.shift(-80.0, 0.0).spring(spring),
    square.fill_to(ORANGE).over(spring.duration()),
])
```

Overshoot is the interpolation's own extrapolation: colour channels briefly
leave 0–1 and rendering saturates them. A spring overlapping a later change
to the same property is an `Overlap` error like any other, unless the later
one is marked `.interrupt()`, which cuts the spring and starts from its
position (not its speed). Settings are fixed per action. See [spring usage and limitations](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/springs.md).

## Native derived relationships and validation

`BindingPlan<W>` optionally calculates properties after timeline sampling.
`bind(destination, source, function)` stores an ordinary native Rust closure;
`BindingPlan::computed(source, function)` returns a typed, copyable `ComputedSlot<T>` handle for
sharing one cached calculation. Sources can be properties, derived handles,
or tuples of two to five sources. Multiple source values arrive as a tuple.
Input/output types are checked by Rust; input values implement `PartialEq`
so unchanged inputs skip calculation and writes. Sources and cached outputs
are cloned by value; choose cheap/shared types for large data.

`prepare(world, timeline)` checks the plan once and returns the
`PreparedBindings<W>` that evaluate it, so evaluating an unchecked plan is a
compile error. It rejects missing properties, foreign derived handles,
duplicate/overlapping binding writers, timeline actions on bound destinations,
and cyclic dependencies. Validation uses compiled action metadata. Whole fields overlap their nested axes; sibling
axes are independent. Bound properties can feed other bindings, even when
consumers were registered before producers.

Call `PreparedBindings::evaluate(world, timeline, time_changed)` after each
sample. A fixed dependency order is reused; there is no per-frame graph sorting. Shared derived outputs reuse their storage
after initialization. Native closures still have execution/dispatch costs, and
input reads, comparisons and destination writes are additional work. Evaluation
does not use elapsed frame time; deterministic functions reconstruct their
results during backward seeking. Interior mutable state, wall-clock reads,
randomness and numerical validity are not statically checked.

This is optional native binding support, not automatic dependency tracking or
a scripting interpreter. The shared `Scene<M>` owns the plan and finalizes it
during `try_compile` (returns `CompileError`) or `compile` (panics).

## Simulations

`scene.simulate(initial, |state, dt| ..)` and
`scene.simulate_with(initial, inputs, |state, inputs, dt| ..)` describe values
that advance in fixed steps from their previous state, such as a bouncing
ball. They return a `Simulated<T>` source that objects follow like a signal
(`.map(..)`, or directly as a builder input), without `.to(..)`.

`compile` runs every simulation from time 0 to the scene's end at
`scene.simulation_rate(..)` steps per second (60 by default), sampling the
scene at each step so inputs are read at that step's time, and stores every
step. Sampling looks the state up, so seeking is exact in both directions.
A simulation-only scene sets its length with `wait`. Storage, costs and
future checkpointing are in [docs/simulations.md](../../docs/simulations.md).

## Standalone sources

`signal(initial)` / `Signal::new(initial)` (smooth; `Signal::discrete`
for values that can't blend, such as text or a `bool`) and
`computed(inputs, function)` / `Computed::new(inputs, function)` construct
scene-independent descriptions. `signal.map(function)` and
`computed.map(function)` describe single-source calculations. `Property::map`
also supports sampled native properties. These retain owned dependencies; a
helper can return a description without retaining references to its arguments.
`computed!` avoids repeating dependency names.

`Source<W>::register(world, plan)` prepares a description for one world and
deduplicates its computed nodes. Integrations implement `SignalWorld` with
`SignalValues` storage and `SubjectSource<SignalId, T>` access (for
`World<M>`, through `WorldObject<SignalId, M>`). A scene
registers signals automatically, including ones used only in animations.

Descriptions are cloneable shared ownership, not `Copy` runtime IDs. Each
world has independent sampled values and caches. Registration maps and source
descriptions are not traversed during sampling; evaluation retains the native
source reads, comparisons and closure dispatch described above. This is explicit
dependency wiring, not automatic tracking, effects, or an interpreter.

## Display equations

Enable the `math` feature and import `canvas::prelude::*`. The equation
is centred at its position. Supply LaTeX without dollar signs. An array
defines explicit groups, joined by spaces and typeset together.

```rust,ignore
use motiongfx::prelude::ms;
use scenery_motiongfx::canvas::{colors, prelude::*};

let mut scene = Scene::new();
let eq = scene.add(
    Math::latex(["a^2", "+", "b^2", "=", "c^2"])
        .font_size(96.0)
        .color("b^2", colors::YELLOW),
);
scene.compile([
    eq.fade_in().over(ms(500)),
    eq.morph_to(["a^2", "=", "c^2", "-", "b^2"]).over(ms(1200)),
]);
```

Use `select`, `select_nth`, `select_range` or `part(2)` for the third
explicit group. Selections refer to the initial source. Matched terms
retain their selection properties through edits. With a single string,
matching prefers larger identical source expressions, then smaller ones.
Repeated matches pair in source order. During a morph, unmatched terms
fade towards the centre of the incoming terms. With no incoming terms
they fade in place.

Chain `append`, `replace` (first occurrence) and `replace_all` on the
same handle. Each edit reads the previous settled expression. Use whole
visible terms, including the backslash for commands. Append includes
exactly the supplied whitespace. Invalid initial LaTeX and missing
builder colour targets panic at construction. Invalid edits and unresolved
animated selections are reported by `try_compile`. Use sequential edits.
Other properties can animate alongside them.

Use `set_latex` to change the expression instantly, for example while the
equation is hidden. It retains selections on matching terms. The default
`append` moves existing terms and fades the suffix in together. Both
replacement methods fade out the old terms during the first third of
reflow. Reflow takes two thirds of the requested duration. The new terms
fade in during the remaining third.

The `_with` methods accept a reusable function or closure that returns an
ordinary animation. Each callback runs during compilation, once per use.
The defaults are public functions in `canvas::math`.

| Methods | Callback receives | Default function |
| --- | --- | --- |
| `replace_with`, `replace_all_with` | `Replacement` | `replacement` |
| `append_with` | `Append` | `append` |
| `morph_to_with` | `Morph` | `morph` |

Each edit exposes `duration()`, `reflow()` and `incoming()`. Replacements
and morphs also expose `outgoing()`. A morph can move the departing group
towards its replacement with `move_outgoing()`. Both groups start at full
opacity and identity transform. Use `fade_in()` or a property?s `from`
animation to hide incoming terms before their entrance. A custom animation
controls the entire interval. Omitted changes jump to the final layout
when it ends. Timing on the edit supplies defaults to children. Explicit
child durations and easings take precedence. Apply springs to individual
properties inside the callback. A whole edit's `back()` restores the
previous equation in one motion, even if the forward edit used a chain.

Run the [rearrangement](../../examples/scenery_examples/examples/math_rearrange.rs)
and [summation](../../examples/scenery_examples/examples/math_summation.rs)
from the Scenery root.

```sh
cargo run -p scenery_examples --features math --example math_rearrange
cargo run -p scenery_examples --features math --example math_summation
```
