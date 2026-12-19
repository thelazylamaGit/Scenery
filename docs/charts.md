# Charts: plan

Status: steps 1–11 are done (2026-12-07). The NVDA source is available at
`C:/Files/Code/Web/motion-canvas/nvidia-stock`.
Read "Picking this up" at the end
before starting a step.

The goal is D3-level charting on the canvas: scales, nice ticks, line and
area builders, axes whose domains animate, and contextual zoom. The
reference case is a stock-history chart (the NVDA scene, written for
Canvas Commons with D3): 1,441 weekly samples drawn on as a line over a
gradient area, then zoomed into a year and back out, with calendar and
price ticks that move, enter and leave with the zoom. Porting it is the
last step and the test of the whole plan.

## Decisions

- **Two layers, as D3 has.** The maths goes in a new crate,
  `crates/scenery_chart`: scales, ticks, number and date formats, curve
  and area builders, series helpers and zoom paths. It depends on
  `kurbo` (for `BezPath`) and, behind a `time` feature, `jiff`; not on
  MotionGfx, scenery_2d or a renderer, so a static chart in the editor,
  a retained UI, an SVG export or another project can use it. Its tests
  check against D3's outputs. The wiring, nodes, signals and planned
  ticks goes in `scenery_motiongfx::canvas` (a `chart` module replacing
  most of today's `axes.rs`), as `d3-axis` and `d3-zoom` are the only
  parts of D3 that touch the DOM. Decided 2026-12-07.
- **Math is pure; wiring is signals.** Scales, tick selection, curve
  builders, zoom paths and extent fitting are plain functions and `Copy`
  values with no scene types, tested against D3's outputs. Scenes connect
  them with ordinary signals and `computed`, so every animated value stays
  visible and can be eased, sprung or chained like any other.
- **Public chart components and direct controls (2026-12-08).**
  `LineChart` composes the lower-level plot and axis tools. Its reveal
  cutoff and x/y domains use the ordinary animation API. `zoom()` (was
  `zoom_to`) resolves the starting view through core baking and prepares
  the zoom path and optional positive-height fitting once per bake.
  It adds no competing clock or evaluator. Without fitting it writes x
  alone; fitted transitions write both domains. Direct view animations and
  source-driven domains remain available, with normal conflict checking.
  `ChartView` can be registered independently, and named series metadata
  supports generated, explicitly populated or entirely custom legends.

- **Fixed or animated domains through one API.** An `Axis` whose domain
  is fixed builds its geometry once, as `Axes` does today. A domain from a
  signal rebuilds through `bind_mut`, only when the domain changes, into
  reused buffers. The input's type picks the path; static plots pay
  nothing for animation.
- **Ticks are planned, not spawned.** For an animated domain the axis
  samples the domain's path at compile time, collects every tick key that
  appears, and creates one label and grid line per key, its label laid
  out once. Seeking stays exact and nothing is created while sampling.
- **A tick's look is a function of its presence, which the axis computes
  and the scene can style.** Each sample the axis gives every planned tick
  a `presence` from 0 to 1 and its position from the current scale. Two
  ways to compute presence, chosen per axis:
  - *Timed* (D3's and the NVDA scene's): a tick is in or out of the
    selection `ticks(count)` makes for the current domain; entering, it
    fades in over a duration, leaving, out. Planning samples ahead, so a
    fade completes even where the zoom stops.
  - *By density*: presence follows how far apart the tick's level is on
    screen (say 0 below 30 px, 1 above 80 px). Levels nest (years,
    months, weeks; or 100, 50, 10), so zooming in fades finer grid lines
    in between the coarser ones continuously, as map and DAW grids do. A
    function of the domain alone, so it holds under springs and seeks.

  How presence looks is the scene's: a closure from the tick (key, level,
  presence, spacing in pixels) to its look (line and label opacity, stroke
  width, colour, label shown or not). The default fades both; a grid can
  instead keep major lines solid and fade minor ones, thin lines as they
  crowd, or show labels only on major ticks. A tick with presence 0 or
  off the plot is `active(false)`: painting, transforms and text skip it,
  and the axis's binding skips writing its position, so a long zoom costs
  only the ticks on screen.
- **Gradients are a fill.** `Paint::fill` is an `Option<Fill<'a>>`,
  either `Solid(Color)` or `Gradient { gradient, transform }` (a borrowed
  peniko gradient and the map from its space to the shape's), so `Paint`
  stays `Copy`. peniko's type brings linear, radial and sweep gradients,
  colour spaces and extend modes without our own copy. Points are in the
  shape's own space (y up, its position at the origin); the painter maps
  them into each kind's drawing space and fades the stops by opacity,
  copying the gradient only when it fades. A gradient replaces the fill
  colour while set.
- **Rare paint lives in optional sets.** Data only some objects have
  (clips, gradients, later shadows, blur, blend modes, layout) goes in
  sparse sets keyed by node, as `scenery-plan.md`'s "optional sets"
  describe, so it costs nothing per row and nothing at all in a scene that
  doesn't use it. Typed setters still decide which kinds may have it.
  Gradients started inline (`Option<Arc<Gradient>>`, 8 bytes per filled
  row) and moved to a set once the clip had built the mechanism.
  Not Lottie's or Rive's fill items: stacked paints per shape suit
  importing design-tool layers, and stacking shapes in a group does the
  same here.
- **The wgpu backend draws gradients on the shapes it instances.** A
  Vello run costs about as much as 1,000 instanced shapes (render.md), so
  a gradient background, card or bar shouldn't bring Vello in. Paths
  still go to Vello, gradient or not: drawing paths is a rasteriser's job
  (Vello now, `vello_gpu` later), not a fill's.
- **Gradients evaluated per pixel from a stops table.** The shape
  shader computes each pixel's place along the gradient (a projection for
  linear, a distance for radial, then pad, repeat or reflect) and
  interpolates the gradient's stops, read from a per-frame table, as
  zgui does. No ramp texture to bake, cache or upload: charts use two to
  four stops. A flag in the instance's spare `shape` bytes says the
  `fill` word is a gradient-table entry, so instances don't grow. The
  wgpu backend has to look right, not match Vello's pixels (decided
  2026-12-06), which is what made the ramp texture's exactness not worth
  its machinery. A ramp texture only if gradients with many stops
  measure slow.
- **The plot area is a general group clip.** `Group::clip(rect)`, an
  animatable rectangle, the first optional set. Charts turn it on, but
  it is not chart-specific: code windows and wipes use it too. A draw-on is
  a clip whose width animates, which reveals the line and its area
  together. The sink gains `push_clip`/`pop_clip`. Vello uses a clip layer.
- **The wgpu backend clips per item, as zgui, GPUI and WebRender do.**
  Layering reorders items, so instead of push and pop markers each item
  carries the chain of clips open around it. A chain is an entry in a
  per-frame table if it is a screen rectangle (every clip aligned with
  the screen, any translate and scale, narrows it) and at most one box
  at any angle, with a radius per corner, or a mask. The instance holds its entry in the
  spare high 16 bits of `shape`; the fragment shader multiplies by the
  pixel's exact coverage of the rectangle, so a wipe's edge moves
  smoothly between pixels, and by the antialiased coverage of the box,
  tested in the box's own space through the inverse of its transform.
  Shapes in entry 0, no clip, skip both. Any other chain (a path, or a
  second turned or rounded box or mask) sends only its items to Vello, which
  pushes the chain's clips; browsers draw such clips into a mask, which
  we can add when they become common. Not scissor rectangles: they cut on
  whole pixels and split a run into one draw per clip.
- **Clip for edges, culling for cost.** The clip keeps joins and stroke
  width from spilling past the plot. Line and area builders separately
  process only the visible window (binary search, interpolated end
  points), so a zoomed view doesn't rebuild the whole series.

## Steps

Each step is one or more focused commits, verified on its own. Estimated
sizes are lines of Rust (code / tests), before writing. Where a step
lands is in brackets: [chart] is `crates/scenery_chart`, [canvas] is
`scenery_motiongfx::canvas`. When a step is done, tick it and add a
"Done (date):" note saying what landed, what changed from the plan, and
any measurement, as the earlier steps do.

1. [x] **Filled paths** (~60 / 60). A `fill` on `scenery_2d::Path` and its
   canvas builder. `Sink::path` already takes a fill. Done 2026-12-06:
   `Path` shares `fill` with the other filled kinds (setter, `fill_to`,
   `Fillable`); its row grew from 56 to 72 bytes, the one colour every
   filled kind stores.
2. [x] **Gradient fills** (~200 / 100). `Fill` in `scenery_render`, a
   `gradient` field and setter on filled kinds. Vello, Vello CPU and the
   display list support it; the wgpu backend sends gradient-filled items
   to Vello until 2b. Done 2026-12-06: opacity multiplies the stops (a
   copy only while fading); rows grew by 8 bytes (rectangle 96, circle 56,
   triangle 80, path 80).
3. [x] **Optional sets and the group clip** (~500 / 200). Sparse sets keyed
   by node that follow removal, track changes and can be animated; the
   clip as their first user, with `push_clip`/`pop_clip` through the sink,
   display list and every backend. Done 2026-12-06: `NodeSet` in
   scenery_2d, `World::set_clip`, the painter's clip spans over the drawing
   order, and `Group::clip(rect)` with `group.clip()` to animate. A clip is
   created when the group is added; animating one a group wasn't built
   with does nothing. The wgpu backend draws a frame with any clip through
   Vello for now (3c).
3b. [x] **Gradients in an optional set** (~100 / 50). Rows back to their
   old sizes; callgrind A/B of the painter against the inline field.
   Done 2026-12-06: rows are 88/48/72/72 bytes again, and any filled
   shape can be given a gradient by the timeline, not only one built with
   it. Painting skips the per-object slot lookup while no node has a
   gradient. Callgrind, scenes without gradients, against the inline
   field: paint instructions +0.0% (flat 10k), +0.3% (nested 10k), −0.2%
   (1k active of 100k); memory accesses +0.4%, from the gradient pointer
   in each drawn object; churn −2.6% (smaller rows to move). The first
   attempt, looking the slot up for every object, cost +1.0–1.5%.
3c. [x] **Clips in wgpu** (~200 / 100). Done 2026-12-07: each item
   carries its clip chain through layering; aligned chains are entries in
   the shape pipeline's clip table, turned ones sent their items to Vello
   with the chain's layers (until 3d); an item wholly inside an aligned clip is
   drawn unclipped. `tests/against_vello.rs` compares nested, fractional
   and turned clips; its scenes with Vello runs over shapes now really
   are split (the renderer had been drawing them with Vello alone, so the
   comparison was Vello against itself). Frame bench, 2k bars under a
   plot clip on an RTX 3080: 0.73 ms CPU and 1.21 ms per frame, against
   1.28 ms and 1.31 ms with Vello alone, which every clipped frame was
   before.
2b. [x] **Instanced gradients in wgpu** (~200 / 100). The gradient
   table, the instance flag and the shader evaluation for rectangles and
   circles; `tests/against_vello.rs` covers them. Done 2026-12-07: linear,
   concentric radial and sweep gradients with every extend mode and both
   alpha spaces; radial gradients between two centres still go to Vello.
   Stops interpolate in sRGB, as Vello 0.11's do whatever the colour
   space asks. Two differences from Vello, both ours the correct one: we
   sample at pixel centres (Vello at corners, half a pixel off), and a
   linear gradient's bands tilt under a non-uniform scale (Vello keeps
   them square to the gradient's line on screen). Frame bench, 10k shapes
   with a gradient background and 100 gradient cards on an RTX 3080:
   0.79 ms per frame, against 4.06 ms when the gradients go to Vello
   (which made the frame fall back to Vello alone) and 0.76 ms with no
   gradients.
3d. [x] **Clip shapes**. Done 2026-12-07: `push_clip`
   takes a `ClipShape`, a rounded rectangle or a path, through the
   display list and every backend; Vello CPU clips to a rectangle with
   no radius directly and to anything else as a path. In scenery_2d a
   `Clip` has a corner radius and a `ClipPath` (a second optional set,
   CSS's `clip-path` beside `overflow` and `border-radius`) intersects
   with it; the canvas adds `Group::clip_radius` and `Group::clip_path`,
   fixed, bound or animated like `Group::clip`. The wgpu backend draws
   turned and rounded clips itself (see the decision above);
   `tests/against_vello.rs` adds a turned rounded clip with an aligned
   one inside it, and a path clip. Frame bench, 2k bars on an RTX 3080
   inside a slightly turned clip: 0.61 ms CPU and 1.11 ms per frame,
   against 1.36 ms and 1.36 ms when the clip sent them to Vello; with
   round corners the same; under an aligned clip or none, unchanged.
4. [x] **Numeric scales** (~400 / 300) [chart, creates the crate]. A `scale` module: `Linear`, `Log`,
   `Pow`/`Sqrt`; `nice`, `ticks(count)` matching d3-array's
   `tickIncrement`, and number formatting by closure plus a few presets
   (currency, SI, percent). Ticks are written into a caller's `Vec`.
   Done 2026-12-07: `crates/scenery_chart` with `Linear`, `Pow` (and
   `sqrt`) and `Log` (any base, negative domains, D3's every-multiple
   ticks and its rule for which log ticks get labels); the free functions
   `ticks`, `tick_increment`, `tick_step` and `nice`; and `NumberFormat`
   (fixed, percent, SI per value or shared prefix, currency, grouping,
   trim, D3's U+2212 minus) with `tick_format` filling precision from
   the step. Counts are `f64`, since plot length over spacing is
   fractional. No `Scale` trait yet: step 7's `Axis` decides what it
   needs. Every expected value in the tests came from D3 (d3-array 3.2,
   d3-scale 4.0, d3-format 3.1) run in Node; D3's `nice` keeps the
   domain unless the step settles, which a guess had got wrong. The aim
   is D3's behaviour, not its exact output (decided 2026-12-07): no
   precision means whole numbers (D3: six decimals), and exact halves
   round to even as Rust formats them (JavaScript rounds them up; the
   first version emulated that and was removed). About 1,140 lines of
   code with its docs and 400 of tests, over the estimate mostly in docs.
5. [x] **Line and area builders** (~300 / 200) [chart; the canvas's
   `Axes::smooth_line` then calls it]. Linear, monotone (moved
   from `Axes::smooth_line`), step and natural curves; `defined` gaps; an
   area between a baseline and a top; refilling an existing `BezPath`.
   Done 2026-12-07: `Lines` with `Curve::{Linear, MonotoneX, Natural,
   Step, StepBefore, StepAfter}`; `line` and `area` take points as
   `Option`s (or plain points), a `None` breaking the run, and refill the
   caller's path. The builder keeps its run and spline buffers, so a
   rebuild allocates nothing once warm (tested). Every curve, as a line
   and an area, with gaps and repeated points, matched d3-shape 3.2's
   paths on the first run. `Axes::smooth_line` now draws through it,
   taking D3's one-sided end tangents instead of the old secant ones;
   its tests, overshoot included, still pass. Areas are `AreaPoint
   { top, base }` samples, `AreaPoint::vertical(x, top, base)` for the
   usual case. About 410 lines of code with docs and 280 of tests.
6. [x] **Series helpers** (~150 / 120) [chart]. Visible window with interpolated
   ends, extent over a range, min-max decimation per pixel column (M4)
   for series much longer than the plot is wide.
   Done 2026-12-07: `Series` borrows `&[Point]` in increasing x (checked
   on construction) with `window(range)`, an iterator of the interpolated
   start, the samples strictly inside and the interpolated end, as the
   NVDA scene's `visibleSamples` (the range is limited to the data, and
   empty beyond it); `y_at`, `span`, `extent(range)`, and
   `decimate(range, columns, out)` keeping each pixel column's first,
   lowest, highest and last sample (M4). Gaps aren't modelled: a series
   with missing samples goes through `Lines` directly. The NVDA scene's
   ceiling, an average of extents over widened windows, is left for
   `fit_ceiling` in step 10. About 220 lines of code with docs and 100
   of tests.
7. [x] **`Axis` and `Plot`, fixed domains** (~350 / 150) [canvas, tick
   geometry in chart if it needs no nodes]. `Axis` holds a
   scale, a side, ticks and a formatter, and builds one path for grid lines
   and one for tick marks, plus labels. `Plot` sizes and clips the area.
   `Axes` remains the function-plotting convenience with explicit tick
   spacing; its API stays unchanged. `Plot` uses scales, and `Axis`
   picks ticks and formats their labels through the scale.
   Done (2026-12-07): `Scale` over `Linear`, `Pow` and `Log`, with
   precision-aware labels and each scale's default format; `Plot` maps
   points, supplies a clipped group and builds lines and areas through
   `Lines`; `Axis` draws each of the four sides as separate line, tick
   and grid paths and text labels. All coordinates are plot-local, y up;
   place the parts under a group to move the chart. Labels use the top
   of a text block and its alignment. Vectors implement `Insert`, so
   labels add directly under a parent. Scales and curves are imported
   from `scenery_chart`. Tests cover each side, reversed ranges, label
   strings and placement, gaps, clips, insertion and side misuse; new
   numeric expectations were generated with D3 in Node. `Axes` retains
   its existing implementation and tests: its function fitting and
   ticks through zero differ from the scale-driven plot's edge axes.
   Workspace formatting, both Clippy configurations, all-features tests
   and strict rustdoc passed. All-targets tests include headless examples
   and GPU comparisons; the all-features run passed with tests serialized
   (`RUST_TEST_THREADS=1`) after a parallel GPU run stalled.
8. [x] **Time scale** (~450 / 250) [chart], behind a `time` feature
   using `jiff`.
   UTC calendar ticks (year, quarter, month, week, day, hour) and D3's
   multi-scale labels (`2007`, `Mar 2007`, `14 Mar`).
   Done (2026-12-07): `Time` implements `Scale` over Unix milliseconds,
   so existing `Plot`, `Axis`, `Series` and numeric signals share its
   coordinates. Calendar ticks and `nice` follow D3's `scaleUtc`, from
   milliseconds to multi-year intervals, including Sunday weeks,
   epoch-aligned two-day ticks, quarters and reversed domains. `TimeFormat`
   defaults to D3's per-tick boundary formats (`March`, `Wed 14`); validated
   Jiff strftime patterns supply contextual labels such as `%b %Y` and
   `%d %b`. Jiff has only its `std` feature enabled, with no timezone
   database; calendar operations are limited to its supported years
   -9999 through 9999. Mapping and inversion retain fractional
   milliseconds rather than copying JavaScript's Date rounding.
   Verified workspace formatting, default/all-features Clippy and tests
   (GPU tests serialized), the audio feature matrix and strict rustdoc.
   The lockfile is resolved without the local checkout patches.
9. [x] **Animated domains and planned ticks** (~300 / 200) [canvas].
   Domains from signals, rebuilt through `bind_mut`; the tick planner
   with timed and density presence and the look closure (see the
   decision above).
   Done (2026-12-07): `Plot::follow` consumes a source of plots;
   `Axis::follow` consumes a source of scales. These typed descriptions
   keep fixed plots on their existing path. Animated paths refill their
   geometry through mutable bindings, culling the ordered series to its
   visible window. Animated axes retain one grid/mark/label per planned
   value/label identity. Timed quintic fades follow the supplied scene's
   `planTicks`; density presence uses the coarsest planned level per value,
   with one stable label. `Tick` exposes value, label, presence, level and
   spacing; a `TickLook` builder controls colours, widths and independent
   line/label opacity. Separate grid and label clips support axis strips.

   A private compile hook samples the actual baked MotionGfx timeline and
   existing bindings (120 Hz, capped at 2,400 intervals), after simulations
   are prepared. It records scale values temporarily to discover tick
   lifetimes, creates retained nodes, and lays their labels out. It adds no
   public planning API, timeline, scheduling rules or sampling-time nodes;
   scenes without animated axes do not run the pass. This phase is later
   than `prepare_with`, which runs before the timeline exists. Backward
   seeks, zero-duration scenes, density independence, tick fades against
   the supplied TypeScript run in Node, and fixed stroke widths are tested.
   Workspace formatting, default/all-features Clippy, tests, headless
   examples, the audio feature matrix and strict rustdoc passed. GPU
   tests ran serially.
10. [x] **Zoom** (~150 / 120) [chart]. `ZoomPath` (van Wijk–Nuij) for 1D domains
    and 2D views, so the camera can use it; `fit_ceiling` for a moving
    window. Add a separate `zoom_path` example, keeping `camera_zoom`
    unchanged (agreed 2026-12-07).
    Done (2026-12-07), before step 9 as agreed: `ZoomPath::new` for x
    domains and `view` for 2D `ZoomView` values with named `center` and
    `width` fields, with `at`, `view_at` and D3's suggested duration.
    Centred zooms, pans,
    reverse paths, extrapolation and timestamp-sized coordinates are
    tested against `interpolateZoom` run in Node. Normalised parameters,
    `asinh` and logarithmic hyperbolic functions keep long pans finite.
    The new `zoom_path` example drives its camera's position and scale
    from one progress signal and a shared computed view, including the
    return leg. `camera_zoom` retains its original animation.

    `fit_ceiling` is our fitting policy, not a D3 primitive: 128 progress
    intervals conservatively cover every visited x window, including
    a pan's pullback. Each knot averages maxima over widening progress
    neighbourhoods, anticipating peaks while remaining above both
    adjacent intervals' data. Headroom is a fraction of the maximum's
    absolute value. The result is optional when coverage lacks data;
    `Ceiling` is `Clone`, sharing one fixed table, rather than `Copy`.
    It samples without reading the series and holds endpoint heights
    outside progress 0–1. The bound applies to linear interpolation;
    curves that overshoot need extra room. Narrow-spike tests check
    between knots, in both directions. `ZoomPath` is 80 bytes and
    `Ceiling` one pointer, with one shared allocation for its 129 heights.
    Verified workspace formatting, default/all-features Clippy and tests,
    the new example's headless seeks, the audio feature matrix and strict
    rustdoc. GPU tests ran serially. No windows were visually checked and
    audio was not heard.
11. [x] **Stock chart example**. Port the NVDA scene to
    `scenery_examples` and compare frames with the Canvas Commons
    render. It should come to about 150–200 lines.
    Done (2026-12-07): `nvidia_stock` in `scenery_examples`, with the
    supplied CSV (1,441 observations), editorial frame, original colours,
    date labels, reveal, 2007 focus, holds and return timing. The camera
    stays fixed: the plot's date and price scales animate, and all text,
    grid and line widths remain in canvas units. The stock line uses
    straight segments, as the source does; its gradient area has no stroke.
    Text uses the embedded Fira Sans, native y-up positions and shared
    `TextStyle` settings. There is no source-coordinate wrapper or system
    font loading. The source-specific CSV reader lives beside the asset in
    `data/nvda.rs`; the scene only asks for chronological price points.

    Reading the actual source exposed a more specific price-fitting policy
    than the step 10 generic conservative table. `fit_price_ceiling` and
    the small `Copy` `PriceCeiling` now implement that positive-price policy:
    exact endpoint headroom, inverse-height interpolation constrained by
    sampled visible maxima, and a multiplicative envelope over taller
    intervening peaks. The generic `fit_ceiling` retains its conservative
    interval guarantee. Library tests use outputs from the supplied
    TypeScript run in Node and check containment across zoom paths.

    Captured and visually compared the same five 1920×1080 checkpoints
    (reveal, all-time, mid-zoom, focus, returned) against the source's
    `output/verification` PNGs. Geometry, tick labels and timing agree;
    typography uses Scenery's default font rather than reproducing Arial.
    Gradient rounding also differs slightly between Canvas Commons and
    Vello CPU. The default-font all-time and focus frames were also checked
    offline after simplifying the example. Example-specific tests and capture
    scaffolding have been removed; correctness tests belong in the library.
    No live windows were visually checked; audio was not heard.
    The original implementation passed workspace checks. Subsequent example
    edits use focused compilation and formatting checks. The pre-existing
    local-override lockfile changes are preserved and excluded from these commits.

About 3,100 lines of code and 1,750 of tests in all; roughly 250 lines of
today's `axes.rs` move rather than grow. Steps 1–3 are independent of
4–6, which can be done in parallel with them. Step 7 needs 4 and 5; 9
needs 7; 11 needs everything.

## Later

Band and point scales with bar builders, legends, pie and donut charts
(the wedge geometry exists), scene controls in `zgui_editor`.

A clip from a node's own shape, as Motion Canvas's `clip` on a `Rect`
and CSS's `overflow: hidden` clip: a rectangle's children clipped to its
size, anchor and radius, the rectangle itself unclipped so its stroke
stays whole. For cards and code windows with visible rounded
backgrounds; charts don't need it, since the NVDA scene's four clips
(plot, date and price strips, reveal) are all invisible rectangles,
which `Group::clip` covers.

Reveal an area with a clip, not a trim: a trimmed path's fill is the
drawn part closed straight back to its start, and an area's outline
returns to its starting x, so `Trim::X` measures it by length.

An area above a baseline needs no general tessellator: it is a strip of
quads, one per sample interval, from the baseline up to the line. If a
chart's Vello run shows up in measurements, the wgpu backend could draw
areas as such a kind, with edge smoothing along the top only. Not before
it is measured.

## Picking this up

For whoever continues this plan, person or agent:

- Read `AGENTS.md` (verification commands, commit rules) and the
  decisions above; they were settled with the user, so don't reopen them
  without a reason the decision didn't consider.
- Work one step at a time, in order unless the step list says otherwise.
  Commit each finished, verified step in focused commits on `main`; never
  push. Then tick the step here with its "Done" note in the same commit.
- Maths in [chart] is checked against D3: compute the expected values
  with D3 (d3-array, d3-scale, d3-shape, d3-time) and paste them into the
  tests with the D3 call that produced them in a comment. Run D3 rather
  than recalling its output: several remembered values were wrong.
  Match D3's behaviour (which ticks, which precision), not its output to
  the last JavaScript quirk: Rust's rounding and formatting may differ. Node
  is installed; `npm install d3-array d3-scale d3-format d3-shape d3-time`
  in a scratch directory and write an `.mjs` script.
- Measure before claiming a speed-up: callgrind for CPU
  (`scripts/callgrind/ab.sh`), `scripts/bench.ps1 -p scenery_render_wgpu
  --bench frames` for GPU frames.
- The NVDA source was supplied at
  `C:/Files/Code/Web/motion-canvas/nvidia-stock`. Its `selectTicks`,
  `planTicks` and price fitting were run in Node for comparison. If that
  checkout is unavailable when revisiting the port, ask the user for it.


## LineChart authoring follow-up

Done (2026-12-08): public `LineChart`, `LineSeries`, `ChartView`,
`ChartAxis`, scale adapters and ordinary legend components. Fixed and
reactive domain inputs share the builder API. `reveal()` is a data-x
property, `view()` exposes both domains, and `zoom_to` (now `zoom().to`) composes with
existing timing, easing, overlap checks and backward seeks. The optional
`fit_y(baseline, headroom)` reuses the existing price fit; multiple
series share a mathematical upper envelope. Fitting covers linear data;
spline overshoot needs extra allowance, and fitted transitions require
positive data coverage. Planned axis styles have fixed layout inputs.

The original low-level `Plot`, `Axis`, `AnimatedPlot` and `Axes` APIs
remain available. Maths gained named `Domain` bounds and `upper_envelope`;
there is no dependency from `scenery_chart` to the authoring layer.
The NVDA example now declares one chart and animates its public controls,
including a separately accessible area-opacity animation. No new example
tests or capture scaffolding are retained. Offline frames were captured
using a temporary program. The view state is 40 bytes and a series
builder is 248 bytes on this Windows x64 build; data and fitted transition
storage are shared, and area nodes only exist when a fill is configured.

Focused verification passed: formatting, default/all-feature Clippy and tests
for the two changed libraries, their all-feature doctests and strict rustdoc,
and NVDA's default compile/all-feature Clippy checks. Fourteen authoring
integration tests cover direct and fitted motion, shared sources, conflicts,
legends and backward seeks; four mathematical tests cover domains/envelopes.
The all-time, focus and mid-zoom CPU frames were visually checked. No live
window was checked and audio was not heard. No repository-wide checks ran.


### LineChart cleanup

Done (2026-12-08): replaced the new Domain wrapper with standard Rust
ranges, removing its fixed/signal/computed conversion layer. A shared private
configuration moves unchanged between scale setters. Axis assembly and series
rendering now live in focused modules; chart insertion reuses them and computes
data bounds once. Reveal clipping also supplies the plot boundary, so marks
share one clip group. Existing low-level chart utilities remain available.

Domain interpolation clamps spring progress to preserve increasing bounds.
Area baselines must map to a finite y coordinate before geometry is created.
Fitted zooms without coverage return collected target-preparation errors from
try_compile, including the requested range and caller location. Preparation
uses the existing compilation cache and timeline baking; it adds no evaluator.
The contextual transition payload remains private in ChartView because core's
interpolator is a function pointer; sampling needs access to the baked path.
(Superseded 2026-12-11: zooms and follows prepare their paths through core's
`with_prepared_interp`; `ChartView` no longer carries a payload.)

Scene::register_signal remains public for component construction; the
CompileContext counterpart is crate-private for animation lowering. Both use
the same existing signal storage.

Cleanup verification passed for scenery_chart and scenery_motiongfx: default
and all-feature tests, default/all-feature Clippy, all-feature doctests, strict
rustdoc and formatting. The NVIDIA example compiled with default features and
passed all-feature Clippy. Seventeen chart integration tests include regressions
for spring inversion, invalid log baselines and multiple fitting errors with
caller locations. No example tests were added, no workspace checks ran, and no
new offline frames or live windows were checked for this cleanup.


### Tick bounds fades

Superseded by [plot edges by position](#plot-edges-by-position-2026-12-12).

Done (2026-12-08): bounds now contribute to planned tick lifetimes rather than
switching visibility off at the mapped anchor. Exit fades finish at the sampled
boundary crossing, including when a density fade is already running; entry
fades start at arrival. Spacing-based density uses the same retained span
storage for bounds visits. Sampling deactivates ticks at zero presence. No
playback-triggered actions or new public settings are involved. The regression
covers timed/density modes, entry/exit, retained node counts and backward seeks.


### Retained axis work

Done (2026-12-08): dependency-proven static scales plan from one sample. A
cached computed fade clock stops tick work during holds and is disconnected
from time when there are no transitions. A private retained candidate index
uses the existing baked lifetimes, merges overlapping fade visits and updates
its set when a boundary is crossed, including backward seeks. Zero-presence
ticks skip mapping, styling and object writes; departure deactivates them once.
No public configuration or alternate animation evaluator was introduced.

Tests cover static computations, indirect bound properties, time-driven scales,
returning zooms, fades after scale motion stops, zero-duration fades, holds,
overlapping visits and storage capacity during seeks. Instruction measurements
and compilation/storage tradeoffs are in [chart-retained-performance.md](chart-retained-performance.md).


### Following a stock through time

Done (2026-12-08): added the separate nvidia_stock_follow example with the same
CSV loader and visual styling. A point signal drives reveal, a tip marker and
the current quote; ordinary x/y domain actions follow the chronology with a
roughly four-year window: the tip starts at the left and the window stays still
until it reaches the right. The zero-based y domain expands with the revealed
record high and holds through declines, keeping early prices legible. Ordinary
domain animations expand to the full view
without exposing future dates; fitted zoom_to (now `zoom().to`) then provides the 2007 focus,
followed by ordinary domain animations back to the overview. No authoring-library changes or permanent example tests were
needed. The existing nvidia_stock example is unchanged. Offline CPU frames
were inspected and a backward seek reproduced identical pixels. The temporary
capture program was removed. Example-only compile, Clippy and formatting checks
were used; no workspace checks, live window or audio playback were performed.


Done (2026-12-09): added `LineChartHandle::follow()` and renamed
`fit_y_from` to `fit_y`. Follow lowers to reveal and whole-view actions with
one shared timing: no group-clock change, permanent domain binding or
per-observation clip schedule. It captures the current reveal/view during
baking, uses the view as its window, and defaults to staying still until an
edge is reached. An explicit anchor fixes the endpoint's visual fraction
of the plot; an initially mismatched anchor is a collected compilation error.
Optional follow fitting queries prepared prefix maxima across all series;
it holds through dips, retracts with a backwards reveal, and blends from a
differing initial y domain. Zoom fitting remains independently configured
on the chart. Both transitions share the existing view interpolation hook.
(Superseded 2026-12-11: a follow is one prepared change of the whole view,
reveal included; see "Prepared view paths".)

`SeriesSampler` owns shared validated observations, exposes borrowed Series
queries and builds a `PrefixMaximum` table only when requested. The series
handle's `point_at` computed source drives ordinary markers/readouts.
`Scale::invert` delegates to the existing scale inverses so anchoring works
in visual coordinates on linear, time, power and logarithmic x scales.
The NVDA following example now uses one cubic-eased follow and samples its
tip/quote from reveal. Library regressions cover partial starts, reverse
following, returns, interruption, multi-series running highs, anchors and
shuffled seeks through a later contextual zoom and direct domain return.

Focused verification passed for scenery_chart and scenery_motiongfx:
default/all-feature Clippy, all-target/all-feature tests, all-feature doctests,
no-default-feature authoring tests, formatting and warning-free rustdoc.
Both NVDA examples passed Clippy. Five offline CPU frames spanning the new
follow and later contextual zoom matched byte for byte after backward seeks;
the follow and focus captures were visually inspected. No live window or
audio playback was checked. No workspace-wide checks or permanent example
tests were added. Windows x64 sizes: ChartView 48 bytes, Follow 48,
SeriesSampler 16, PrefixMaximum 32 and LineSeries 248. The temporary capture
program was removed. This change makes no measured performance claim.

## Contextual zoom as a value (2026-12-11)

Superseded in part by [the chart API pass](#chart-api-pass-2026-12-12):
zooms are direct by default, refit y only with `.fit_y()`, and no longer
read or bind as the x domain.

`chart.zoom()` replaces `zoom_to(range)`. It returns a `Zoom`: the x domain
as a value, like the other accessors, so it animates with every `Animate`
method, reads as a source and binds as the x domain. Its path settings come
before the change, since they describe the zoom rather than its timing:

```rust
chart.zoom().to(winter).over(ms(1500))
chart.zoom().curvature(0.0).to(full)     // pan directly
chart.zoom().unbounded().to(detail)      // let a pan pull back past the data
```

- **Curvature** is D3's `interpolateZoom.rho`, √2 by default. `ZoomPath`
  solves the van Wijk–Nuij arc for any `rho` (checked against
  d3-interpolate 3.0.2 at 1 and 0.5); 0 zooms about the point both views
  show at the same place, with the scale changing at a steady rate. D3 has
  no direct mode, and the arc does not tend to it as `rho` shrinks.
- **Direct zooms keep shared edges still (2026-12-12).** The first direct
  mode moved the centre linearly and the width geometrically. Zooming
  0..100 into 0..20 then pushed the left edge right by 7.6 and back, and a
  chart's bounded zoom took that path whenever the arc left the data (every
  curvature does here, down to 0.1). Now the centre covers the fraction of
  its distance that the width covers of its change,
  `expm1(t·ln r) / expm1(ln r)`: every edge moves monotonically between its
  ends, a shared edge stays put, and views of one width still pan linearly.
  D3's tiny-displacement case (under 1e-6) differs from its linear centre
  by less than that displacement.
- **Exact ends (2026-12-12).** Worked out from a centre and width, a
  millisecond domain's edge lands a rounding error either side of where
  it started, so a tick on the edge was planned out and back in (fading
  each time) and a label formatting Jan 1 read Dec 31 for a frame.
  `ZoomPath` keeps both x domains (120 bytes, from 88) and returns them
  exactly at 0 and 1, and a direct zoom moves each edge straight between
  its ends, so a shared edge doesn't move at all. Tick planning also
  counts a tick within 1e-6 canvas units of an edge as inside, for
  domains animated onto an edge by other means.
- **Bounds.** A chart's zoom stays over the data's x range (and its own two
  ends). `ZoomPath::within` keeps the requested curvature if the path fits,
  otherwise bisects (20 steps) for the largest that does; each check samples
  the path's edges 64 times and refines each extreme by golden-section
  search. A direct path always fits, since a geometric width never exceeds
  the linear one. This runs once per bake. Zooming out from a detail that
  shares an edge with the data (Jan–Mar of a year) has no fitting arc, so
  it pans directly.
- **Prepared, not planned in the value.** Zooms use core's
  `with_prepared_interp` through `lower_prepared_change`, which records the
  return along the same kind of path: the
  path (and fitted ceiling) is built from each clip's own start and end
  while baking, so returns and backward seeks need no plan matching. An
  invalid `to_with` result or missing fit coverage is a compile error at
  the change.
- `ChartViewHandle::zoom()` has no data, so it is unbounded and unfitted.
  `ZoomPath` grew by its curvature to 88 bytes (120 since its exact ends); its unused `duration()`
  was removed.

## Prepared view paths (2026-12-11)

Fitted zooms and follows no longer hide a plan in the view value. Before,
`ChartView` carried an `Arc<dyn ViewTransition>` and `interpolate_view`
guessed which plan to play by comparing views exactly, which needed a
hand-written `PartialEq` and could pick up a stale plan when a later
change started where a plan did (review finding 10). Follow also split
into reveal and view steps that passed the reveal's start through a
`Mutex` cache keyed by `SourceId`, relying on the reveal baking first
(finding 5).

Now each prepares its path from its own clip's start and end while
baking (`lower_prepared_change`), so:

- `ChartView` is `{ domains: { x, y }, reveal }` with derived equality,
  and views blend linearly when nothing else gives a path.
- The reveal lives in the view, so a follow is one change of one value:
  its path reads the reveal's start from the view it starts at. Its
  return retraces the follow from where the return ends; if an
  interruption left the view elsewhere, the difference fades out over the
  return. Follow progress is clamped, so a sprung follow settles without
  sampling past its data.
- Fitted zooms change `domains` only, so the reveal can still animate
  alongside them; unfitted zooms change x only, as before.
- The plot depends on `domains`, not the whole view, so frames that only
  move the reveal don't rebuild it.

Removed: `ChartView.transition`, `ViewTransition`, `ZoomTransition`,
`FollowTransition`'s trait impl, plan matching in `interpolate_view`,
`FollowStarts`, `FollowStep`'s two variants and `reveal_at`.
`LineChartHandle::reveal()` now returns a property of the view rather than
of a separate signal; it animates, reads and binds as before.

## Chart API pass (2026-12-12)

Zooming 0..100 into 0..20 exposed that the chart API had grown implicit
rules in several places: the zoom curve by default, y refitted whenever the
chart had `fit_y`, and a chart-wide `fit_y(baseline, headroom)` that also
set how follows fit. The pass makes each behaviour one named option and
groups settings by what they describe.

**Axes own their settings.** `ChartAxis` is a value holding an axis's
scale, range, ticks, labels and grid (Plotly's `xaxis`, Vega-Lite's
`scale` and `axis`, Highcharts' `xAxis`): `.x(ChartAxis::time()…)` replaces
`x_scale`, `x_domain` and the `x_axis(|axis| ..)` closure. A value rather
than the closure because the closure set the scale separately, and changing
the scale after configuring the axis dropped its format; a value can also
be shared between charts. Styling set on the chart (`grid`, `labels`)
applies to both axes unless an axis sets its own; range settings live only
on the axis, since x and y usually want different ones.

**Automatic ranges.** An axis's range is set (`.domain(..)`) or automatic:
the extent of all the data, widened to `.include(..)` values (Vega-Lite's
`zero`, Plotly's `tozero`), with `.padding(..)` beyond the data at each end
the data sets, and `.end_on_ticks()` (D3's `nice`) to widen it to ticks.
`baseline` and `headroom` were the y axis's include and padding under other
names. Y covers all the data by default, as in Plotly, Vega-Lite and
matplotlib: then no data is drawn off the plot unless something asks for
fitting. Fitting the first view (`LineChart::fit_y()`) is opt-in: by
default, a follow that starts on a narrow window, fitted, and later keeps y
would run its line off the top. Ending on ticks rounds ranges fitted at one
moment (the first view, a zoom's end) and never a follow's continuous fit,
which would step.

**`fit_y()` is one switch with one meaning:** fit y to the data in view,
here. On the chart it applies to the first view, on a zoom or a follow
during that move; the y axis says how. A fitted range starts where the y
axis's automatic range over all the data would and pads above the highest
value in view, so fitting moves only the top (as before). Charting
libraries agree on a single yes/no for refitting y (ECharts' `filterMode`,
Highcharts' default), not a menu of modes; several modes were weighed here
and dropped.

**Zooms are direct by default.** A zoom within the current view has no
reason to detour, and a direct zoom can't leave the two views' span, so
it needs no automatic bounds. `.smooth()` opts into the van Wijk–Nuij
path for jumps to distant data, kept over the data unless `.unbounded()`.
The view's domains animate as direct zooms too: the same views a straight
edge interpolation visits, paced so the scale changes at a steady rate
instead of rushing at the end of a large zoom. Their `.smooth()` returns a
`SmoothZoom` for one domain. `Zoom` no longer reads or binds as the x
domain, which `x_domain()` already does; `ChartViewHandle::zoom()` is gone.

**How a zoom refits y is a choice, `FitY`.** Fitting to whatever is in
view makes y wait for data to leave before following a zoom in: into
January–March, Madrid's July peak held y up for half the zoom, and the
ceiling first rose from 35.7 to 37.3. Moving y in step with x instead
clips peaks coming into view on a zoom out (back to the full year, by
about 4.5° as July arrives). Neither suits every chart, and no rule can
make a zoom out mirror a zoom in while never holding y up for leaving
data, since playing that zoom in backwards clips the arriving data. Making
the fix for the city chart the only rule changed the NVIDIA zooms, which
looked right fitting everything in view. So `fit_y()` keeps all the data
in view (`FitY::InView`, as before this pass; the NVIDIA frames
fingerprint the same as before it), and `fit_y_to(..)` picks another:

- `Arriving` covers the data in view except what the start shows and the
  end doesn't: zooming in, y comes down with x and the leaving peak is cut
  by up to about 2.5° on its way out; zooming out, it's `InView`. The
  city chart's winter zoom uses it.
- `Target` zooms y with x like a camera, regardless of the data: the
  height blends geometrically between the ends, which keeps pace with a
  direct zoom's width exactly, times the factor a smooth path pulls x
  back by.

`InView` and `Arriving` fit a ceiling (`PriceCeiling::between`, the
existing fit with its height function passed in) over the data they keep.
Where the views' own heights differ from the data's fit (y set by hand),
the difference blends away along the zoom rather than jumping on the
first frame. A method for the default and one taking the enum follow the
standard library's `sort`/`sort_by`: Rust has no default arguments, and
new modes become variants rather than methods.

**Follow** takes the same `.fit_y()` with the y axis's settings in place
of `fit_y(baseline, headroom)`, and still never fits data not yet drawn.

Data fitting stays lazy: the series' upper envelope is built the first
time anything fits, not for every chart.

## Plot edges by position (2026-12-12)

Revised by [Plot edges by mask](#plot-edges-by-mask-2026-12-12): the
position fade stays the default, over 16 units, and `Clip` became a
feathered `Window`.

Ticks used to enter and leave the plot by time: an exit fade was planned to
finish as the tick crossed the edge, an entry fade to start once it was in.
In the city chart that put two beats in each zoom. Zooming out to the full
year, the Dec tick lands on the right edge only on the zoom's last frame, so
its 440 ms fade ran after the chart had stopped. Zooming in, the same tick
crosses on the first moving frame, so it faded out before the view moved,
and Nov and 35 began fading at rest too. Timing around the crossing makes a
view look different depending on how it was reached, which is not how
moving a camera looks.

Now a mark anchored to an axis position shows by where it is. It's fully
shown inside the plot, on the edge included, and past the edge the chart's
`PlotEdge` decides: `Fade(width)` (the default, 24 canvas units) fades it
over a band, and `Clip(padding)` clips labels and tick marks to the plot
widened along the axis, like a window. Grid lines stay clipped to the plot
itself. The terms follow the usual split: the plot area holds the data and
always clips it, and the marks in the margins anchored to data positions
(tick labels and marks now, series tips later) are what the setting covers,
so it's one setting on the chart rather than an inner and outer overflow.

The axis still plans which ticks exist over the timeline, now within the
band (or the clip padding plus one tick spacing, so a clipped label is out
of the window before its node goes) past the edges. Ticks there come from
the scale widened by that reach, with the tick count scaled to keep the
plot's step; `Scale::with_domain` makes the widened scale. Crossing the
reach is a step in a tick's planned span; only ticks added or dropped as
spacing changes still fade over time. With the edge fade computed from the
tick's position each frame, a stopped view does no tick work at once,
rather than after its fades.

Measured with `scripts/callgrind/ab.sh plot-edge HEAD scripts/callgrind/charts …`
against the commit before (instructions, after vs before):

| Case | Change |
|---|---|
| compile: zoom, density | −1.9%, −1.2% |
| compile: many retained | −28.6% |
| forward, hold, seek: zoom and density axes | +3.4% to +5.1% |
| forward: many retained | +86.1% |
| line chart: forward, seek | −0.5%, +1.5% |

Compiling no longer walks every track at every sample to cut exit fades
short. The many-retained case pans 10,000 units a second through a
100-unit view, so each tick is in view for about 10 ms, far shorter than a
fade: under the old rule its exit fade finished before its entry fade
began, and the axis drew nothing while it moved. Its profile shows the
added cost is ticks now positioned and styled where they are (`Scale::map`
runs about four times as often), about 5,400 instructions a frame for ten
or so ticks, rather than overhead on the same work. The few percent
elsewhere is the edge fade and the ticks in the band past each edge.

## Plot edges by mask (2026-12-12)

With feathered masks in the renderer ([render.md](render.md#masks-2026-12-12)),
the chart briefly replaced the position fade with a mask on the labels and
marks: the plot widened by half a tick spacing, feathered along the axis.
That was reverted as the default, for two reasons seen on the city chart:

- A view at rest showed parts of labels for ticks outside the domain (29 Dec
  and 06 Apr around a Jan–Apr view). A pixel window can't keep a label on
  the edge whole and hide one just past it, since both straddle the edge;
  only the tick's position can tell them apart.
- Ticks are planned as far out as a label can show through the window, a
  spacing and half the feather, against the fade's 16 units: axis sampling
  cost 14–18% more instructions, the line chart 3–4% (callgrind, against
  b26a9ab's chart code).

That matches common practice: D3, Vega and Highcharts show ticks for the
visible domain only and let edge labels overhang the plot, and cross-fade
ticks that come and go. Clipping the axis to a window is the scrolling
price chart's look, where the axis is a viewport onto a longer series.

So `PlotEdge` keeps both. `Fade(width)` stays the default, narrowed from
24 to 16 units so a tick just past the edge at rest is faint or gone.
`Window(feather)` replaces `Clip(padding)`: labels and marks show through
the plot widened by half a tick spacing (enough for a label on the edge),
feathered along the axis only, and `Window(0.0)` is the hard clip, painted
without layers. Its reach is a spacing and half the feather: the window's
half spacing, the band's outer half, and a label's half-width, which is
under half a spacing or labels would overlap. `ChartAxis::plot_edge`
overrides the chart's for one axis, resolved like `grid`. Grid lines stay
clipped to the plot either way. The window's extent across the axis came
down from 1e9 to 1e5 units, since the wgpu backend evaluates a soft edge in
f32.

Against the chart code before the masks (`scripts/callgrind/ab.sh
edge-window HEAD~1 scripts/callgrind/charts …`), the narrower default fade
plans fewer ticks past the edge: 0.2–0.75% fewer instructions compiling,
sampling and seeking the zoom and density axes and the line chart, and no
change elsewhere.

## Series tips (2026-12-12)

The city chart drew its tips as circles beside the chart, placed at the
reveal with `point_at` and faded out for each zoom, since nothing clipped
them: zooming into winter left them floating, faded, right of the plot.
Tips should behave as the line does when the view moves, staying on it and
leaving the plot with it.

`LineSeries::start_tip` and `end_tip` take the `Tip` lines and paths use,
and each tip is a plain `Circle`, `Triangle` or `Chevron` styled from the
series. A tip should sit on its value, so a dot on the last tick is
centred on the plot's edge and overhangs it. Three designs were tried:

- Lines clipped to the plot, tips in a layer above clipped to the plot
  grown by the largest tip. As a tip's point left the plot, the line was
  cut at the edge and the dot drawn at its point a few units past it, with
  a gap between them.
- One clip for both, with the x range inset by the tip's reach so a
  resting dot fits inside the plot. Correct, but the dot no longer sits on
  its tick, and the plot gains an empty margin past the data.
- One clip for both, grown past each edge by each tip's reach less how
  far its centre is from that edge. Kept: a tip centred on the edge is
  whole, one leaving shrinks out at the rate it moves, and the line only
  shows past the edge under it, so the two stay joined and reach nothing
  together. A tip far from an edge leaves no room there, so the line never
  runs past the plot elsewhere.

So each tipped series is a group holding its line, then its tips, with
that clip. The line can't also take the reveal's clip, so it ends at the
reveal by its geometry: the binding keeps the visible curve, rebuilt only
when the plot changes, and writes the line as its prefix up to the reveal.
The same binding places the tips and sets the group's clip. Areas stay in
the plot's reveal-clipped layer. A tip sits where the drawn curve reaches
its x, found by halving over the segments (chart lines run one way in x)
and then within the segment, since `point_at` interpolates the data
linearly and drifts off a smoothed curve. Past the drawn window it sits
where the data puts it, off the plot.

The binding is made after the line and its tips are added, so insertion
order puts the tips over the line. The tips are drawn in the series'
colour without an outline; the city example's old circles had a ring in
the background colour.

Measured with `scripts/callgrind/ab.sh` on the charts harness, whose line
chart (two 500-sample series) follows its reveal and zooms out over 180
frames, so the plot and reveal change every frame: a chart without tips is
unchanged, and with an end dot on each series it costs 11.6% more
instructions forward and 10.6% seeking, about 5,900 a frame. Copying the
line's prefix is a third of that; separately clipped tips cost 3.5%. The
first version of the tips cost 48% more: scanning the window for the tip's
segment, rather than halving, cost 31 points, and checking the data's
order every frame (`Series::new`) another 14, so a tip now checks the data
only when it is past the window. Redrawing the line made the same check
until `Series::from_sorted` replaced it there: 13.6% fewer instructions
forward and 12.5% fewer seeking without tips. Copying the prefix through a reused
buffer or into a fresh `Arc` each frame cost more, not less.

**Animating tips.** `LineSeriesHandle::tips` are `SeriesTip` handles
offering only what the chart leaves alone: scale, opacity and whether the
tip is active. Position and rotation are the binding's, so a handle that
animated them would be overwritten every frame. The binding owns each
tip's whole transform, so a timeline animating its scale makes the binding
run again after it, keeping the scale and replacing the position: while a
tip's scale animates with the view still, that costs one binding run a
frame. The clip's room for a tip is its reach at its current scale, but
never less than half the line's width, the line's end under it; that's one
multiply in a binding that already holds the transform. An effect around a
tip, such as a ripple, is an object added under it (`scene.add_to(tip,
..)`), which moves and turns with it and animates on its own; the clip
makes no room for it, so near the plot's edge it is cut there, as anything
leaving the plot is.

## Kept ticks (2026-12-13)

An axis's ticks were always contextual: re-chosen from the current view at
a spacing, so zooming fades steps in and out. A chart that zooms a little,
or whose ticks mean something (every 10 years, at a threshold), wants
them kept. `ChartAxis::ticks(Ticks)` replaces `spacing(px)` with four
choices: `spacing(px)` (contextual, the default at 100), `fixed(px)` (the
step the starting view takes at that spacing, then kept), `every(step)` and
`at(values)`, as D3's `tickValues`. A step is the scale's own type,
`Scale::Step`: a number on linear and power scales, a `LogStep` on log
scales and an `Interval` on time scales, which was the time scale's private
calendar interval made public with constructors from seconds to years.

Kept ticks are planned through the same tracks as contextual ones, keyed by
value and label, so they enter and leave the plot by position as before.
Their labels are formatted once from the starting view and step
(`Scale::step_labels`), so a label never changes while its tick is shown.
Nothing fades kept ticks as they crowd: a large zoom out with kept ticks
crowds them by design, and wants spacing instead; a crowding fade was
weighed and dropped as an option nothing else needs. `end_on_ticks` with
kept ticks ends on the nearest kept tick past each end, looked for over
three times the range, and leaves an end with none past it.

## Grids (2026-12-13)

`Grid` is a coordinate space more than a chart: a frame fixed on the canvas,
a view of the cells inside it, lines, and a group holding what a scene places
in cell units. It shares the chart's view: a `ChartView`, so per-axis zooms,
smooth zooms and `within` work unchanged, and `grid.zoom()` moves both axes as
one `(columns, rows)` value, each along its own path, bounded to the grid by
default so a smooth zoom's pull-back never shows past its edges
(`.unbounded()` lifts it). It plans nothing, unlike an axis: lines are a
function of the view, rebuilt as a path per level when it changes, so a grid
needs no tick tracks.

Lines are a `GridLines`, not the chart's `Ticks`. Grids shared only the name:
they resolve every choice themselves at powers of two cells, have no labels,
and need modes axes don't. Each mode is its own constructor, so no combination
of settings is invalid:

| Mode | Levels | Opacity of finer levels |
|---|---|---|
| `every(cells)` | 1, kept | - |
| `divided(cells, parts)` | 2, kept (manim's number plane) | constant 0.35 |
| `adaptive(spacing)` | 2, re-stepped | 0 at half the spacing apart, 1 at the spacing |
| `layered(spacing)` | 3, re-stepped (Desmos, Blender) | 0 at a quarter, 0.5 at half, 1 at the spacing |

Opacity follows the logarithm of a level's spacing on screen,
`clamp(log2(apart * 2^depth / spacing) / depth, 0, 1)`, since zooming is
multiplicative: a linear ramp spends most of its change near the far end.
Layered lines at zooms a power of two apart look the same.

`border(color, width)` outlines the grid's own edge, which moves with the
view. A frame outline, or a rounded frame, is composition instead: the grid
under a group with a rounded clip, and a stroked rectangle beside it, as the
example does. A built-in frame style would duplicate both.

There is no cell size to set. A cell's size on screen follows from the frame
and the view, which fits into the frame without stretching cells, so
animating anything that changes it is a zoom of the view, and everything on
the cells follows: they sit under one group whose transform is the view's
mapping. Placed in cell units, strokes would scale with it, a 3-unit route
becoming 3 cells wide, so the group sets fixed strokes, which its children
inherit (see [scenery-2d.md](scenery-2d.md)).

Cell units count rows down from the top, as grids and boards do; canvas y
points up, so `GridHandle::center` and `point` convert. Re-stepped lines nest
at powers of two cells, so every level splits the one above it exactly and
lines stay aligned to cells at any zoom. Moving or scaling the whole grid,
frame included, is its `frame()` group, or a camera.

Not done yet: warping. Manim's `ApplyPointwiseFunction` and `Homotopy` bend
grids by cutting lines into short pieces and moving every point through a
function. Here it would be a path setting taking a point function and a
progress, the path's geometry rebuilt when the progress changes, as
`Path::quadratic` rebuilds from its points; bending a grid and what is on it
together would take a render operation over a subtree, as masks are.

