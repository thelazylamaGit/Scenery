# Charts: plan

Status: in progress since 2026-12-06; tick steps off below as they land.

The goal is D3-level charting on the canvas: scales, nice ticks, line and
area builders, axes whose domains animate, and contextual zoom. The
reference case is a stock-history chart (the NVDA scene, written for
Canvas Commons with D3): 1,441 weekly samples drawn on as a line over a
gradient area, then zoomed into a year and back out, with calendar and
price ticks that move, enter and leave with the zoom. Porting it is the
last step and the test of the whole plan.

## Decisions

- **Math is pure; wiring is signals.** Scales, tick selection, curve
  builders, zoom paths and extent fitting are plain functions and `Copy`
  values with no scene types, tested against D3's outputs. Scenes connect
  them with ordinary signals and `computed`, so every animated value stays
  visible and can be eased, sprung or chained like any other.
- **No `zoom_to` animation.** A zoom is one `progress` signal, a
  `ZoomPath` (van Wijk–Nuij) for the x domain, and a ceiling fitted against
  the whole path for y. The ceiling depends on progress, not on the
  current domain (it looks ahead so it doesn't chase each new local
  maximum), so a helper would hide nothing but the signal. Revisit if
  multi-leg zooms keep repeating the same lines.

  ```rust
  let progress = signal(0.0);
  let path = ZoomPath::new(full, focus);
  let ceiling = fit_ceiling(&series, &path, 0.13);
  let x_domain = progress.map(move |p| path.at(p));
  let y_top = progress.map(move |p| ceiling.at(p));
  ```

- **Fixed or animated domains through one API.** An `Axis` whose domain
  is fixed builds its geometry once, as `Axes` does today. A domain from a
  signal rebuilds through `bind_mut`, only when the domain changes, into
  reused buffers. The input's type picks the path; static plots pay
  nothing for animation.
- **Ticks are planned, not spawned.** For an animated domain the axis
  samples the domain's path at compile time, collects every tick key that
  appears, and creates one label and grid line per key. Opacity is computed
  from time, with `active(false)` when off screen. Seeking stays exact and
  nothing is created while sampling.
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
  (Vello now, `vello_hybrid` later), not a fill's.
- **Gradients evaluated per pixel from a stops table.** The shape
  shader computes each pixel's place along the gradient (a projection for
  linear, a distance for radial, then pad, repeat or reflect) and
  interpolates the gradient's stops, read from a per-frame table, as
  zgui does. No ramp texture to bake, cache or upload: charts use two to
  four stops. A flag in the instance's spare `shape` bytes says the
  `fill` word is a gradient-table entry, so instances stay 60 bytes. The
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
  at any angle with even corners. The instance holds its entry in the
  spare high 16 bits of `shape`; the fragment shader multiplies by the
  pixel's exact coverage of the rectangle, so a wipe's edge moves
  smoothly between pixels, and by the antialiased coverage of the box,
  tested in the box's own space through the inverse of its transform.
  Shapes in entry 0, no clip, skip both. Any other chain (a path, uneven
  corners, a second turned box) sends only its items to Vello, which
  pushes the chain's clips; browsers draw such clips into a mask, which
  we can add when they become common. Not scissor rectangles: they cut on
  whole pixels and split a run into one draw per clip.
- **Clip for edges, culling for cost.** The clip keeps joins and stroke
  width from spilling past the plot. Line and area builders separately
  process only the visible window (binary search, interpolated end
  points), so a zoomed view doesn't rebuild the whole series.

## Steps

Each step is one or more focused commits, verified on its own. Estimated
sizes are lines of Rust (code / tests), before writing.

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
   the shape pipeline's clip table, turned ones send their items to Vello
   with the chain's layers; an item wholly inside an aligned clip is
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
4. [ ] **Numeric scales** (~400 / 300). A `scale` module: `Linear`, `Log`,
   `Pow`/`Sqrt`; `nice`, `ticks(count)` matching d3-array's
   `tickIncrement`, and number formatting by closure plus a few presets
   (currency, SI, percent). Ticks are written into a caller's `Vec`.
5. [ ] **Line and area builders** (~300 / 200). Linear, monotone (moved
   from `Axes::smooth_line`), step and natural curves; `defined` gaps; an
   area between a baseline and a top; refilling an existing `BezPath`.
6. [ ] **Series helpers** (~150 / 120). Visible window with interpolated
   ends, extent over a range, min-max decimation per pixel column (M4)
   for series much longer than the plot is wide.
7. [ ] **`Axis` and `Plot`, fixed domains** (~350 / 150). `Axis` holds a
   scale, a side, ticks and a formatter, and builds one path for grid lines
   and one for tick marks, plus labels. `Plot` sizes and clips the area.
   `Axes` becomes the two-line convenience over two `Axis` values.
8. [ ] **Time scale** (~450 / 250), behind a `time` feature using `jiff`.
   UTC calendar ticks (year, quarter, month, week, day, hour) and D3's
   multi-scale labels (`2007`, `Mar 2007`, `14 Mar`).
9. [ ] **Animated domains and planned ticks** (~250 / 150). Domains from
   signals, rebuilt through `bind_mut`; the enter/exit tick planner.
10. [ ] **Zoom** (~150 / 120). `ZoomPath` (van Wijk–Nuij) for 1D domains
    and 2D views, so the camera can use it; `fit_ceiling` for a moving
    window. Update the `camera_zoom` example.
11. [ ] **Stock chart example**. Port the NVDA scene to
    `vello_winit_example` and compare frames with the Canvas Commons
    render. It should come to about 150–200 lines.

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
