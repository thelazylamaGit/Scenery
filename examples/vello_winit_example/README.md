# Vello / Winit examples

`moving_square`, `insertion_sort`, `sorting`, `commit_graph`, `camera_zoom`, `zoom_path`, `sine_unit_circle`, `lissajous`, `simulations`
and `bezier_explainer` / `radius_area` use the plain native
authoring API: each builds a list of animations and passes it to
`scene.compile`. The other comparison scenes retain the low-level MotionGfx API.
`procedural_wave_low_level` is a custom `VelloDemo` host-extension reference
using direct Vello drawing with no MotionGfx timeline or authoring API.
All share the same play/pause and
scrubbing controls from `scenery_player`:

| Example | Source | What it exercises |
| --- | --- | --- |
| `nvidia_stock` | Supplied Canvas Commons NVDA scene | `LineChart`, calendar axes, data-coordinate reveal, gradient area, fitted contextual zoom and ordinary view properties |
| `nvidia_stock_follow` | Same supplied NVDA data | Follow a revealed price tip with view-domain animations, then mix full-history and contextual zooms |
| `chart_low_level` | A chart from its parts | A registered `ChartView` as the camera, a plot computed from its domains, `Axis::follow` ticks, `Plot::follow` line and area under the plot's clip, and a custom peak mark on the same plot; pans, zooms both axes and smooth-zooms the bare view |
| `zoom_path` | D3's van Wijk–Nuij zoom | A shared computed `ZoomView` drives camera position and scale from one progress signal |
| `lissajous` | Lissajous table | Procedural path construction, reactive reference dots, nested timing, one-time grid intro and a looping curve chapter |
| `procedural_wave_low_level` | Custom host integration | Direct Vello drawing from preview time; no MotionGfx timeline, with shared pause/seek controls |
| `insertion_sort` | Canvas Commons sorting | Procedural creation, nested position targets, moving text labels, discrete pass captions |
| `sorting` | Sorting visualizer | Coloured bars; ten sorting algorithms run at build time, animating each compare, swap and buffer move as it happens; highlights return with `.back()` |
| `insertion_sort_low_level` | Previous annotated version | Same sorting choreography using raw MotionGfx and Vello calls |
| `commit_graph` | Canvas Commons commit graph | A reusable circle/ring component, path reveal, staggered back easing, ordinary ring scale/opacity tracks |
| `moving_square` | Manim `MovingAround` | Typed property handles, sequential translation, fill interpolation, relative scale, and rotation |
| `camera_zoom` | Manim-style `Zoom` | Parallel camera pan/zoom, a hold, and returning to the original view |
| `sine_unit_circle` | Manim `SineCurveUnitCircle` | Shared progress signal, `.map`/`computed!` positions, reactive object inputs, and cached path reveal |
| `bezier_explainer` | Quadratic Bézier lesson | Typed signals/computed values, source-aware object creation, exact quadratic geometry, and ping-pong playback |
| `text_animation` | Native font text | Embedded Fira Sans, letter-by-letter rise, word-by-word fill and scale, and a rocking word |
| `simulations` | Manim `RotationUpdater` and a bouncing ball | Fixed-step simulations run at compile: one reads a timeline-switched rate, one is free-running physics; both scrub exactly |
| `radius_area` | Motion Canvas radius/area signals | One animated radius drives circle size, a dashed line with inline triangle tips, label positions and computed area text; labels share a typed `TextStyle` |
| `mask_reveal` | Feathered masks | A title wiped in through a soft-edged mask, and a hole opened through a cover by an inverted rounded mask's expansion and feather |
| `box_shadows` | CSS box shadows | Cards with stacked shadows lifted by animating them by index, a button pressed from an outer to an inset shadow, and a ball's inset highlight under a growing glow |
| `layout` | Flex layout | An accordion of tiles growing in turn (`flex-grow`) with centred labels, and a row of bars standing on its floor as their heights, widths and gap animate |

```sh
cargo run -p vello_winit_example --example commit_graph
cargo run -p vello_winit_example --example moving_square
cargo run -p vello_winit_example --example camera_zoom
cargo run -p vello_winit_example --example zoom_path
cargo run -p vello_winit_example --example nvidia_stock
cargo run -p vello_winit_example --example nvidia_stock_follow
cargo run -p vello_winit_example --example chart_low_level
cargo run -p vello_winit_example --example sine_unit_circle
cargo run -p vello_winit_example --example bezier_explainer
cargo run -p vello_winit_example --example radius_area
cargo run -p vello_winit_example --example mask_reveal
cargo run -p vello_winit_example --example box_shadows
cargo run -p vello_winit_example --example layout
cargo run -p vello_winit_example --example layout_children
cargo run -p vello_winit_example --example text_animation
cargo run -p vello_winit_example --example simulations
cargo run -p vello_winit_example --example sorting
```

`nvidia_stock_follow` uses the same bundled data, palette, typography and
styling. One `chart.follow().fit_y().to(end)` animation traverses
all observations in twelve seconds with cubic ease-in/out. The view stays
still until the revealed endpoint reaches its right edge, then follows
without lookahead. Y expands with the revealed record high and holds through
declines. The marker and quote sample the same reveal cutoff through
`series.point_at(chart.reveal())`, with tabular digits in changing readouts.
Ordinary domain animations expand to the full view, followed by a fitted
contextual zoom into 2007 and a return to the overview. The example uses the
standard font; it loads no system fonts. Running highs are prepared once,
and follow lowers to two timeline actions rather than one action per sample.

With the `zgui` feature, the examples that open `Window` run in the
[zgui editor](../../crates/zgui_editor/README.md) instead of the winit preview
(the `VelloDemo` ones always use winit):

```sh
cargo run -p vello_winit_example --example sorting --features zgui
```

The radius/area example mirrors the supplied signal relationships: radius
starts at 3, grows to 4 over 2s, returns to 3 over 2s, then holds for 1s.
It uses cubic in/out easing, matching Motion Canvas's signal tween default
([implementation](https://github.com/motion-canvas/motion-canvas/blob/main/packages/core/src/signals/SignalContext.ts)).
The displayed area is `PI * r * r`, in mathematical units; only geometry uses
the 100px/unit scale. Source y-down label positions are converted to y-up,
with a 20px top inset replacing the source's text padding. The radius line
uses reusable native dash/arrow/endpoint-trim support, with its tip 8px inside
the circle. Authored Text uses embedded Fira Sans through Parley/Vello; metrics can differ
from the source scene font.
`scene.set_background(..)` selects a light clear color without a background
rectangle, making the supplied red/dark annotation colors easy to inspect.
No explicit bindings or update callbacks are needed in the example.

The commit graph preserves the source's blue/mauve fallbacks and timing
(3.88s total). `Path` creates the trunk and fork explicitly, with their visible
end initially zero. A local `Commit` constructor creates a filled `Circle`
and a stroked ring added under it with `scene.add_to(dot, ..)`; its `appear` and
`pulse` methods return animations. `flow` staggers only the dots' scales; the
rings inherit the appearance transform.
The pulse uses ordinary ring scale (1 to 2.4) and opacity (1 to 0) tracks in
parallel, equivalent to the source's linear pulse expressions. No pulse-specific
library binding or general signal evaluator is introduced. Coordinates are
converted from Canvas Commons' y-down to this API's y-up convention.

The square uses one-second actions with Manim's `smooth`
easing (4s total); changing its fill leaves its blue stroke unchanged.
The authoring crate supplies those duration/easing defaults, and the shared
palette supplies `BLUE`/`ORANGE`; the example only declares overrides.
The sine scene uses the same 0.25 turns/second for 8.5s, then holds for the
source's final default one-second wait. It precomputes a `Path` and animates
its `end` from a progress signal, rather than accumulating segments in a dt
updater. `.map` calculates a shared orbit position, and `computed!` calculates
the connector's curve endpoint. Object builders connect these inputs. Bindings
are ordered/validated during construction and skip calculations for unchanged
inputs. The same relationships reconstruct when seeking backwards. There are
no manual registry, world, sampler, geometry cache, or window implementations
in this example. `try_compile` reports binding errors before opening the window.
Its four `MathTex` labels are represented by ASCII `PI` labels; no new
typesetting dependency is introduced for these baseline comparisons.

The square creates a `Rectangle` once and schedules `position.offset`,
`fill.to`, `scale.multiply`, and `rotation.offset` on its returned handle.
`Scene::compile` runs once to build and bake an ordinary MotionGfx
timeline. The host samples it and renders the stored rectangle each frame.
Coordinates are centered logical canvas units with positive y upward;
rotation is counterclockwise radians. There is no scripting or expression
graph evaluator.

The **insertion sort** example recreates the supplied Canvas Commons scene
using typed rectangle/text handles and `all`:

```sh
cargo run -p vello_winit_example --example insertion_sort
cargo run -p vello_winit_example --example insertion_sort_low_level
```

It uses `[5, 2, 8, 1, 6, 3]`, 64px-wide rounded bars, height `value * 36`,
a shared bottom baseline, 90px slot spacing, and the `#89b4fa` fallback
color. Each of the five insertion passes animates every bar in parallel
for 400ms with cubic ease-in/out, followed by a 600ms final hold (2.6s total).
The source's theme-variable lookup is represented by that fixed fallback.
The algorithm runs during construction; scrubbing only samples the compiled
timeline. Edit the `VALUES` slice to change the number or values of the bars.
Only the handle ordering changes during construction; the stored objects
keep their identities and initial geometry. This scene explicitly overrides
the library's duration/easing defaults with 400ms and cubic ease-in-out.

The title, dynamic input caption, per-bar value labels, and pass caption are
`Text` scene objects. Each value label is anchored to its rectangle with
`scene.add_to(bar, ..)` and a local position. Only the rectangle's `position_x()`
is animated; labels inherit the movement automatically. The sorting order
stores `(value, rectangle_handle)` pairs, without a separate component wrapper
or label animation tracks. The pass caption uses
`status.set_content(...)`, so seeking also restores its text.
The ordinary Rust sorting loop pushes one `all([..])` of bar moves per pass
onto a list of steps, which is then compiled.
The example contains only scene creation and choreography; reusable-crate tests
cover nested properties, anchoring, text changes, rendering caches and seeking.
Authored Text uses cached real-font shaping. The original annotated low-level
version retains the legacy immediate lettering and remains as
`insertion_sort_low_level` for comparisons.

The **sorting** example shuffles `BAR_COUNT` (64) bars with a seeded
generator, then sorts them with ten algorithms in turn (bubble, selection,
insertion, comb, quick, bitonic, MSD radix, merge, counting and LSD radix
sort), reshuffling before each; the title names the current algorithm. Bar
hue follows height, so the sorted bars form a rainbow.

Each sort is ordinary Rust, at the end of the file, that works through
`Bars`: `less` compares two values, `swap` exchanges two slots, `read` reads
a value as a key (for the radix and counting sorts) and `move_value` moves a
value to or from a scratch buffer as long as the main row. The algorithms
read like their textbook versions and know nothing about animation. To add
one, write a `fn(&mut Bars)` and list it in `ALGORITHMS`, saying whether it
uses the buffer.

A sort plays as a list of steps, `STEP` (20 ms) apart: `flow(STEP, steps)`,
like Motion Canvas's `sequence` or Manim's `LaggedStart`. Each `Bars`
method adds the step it shows. Compared and read bars light up; swapped bars
slide to each other's slots; moved bars drop into the buffer row below the
main one, or back. A swap or move shows in the same step as the comparison
or read that decided it: `Bars` holds a comparison back until the next call,
and a swap or move joins it. Sorts that use the buffer open its row before
they start (shrinking the main row) and close it when they finish.

Bar `v` always shows value `v`, so a value also names its bar. Bars are
anchored at their bottom edge, so a bar's position depends only on its slot.
A flash is `fill().to(WHITE).back()`: it lights the bar white, then returns
it to its colour. Slides and flashes are marked `.interrupt()` and
don't hold up the next step, so a bar lit again mid-fade lights up from
there and a bar moved again mid-slide turns towards its new place from
wherever it is.

Each lit bar also plays a note (`scenery_motiongfx::audio`) whose pitch follows its
height on a three-octave pentatonic scale, held for `NOTE_TIME`. Steps come
faster than notes end, so several overlap; each is its own voice. The
interruption cuts the fade but never the note. The final left-to-right sweep
climbs the scale. The notes use a fundsp sine synth. Sound plays while time
moves forwards and stops on a pause or seek (the examples' `Window::audio()`
passes the scene's score to the host).

Every bar is still an ordinary rectangle with its own animations, so its
cost grows with the number of bars and changes. It is the starting
point and the measuring stick for [large scenes](../../docs/large-scenes.md).
The `sorting` bench builds, samples and encodes the example:

```sh
./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --save-baseline before
```

Run from the workspace root:

```sh
cargo run -p vello_winit_example --example timeline_wave
```

The **timeline wave** is the small MotionGfx authoring reference. A single
timeline grows the wave, animates phase/frequency/marker radius together,
holds, reshapes it, moves it backward, and flattens it. Holds actually stop
the wave because geometry reads sampled properties, not wall-clock time.
Its path buffer and styles are created once, and geometry is only updated
when the sampled time or viewport changes. It uses the existing MotionGfx
API with no speculative wrappers or macros. The preview duration comes
from the compiled timeline.

For the larger mathematical explainer:

```sh
cargo run -p vello_winit_example --example bezier_explainer
```

The **Bezier explainer** draws a grid and three control points, then
demonstrates de Casteljau's construction. Gold points A and B slide along
the control polygon. Pink point Q slides between A and B, tracing the
teal quadratic curve. Moving P1 bends the entire construction. Playback
automatically reverses so you can see that the same timeline works in
both directions. Close the window to exit.

The shared Winit host provides these controls for **all** examples:

- Click or drag the bottom timeline bar to scrub. Scrubbing pauses playback.
- Press **Space** to pause or resume.
- Press **Left/Right** to seek backward/forward by 0.25 seconds and pause.
- Press **Home/End** to jump to the beginning/end and pause.
- Click the play/pause icon at the left of the control strip.

After a manual seek, playback resumes forward. Losing window focus pauses
the animation. The Bezier demo automatically reverses at the end;
Lissajous plays its introduction once and then loops its curve chapter.

The controls are independent of `motiongfx::Timeline`. Each demo receives
a `PlaybackState` in `rebuild_scene` and uses its absolute `time`. A
timeline demo calls `set_target_time(playback.time)`; a procedural demo
can simply evaluate its own math at `playback.time.as_secs_f64()`.

Override `VelloDemo::playback_config` to choose the preview duration and
mode (`Once`, `Loop`, `PingPong`, or `LoopFrom`). The default is a 30-second
preview that stops at the end. The range can be any useful test interval;
it doesn't have to be a timeline's duration. The host reserves a separate
control strip, so each demo's `size_changed` still describes its drawable
area and doesn't need to know how the controls are laid out.

For a low-level **custom host integration** using **no MotionGfx timeline**, run:

```sh
cargo run -p vello_winit_example --example procedural_wave_low_level
```

This implements `VelloDemo` manually to demonstrate how custom drawing can use
the shared preview controls. It is not the recommended scene-authoring pattern;
use the authored examples for that, or `timeline_wave` for the orchestrated
MotionGfx wave comparison. Its wave is a pure function of time, so scrubbing
reconstructs the picture
directly. Stateful simulations belong in `scene.simulate` instead, which runs
them at compile so they can be scrubbed (see the `simulations` example).

Read `examples/bezier_explainer.rs` in order: reusable grid construction,
signals/computed geometry, object creation, then the timeline. It uses
standalone `signal(...)` for guide opacity, probe position and bend. `.map(...)`
and `computed!` describe shared calculations without borrowing the scene. Computed
positions feed circles, connecting lines and the exact quadratic directly in
their constructors; no `scene.bind_mut` or explicit `scene.bind` calls are used.
The reusable grid helper creates styled lines whose `reveal` properties are
animated together in the timeline without procedural point-buffer updates.

The lesson keeps its original 14.4-second timing and automatic reverse playback,
using `Window::playback_mode(PlaybackMode::PingPong)`. An exact quadratic replaces
the old 180-segment curve; changing bend updates its control point, while holds
reuse geometry. Labels are anchored `Text` objects. Chapter changes are discrete
timeline events, so changing durations does not require fixing time thresholds.
The readout is computed from `t` and `scene.time()`; the shared controls display
pause/reverse status. The scene footer gives input instructions.

Start experimenting with the control points, relative bend offsets, or action
durations. Coordinates now use the shared authoring convention: centered, with
positive y upward. Signal/builder type safety, exact curve math, cache reuse and
backward seeking are covered by reusable backend tests:

```sh
cargo test -p scenery_motiongfx
```

To include the shared clock/control tests and all demos:

```sh
cargo test -p vello_winit_example --all-targets
```

Each example's headless check can also write what it draws, to compare
renderers or look at frames without a window or a GPU:

```sh
# A fingerprint of each frame's Vello encoding at 59 times per example.
MGFX_FINGERPRINTS=<dir> cargo test -p vello_winit_example --examples
# Four frames per example drawn on the CPU, as PNG files.
MGFX_CAPTURE=<dir> cargo test -p vello_winit_example --examples
```

In PowerShell, set the variable with `$env:` first; it stays set for the
session (`Remove-Item Env:MGFX_CAPTURE` clears it):

```powershell
$env:MGFX_CAPTURE = "<dir>"; cargo test -p vello_winit_example --examples
```

The preview window draws with the wgpu backend by default; an example
chooses Vello alone in code with `Window::backend(Backend::Vello)`.

The existing, more elaborate Lissajous table is also available:

```sh
cargo run -p vello_winit_example --example lissajous
```

This example now uses `Scene`, `Line`, `Circle`, and precomputed `Path` objects.
Each curve has start/end signals: reveal the end, hold, then advance the start
to erase it. Reference dots derive their positions from the appropriate first
row/column end signal. All curves on a diagonal start together, with 80ms
between diagonals; each draws for 1.5s, holds for 0.8s, then erases for 1.5s.
The original 1% cutoff hides tiny curve remnants at both ends.

One timeline runs the grid intro and then the staggered diagonal groups.
Nested `flow` groups describe the grid pairs; `all` diagonal groups contain
each curve's reveal/hold/erase `chain`. These helpers use core
ordering without manual delay calculations or raw fragment plumbing.
A `marker("loop")` between the intro and the waves gives `LoopFrom` its
start, keeping playback timing derived from the authored actions. At the default 12x6 size,
the intro is 1.25s and the curve chapter is 5.08s. Drawing uses centred y-up
coordinates and the standard host's canvas fitting on resize. There is no
custom world, subject registration, timeline sampling, or Vello draw loop in
the example. Its reusable ring/crosshair/dot component and procedural math
remain visible in the animation file. Headless conversion regressions live
separately in `examples/support/lissajous_tests.rs`.

## Crate boundaries

Authored examples import their shapes, styles and 2D scene alias from
`scenery_motiongfx::canvas`, and signals and sequences from
`scenery_motiongfx`. `scenery_player::Window` samples that animation, paints
it into a Vello scene with a `canvas::Painter` through
`scenery_render_vello::Recorder`. Geometry and text caches belong to the painter. Existing low-level examples intentionally keep their
custom Vello drawing. See [architecture](../../docs/authoring-architecture.md).

## Analytical spring comparison

```sh
cargo run -p vello_winit_example --example spring_curves
```

Three panels compare physical, visual and timed springs, with settling-time
readouts, moving balls and synchronized curve markers. Edit/add presets in
`experiments()` using the normal Spring builders: stiffness, damping, mass,
duration, bounce and rest tolerances are available as appropriate to each mode.
Balls alternate direction automatically. Each run waits for the longest spring;
the shared graph time axis automatically expands to show every settling tail.
Settings smoothly morph between runs; labels show their current main parameters
and settling duration. The shared time axis changes continuously during a morph.
Active spring coefficients stay fixed during each ball run.
After each run, curve markers rewind smoothly along the current curves before
the next settings morph; demonstration balls hold their settled endpoints.
The preview supports the existing Space/playback/scrubbing controls.

Rest tolerances are normalized fractions, not pixels. See
[spring semantics and current limits](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/springs.md).
