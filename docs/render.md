# scenery_render: design

Status: phase 7a done (2026-12-02); 7b steps 1 (the sink), 1b (the CPU
backend), 2a (the plan), 2b (the GPU side, overlap ordering, the winit
host), 4 (the editor) and 5 (measurements) done (2026-12-03). The wgpu
backend wins or ties on every scene measured and is the default in both
hosts. Phase 7 of
[scenery-plan.md](scenery-plan.md).

`scenery_render` describes what a 2D frame draws and draws it. It replaced
`vello_motiongfx` and has no dependency on MotionGfx, so anything that can
describe a frame can use it.

## Two steps

- **7a, Vello only.** The display list, a Vello backend, and the walk from
  `motiongfx_2d`'s `Canvas`. Hosts, the editor and the examples moved to
  it and `vello_motiongfx` was removed, with byte-identical frames.
- **7b, our wgpu backend.** First the sink (step 1), so each backend gets
  the frame in its own form; then instanced pipelines for simple shapes,
  with Vello for the rest (see "7b plan").

Splitting them keeps the risk-free move checkable exactly; any difference
in 7b can only come from the new pipelines.

## Crates

| Crate | Owns |
| --- | --- |
| `scenery_render` | `Sink` and its paint types, `DisplayList` with its public read API (`items`, `Item::replay`); kurbo and peniko only. `test-util` exposes a frame for backend tests |
| `scenery_render_vello` | `Recorder`: the sink writing into a `vello::Scene` |
| `scenery_render_vello_common` | `Canvas`: the sink for Vello's sparse-strip renderers, over the `Context` trait for the drawing API `vello_cpu` and `vello_gpu` share |
| `scenery_render_vello_cpu` | `Renderer`: a `Canvas` drawing with `vello_cpu` into RGBA pixels |
| `scenery_render_vello_gpu` | `Renderer`: a `Canvas` drawing with `vello_gpu` into a wgpu texture, clearing it or drawing over it |
| `scenery_render_wgpu` | `Renderer`: simple shapes instanced, everything else drawn with `vello_gpu` straight into the target |
| `scenery_atlas` | `Atlas`: images packed into one page per texture kind, grown and evicted; its `glyph` module rasterises glyphs with swash. No wgpu |
| `scenery_2d` | `Painter`: paints a `World` into any sink, with the caches that needs (visible path ranges, triangle outlines); `scenery_motiongfx::canvas::Painter` updates a compiled scene's world and paints it |
| hosts (`scenery_player`) | the GPU side: they paint into a `DisplayList` for `scenery_render_wgpu` (the winit host can choose Vello alone, recording through a `Recorder`) |

The sink and the display list don't depend on Vello, so `scenery_2d`
(objects and geometry) depends only on `scenery_render`'s data types, not on
wgpu. The walk lives with the world. The preview controls' pixel font (`labels`)
moved to the winit host, its only user.

## The sink and the display list

A painter calls the sink once per item, in paint order. Each item comes
as the kurbo shape it is, with an optional fill (a colour, or one or
several borrowed gradients with the map from each one's space to the
shape's) and an optional
borrowed stroke:

| Sink call | Geometry | Vello draws it as |
| --- | --- | --- |
| `rect` | `RoundedBox` (a rectangle and four radii, fitted as CSS fits them) | its path |
| `circle` | `Circle` | the same `Circle` |
| `segment` | `Line` (a line's shaft) | the same `Line` |
| `outline` | path elements (triangles, chevrons) | the element slice |
| `path` | shared `Arc<BezPath>` | the path |
| `glyphs` | font, size, coordinates, glyphs | a glyph run |
| `push_clip`, `pop_clip` | `ClipShape` (a `RoundedBox` or a path), clipping the items between them | a clip layer; in the wgpu backend, a clip-table entry per instance, or Vello's layer for a path or a second turned or rounded box |
| `box_shadow` | the casting `RoundedBox` and a `Shadow`, inset or not | a blurred rounded rectangle in an area with the box cut out; inset, in a `DestOut` layer (see "Box shadows") |
| `push_mask`, `pop_mask` | `Mask` (a rounded rectangle softened by a `Feather`), fading the items between them as one group | two layers, the second composing a blurred rectangle with `DestIn` (see "Masks") |

Vello flattens curved shapes and dashes with tolerances that depend on the
shape's type, so the recorder passes each shape on as the type it arrived
as; that is what keeps the encoding identical.

The display list records a frame for backends that need all of it before
drawing, following `zgui-scene`'s layout:

- **One `Vec` per primitive kind**, not one `Vec` of an enum, each
  element a plain `Copy` struct. A run of one kind is a contiguous slice,
  which is what an instanced pipeline uploads.
- **Variable-sized data in side tables addressed by index or range:**
  stroke styles (a dash pattern has variable length), outline path
  elements, shared path geometry, fonts, glyphs and variable-font
  coordinates.
- **Paint order** as a list of `(kind, index)` entries. In 7b, ordering by
  overlap (an item gets one more than the highest order it overlaps, so
  items at equal order never overlap and batch together) replaces it.
- **Per-frame tables.** The list is cleared and refilled each frame;
  indexes are IDs. zgui's persistent interned tables exist for replaying
  retained recordings, which a redrawn canvas never does.
- **Reading it back** is `replay` into any sink, plus crate-private access
  for the wgpu backend.

**Precision.** The display list keeps kurbo's `f64` geometry and
transforms. An `f32` list would round values the old renderer passed in
full, so encodings would differ by an ulp here and there and the exact
check above would be lost. The instanced pipelines in 7b pack `f32`
instances when uploading, one linear pass per frame; zgui stores
upload-ready instances directly because a UI works in `f32` pixels
already.

## Borrowed from zgui (Apache-2.0, studied, not depended on)

Taken: the display list as a value (testable without a GPU), one vector
per kind, side tables by index.

7b: draw order from a bounds tree; Vello content rendered into a scratch
texture and composited at its place in the order (Vello clears what it
draws into and can't draw mid-frame); one colour rule (premultiplied,
gamma-encoded values everywhere, no `*Srgb` attachments, which would move
blending into linear light); a persistent target copied to the surface;
a frame result saying whether work was submitted.

Not taken yet: persistent interned tables, which serve replayed UI
recordings, and damage with partial redraw. Damage isn't only a UI
concern: explainer content often changes a small part of the frame. The
UI has it on the CPU, and movies are [to share
it](#partial-redraw-shared-planned-2026-12-27).

## 7b plan

### Our own backend, not a framework

imaging (forest-rs, which Linebender's Xilem now renders through) and
AnyRender (Dioxus) put a command vocabulary in front of whole-frame
backends (Vello, vello_cpu, Skia, tiny-skia). Neither has an instanced
renderer, and both delegate a frame to one 2D renderer; their only
interop is the reverse of ours (custom GPU content drawn as an image
inside vector content). What they would give us is cheap to own: Vello
recording exists already, and `vello_cpu` (kurbo 0.13, peniko 0.6, no
wgpu) can be used directly. Adopting either would tie our vello/wgpu
versions to theirs as well as zgui's, and imaging reduces circles to
rounded rectangles and lines to paths, discarding what the painter knows.
We take ideas instead: GPUI's instanced primitives and ordered batches,
zgui's display list, ordering, scratch composition and colour rule,
imaging's cross-backend conformance and snapshot tests, AnyRender's
softbuffer presenter for a CPU preview if one is needed.

### Shape

```
Painter ──paint──▶ impl Sink ─┬─ scenery_render_vello::Recorder → vello::Scene  Vello only, no copy
                              ├─ DisplayList → scenery_render_wgpu::Renderer       instanced + Vello (step 2)
                              └─ scenery_render_vello_cpu::Renderer → RGBA pixels  no GPU
```

- `Sink` takes kurbo's shape types (`Circle`, `Line`, element slices,
  shared `Arc<BezPath>`) and our `RoundedBox` and borrowed paint, so each
  backend gets exactly what the painter knows, the Vello recorder copies
  nothing, and the display list's stroke table stays its own detail.
  Static dispatch only: `Painter` is generic over the sink.
- `DisplayList` records a frame for backends that need all of it before
  drawing (ordering, batching). Reading it back is crate-private.
- `gpu::Renderer` owns the frame and borrows a Vello renderer for what its
  pipelines don't draw, so a host can lend its own. Internally:
  display list → plan (ordered batches; pure, tested without a GPU) →
  upload → passes.

### Steps

1. **The sink.** `Sink`, `vello::Recorder`, `DisplayList` behind the
   trait, `Painter` generic over it; hosts record straight into their
   `vello::Scene`, which removes 7a's copy. Checked by the fingerprints,
   a test that painting into a list and replaying it equals recording
   directly, and an instruction-count A/B against the old renderer.
   1b: `cpu::Renderer` (feature `cpu`), a sink that draws with
   `vello_cpu` into an RGBA buffer, with no GPU. It builds rectangles,
   circles and segments into one reused path (Vello's 0.1 tolerance),
   uses `vello_cpu`'s rectangle fast path for sharp rectangles, and turns
   glyph hinting off to match Vello. Compared with AnyRender's
   `vello_cpu` backend, the same shape: it allocates a path per shape and
   adds a glyph atlas cache for unrotated text, and pixel-grid glyph
   snapping, which would make moving text jitter. The atlas cache is
   worth measuring later. The examples' headless checks write CPU frames
   as PNG files with `MGFX_CAPTURE=<dir>`; they were looked at and match
   what each example should show.

   Result: the fingerprints match the original renderer's (708 frames),
   the replay tests pass, and the Vello path costs what the original did
   (instruction counts, 2,000 mixed objects: -0.7% per warm frame, +0.3%
   for the cold first frame), so 7a's 3% copy is gone. `Painter::paint`
   takes a `View` (viewport, canvas and scale factor, which were loose
   arguments, two of them the same type).
2. **Instanced pipelines** for rectangles (one corner radius, fill and a
   centred stroke with miter or round joins), circles (fill and ring) and
   segments (butt, round and square caps). Each instance carries its full
   affine transform (24 bytes; constant for a shape that doesn't move,
   which in explainer content is most of them) and is antialiased with
   `fwidth` of its own-space distance. Instance buffers are rewritten each
   frame at first, to measure; uploading only changed ranges needs the
   world's change versions and comes with `scenery_2d`. An item a pipeline
   can't draw exactly (dashes, bevel joins, paths, text) goes to Vello,
   decided per item.

   2a, done: the plan, on the CPU and unit-tested (`gpu::plan`,
   `gpu::instance`). One shape pipeline draws all three kinds, picking
   the distance function by a kind tag, so neighbouring simple shapes of
   different kinds share one draw. An instance is 60 bytes (64 since
   per-corner radii, which replaced the one radius and centred the box
   on its space's origin): the transform
   as `f32` coefficients, four geometry values, a corner radius, a stroke
   width, fill and stroke colours packed as Vello packs them
   (premultiplied RGBA8), and the kind with its ends. Drawn exactly, so
   instanced: rectangles with one corner radius and no dashes (a sharp
   rectangle's corners mitered within the limit or rounded), circles
   without dashes, segments without dashes whose caps match. Everything
   else, and any transform that can't be inverted, goes to Vello. The
   plan splits the paint order into alternating runs of shapes and of
   Vello content.

   Later kinds (capsules, stars, custom shaders) are static descriptors
   (name, WGSL distance function, parameter count, cost class) that every
   SDF shape provides beside its kurbo outline, so Vello and the CPU
   backend draw it as a path and the wgpu backend composes pipelines from
   descriptors: cheap kinds sharing one, expensive or custom kinds each
   their own. The three built-in kinds move onto descriptors when 2b
   composes the shaders; the public `Sink::shape` method arrives with the
   first new kind.
3. **Composition and order.** Runs of Vello content render into a scratch
   texture and are composited at their index. Vello stores straight
   (unpremultiplied) alpha, so the composite premultiplies. Items are
   ordered by overlap (zgui's rule: one more than the highest order of
   anything an item overlaps), so content that doesn't overlap shares a
   run and labels between bars don't split the frame into many Vello
   passes.
4. **The editor** (removed 2026-12-28), lending zgui's Vello renderer. Done: the fork's
   `SurfaceRenderCx::with_vello` lends it for a closure (`render_vello` is
   now built on it), and the preview draws with `scenery_render_wgpu`.
5. **Measure and decide the default.** CPU instruction counts (WSL) for
   painting plus preparing, against the old renderer's encoding; GPU frame
   time with timestamp queries (Windows, since WSL has no real GPU) on 2k
   and 10k shapes, sorting, and a scene alternating pipelines; image
   comparison of every example across backends, with diff images. The
   wgpu backend becomes the default if it wins and shows no visible
   difference. It can't be pixel-identical (distance-based edge smoothing
   against Vello's exact coverage); the Vello recorder stays byte-identical.

Our shaders are small and our own: zgui's quad is a CSS box (per-edge
borders, elliptical and superellipse corners, dashed borders, clip chains,
paint tables in data textures, damage) for mostly axis-aligned UI, while we
need a full transform per instance and Vello's stroke semantics. Adapted
code is attributed.

### Crates, not features

Each backend is its own crate, as AnyRender, imaging and zgui do: the core
stays dependency-light, a backend's dependencies and versions are its own,
users pull in only the backend they use, and the compiler keeps backends
out of each other's internals. As features in one crate, the backends had
already needed `cfg` on private APIs and lint exceptions that depended on
which features were on, and five feature combinations to test. Backends
outside the core need a public read API on the display list, which also
lets others write backends. Names follow the library wrapped
(`scenery_render_vello_cpu`, later `_vello_hybrid` or `_tiny_skia`); ours
on wgpu is named after the API it targets.

### 2b: the GPU side

Since 2026-12-18 the runs below are drawn with `vello_gpu` instead,
straight into the target, with no scratch texture, composite or `vello`
argument: see "Vello GPU (2026-12-17)", step 5. As first built:

`scenery_render_wgpu::Renderer::render(device, queue, vello, frame,
target)` draws a display list into an `Rgba8Unorm` texture with
`RENDER_ATTACHMENT` and `STORAGE_BINDING` usage, borrowing the caller's
Vello renderer. Per run in paint order: a shape run is one instanced
draw (a triangle strip per instance) into the target; a Vello run is
replayed into a `vello::Scene` and drawn by Vello, straight into the
target over the background when it comes first, otherwise into a
scratch texture composited over the frame (premultiplying, since Vello
stores straight alpha). Vello submits its own work, so what's recorded
before a Vello run is submitted first. The background should be opaque:
Vello's straight alpha and our premultiplied blending agree only there.

The shader is composed from kind descriptors (`kind.rs`): a shared prelude
plus each kind's `quad_<name>` (the parallelogram covering it, grown by an
edge band) and `coverage_<name>`, and a generated dispatch on the kind
tag. Today there is one kind, a rounded box, as GPUI's quad is: a circle
is a square whose corner radius is half its size, and a segment a box
along it (its position and direction folded into the instance's
transform on the CPU) filled with the stroke colour, with corners of half
its width for round caps. Both are exact, and one code path draws every
simple shape; the kind tag is for genuinely different shapes later.
Per-kind pipelines (GPUI's other choice) suit kinds whose data or cost
differ a lot, which is the plan's cost classes. naga validates the composed WGSL in tests, without a GPU, including
WGSL's uniformity rules.

**Antialiasing.** The fragment shader takes the pixel's footprint in the
shape's own space (one pixel right and down, from the derivatives of the
smooth local position), never derivatives of a distance: a box distance's
rate of change jumps at sharp corners, which first showed as corner
pixels fully on or half off where Vello had a quarter or three quarters.
Boxes (sharp rectangles, butt and square segments) are covered as the
product of each axis's exact interval overlap, so axis-aligned bars,
grids and lines match Vello at any width; strokes are the outer shape
minus the inner one, so thin outlines stay right. Round edges (circles,
rounded corners, round caps and joins) ramp over the pixel's span along
each edge's own normal, which also handles non-uniform scale. Measuring
that span as the pixel square's projection onto the normal instead
matched Vello worse on every shape tried.

**Order by overlap.** Each item has a conservative screen box (its
bounds plus stroke and miter reach; glyph runs their origins plus two
ems), and items off the frame are skipped. A coarse grid (32 px cells)
records the highest layer each pipeline has drawn per cell; an item goes
one layer past any earlier item of the other pipeline it overlaps, and no
earlier than any of its own. Items in a layer then never overlap across
pipelines, so each layer draws its Vello content and then its shapes, and
Vello content at layer 0 (anything not over a shape) is drawn straight
into the target with no scratch texture or composite. Cells only make the
test more conservative, never wrong; a randomised test checks that every
overlapping pair keeps paint order.

**Overlay and host.** A frame can carry a display list drawn last, for a
host's own content such as playback controls. The winit host draws with
the wgpu backend by default (`Window::backend(Backend::Vello)` chooses
Vello alone, in code). It renders into a texture of its own and copies
it to the window. It was tried in a window, where it showed lower GPU
use than Vello alone, before it became the default.

### Measurements

`benches/frames.rs` (run through `scripts/bench.ps1`), 1920×1080 on an
RTX 3080 with Vulkan, two runs agreeing within about 5%. **CPU** is the
median time of one frame's drawing call; **frame** is the time per frame
when frames are drawn back to back, which is whichever of the CPU and GPU
is slower. The Vello side records the list into a scene and renders it;
painting the objects, the same for both, isn't included.

| Scene | CPU, Vello → wgpu | Frame, Vello → wgpu |
| --- | --- | --- |
| 2k bars, curves under and over | 1.18 → 0.54 ms | 1.20 → 0.90 ms |
| 10k simple shapes | 3.08 → 0.58 ms | 3.14 → 0.59 ms |
| 50k simple shapes | 14.7 → 2.9 ms | 14.8 → 2.9 ms |
| 500 curves, nothing instanced | 0.25 → 0.30 ms | 1.60 → 1.43 ms |
| 50 stacked layers, the worst case | 5.66 → 5.70 ms | 5.72 → 5.69 ms |

Three fixes came out of the first run:

- **Empty submits.** The renderer submitted an encoder before every Vello
  run and at the end even when nothing was recorded, and wrote the frame
  uniform every frame. The encoder is now made when a pass is recorded,
  and the uniform written when the size changes.
- **Large items in the layer grid.** 500 curves spanning the frame were
  over a million cell visits. An item covering more than 256 cells is
  now taken to cover the whole frame and placed in constant time; later
  items come after it.
- **Many layers.** Each Vello run through the scratch texture costs about
  0.25 ms of CPU, while instancing saves about 0.23 µs per shape, so one
  such run is worth about 1,000 shapes. When a frame has more scratch
  runs than its instances justify, the renderer draws it with Vello
  alone; the worst case went from 15 ms to Vello's 5.7. (Gone with the
  scratch texture in the move to `vello_gpu`.)

A first attempt timed the GPU between timestamps written before and after
each frame, but the GPU idles between them while the CPU prepares the
frame, so it measured CPU and GPU together; the bench measures throughput
instead.

**Every backend** (2026-12-20). `benches/frames.rs` now draws its scenes
with `vello_gpu` alone and Vello CPU (one thread) too. Same machine, CPU
time per frame in ms, two runs agreeing within about 10%:

| Scene | Vello | vello_gpu | wgpu | Vello CPU |
| --- | --- | --- | --- | --- |
| 2k bars, curves under and over | 0.49 | 5.8 | 1.3 | 7.2 |
| 10k simple shapes | 1.8 | 16.5 | 0.71 | 17.3 |
| 50k simple shapes | 8.5 | 70.8 | 3.4 | 72.2 |
| 1k cards, outer shadows | 0.46 | 3.6 | 0.20 | 85.0 |
| 500 curves, nothing instanced | 0.25 | 12.5 | 12.8 | 14.0 |
| 10k letters | 1.8 | 13.7 | 13.6 | 14.5 |
| 50 stacked layers | 5.8 | 13.8 | 16.4 | 16.3 |
| axis strip, open | 0.21 | 0.19 | 0.19 | 0.54 |

Frames back to back cost about the same, except where the GPU is Vello's
limit: the curves take it 1.5 ms. The wgpu backend is fastest where shapes
are instanced, and as slow as `vello_gpu` where they aren't, since that
prepares paths and glyphs on the CPU; Vello does it in compute shaders.

**Unchanged runs** (2026-12-20). The wgpu backend keeps each `vello_gpu`
run's scene and the display list it was painted from, and renders the
scene again if the next frame's run is equal (`paths.rs`). The bench now
moves its scenes an eighth of a pixel every frame, so "moving" below is
the cost of preparing everything, and draws each still as well. Same
machine, CPU time per frame in ms, two runs agreeing within about 10%:

| Scene | wgpu, moving | wgpu, still | Vello |
| --- | --- | --- | --- |
| 2k bars, curves under and over | 1.4 | 0.29 | 0.52 |
| 500 curves, nothing instanced | 12.6 | 0.65 | 0.25 |
| 10k letters | 13.7 | 0.50 | 1.8 |
| 50 stacked layers | 15.1 | 1.8 | 5.7 |
| axis strip, open | 0.18 | 0.045 | 0.20 |

Moving frames cost what they did before: recording and comparing a run
doesn't show beside preparing it. Runs are matched by their order in the
frame, so one appearing or going prepares those after it again. The
memory is a scene and a list per run. `Stats::reused_runs` counts the
runs reused.

**A real scene.** The `sorting` bench in `scenery_examples` (groups
`frame` and `frame_cpu`) draws the sorting example's middle frame at
1920×1080, and draws its instanced shapes alone and its Vello content
alone to split the cost, since per-pass GPU timing would need
instrumentation inside Vello. `Renderer::stats` reports the split: 64
instances and two Vello items (the title and subtitle, glyph runs) in
one run each, no scratch texture.

| Sorting frame | Frame | CPU |
| --- | --- | --- |
| Vello alone | 0.333 ms | 0.243 ms |
| wgpu backend | 0.325 ms | 0.288 ms |
| its 64 shapes alone | 0.036 ms | 0.042 ms |
| its two lines of text alone | 0.308 ms | 0.215 ms |

Nearly all of the frame is Vello's fixed cost per render (its compute
dispatches and uploads), paid here for two lines of static text; the
shapes cost a tenth of it. A small scene costs the same either way, well
inside a frame's budget, so neither cheaper Vello runs nor smaller
scratch textures are needed now (this frame has no scratch run). If
they become needed, caching the static run would take this frame to
about 0.04 ms.

**Against Vello** (`tests/against_vello.rs`, this machine's GPU, 320×200):
every kind and option, alone and under and over Vello content, differs
by a mean of 0.28 of 255, 0.4% of pixels by more than 24, none by more
than 54; the sharp axis-aligned rectangle and butt or square segments
are within 1. The test asserts no pixel off by more than 96, a mean
under 1 and under 1% of pixels visibly different, and writes both
renderings and their difference with `MGFX_CAPTURE=<dir>`.

Tooling: wgpu's own helpers (`vertex_attr_array!`, buffer and texture
descriptors) and `bytemuck` cover the one vertex layout and uniform;
`naga` (wgpu's version) validates shaders in tests. `encase` becomes
useful when custom kinds bring parameter structs in storage buffers, and
`wgpu-profiler` for GPU timings in step 5 if a release supports wgpu 30.
`wgsl_to_wgpu` needs fixed WGSL at build time, which runtime composition
rules out; `naga_oil` would tie us to wgpu's exact naga version.

## Direction (2026-12-07)

`scenery_render` is meant to outlive the motion-graphics use: a later
retained UI should paint through the same vocabulary and backends. So:

- **The vocabulary stays typed and renderer-neutral.** The sink keeps
  each shape's kind (rect, circle, segment, glyph run, path) instead of
  "fill this path with this brush", which is what lets an instancing
  backend recognise a box. Nothing in it knows about time or animation.
  An adapter to a flattened interface (anyrender's `PaintScene`, say) is
  cheap if we want to plug into one; the reverse would lose the kinds.
- **It grows by what UIs and motion graphics share**, which is what CSS
  paints and GPUI, zgui and WebRender draw analytically: clip shapes
  (rounded rectangles at any rotation, paths), corner radii per corner,
  box shadows, opacity layers (a group faded as one, so overlapping
  children don't show through each other, as CSS and After Effects fade
  them), images. A retained UI later adds damage tracking and reuse of
  unchanged display-list chunks on top of the same items.
- **Complete backends and an accelerating one.** Vello, Vello CPU and
  later tiny-skia draw every item directly. The wgpu backend draws every
  primitive analytically and hands only general paths to a path
  rasteriser, today Vello. "Falls back to Vello" should come to mean
  "is a path": glyph runs (as instanced distance-field glyphs, see
  "Later"), clip shapes, corner radii and shadows move into the shape
  pipeline; path clips and opacity layers get masks and offscreen
  targets; the path rasteriser itself becomes `vello_gpu` (see "Vello
  GPU") or our own.
- **One conformance suite.** The scenes `tests/against_vello.rs` draws
  should run through every backend against one reference (Vello CPU:
  deterministic and GPU-free), each accepted difference a named
  tolerance with its reason, as gradient sampling is. A new backend is
  done when it passes.

Order, after the clip shapes: the charts ([charts.md](charts.md)), glyph
runs in the shape pipeline, corner radii and box shadows, opacity layers,
our own path rasteriser; tiny-skia whenever it's wanted. The conformance
suite grows with each.

## Masks (2026-12-12)

A `Mask` fades a group of items by a rectangle with soft edges: fully
shown inside, hidden outside, fading across a `Feather` centred on the
edge. The feather is the soft band's full width, per axis, as After
Effects measures it; `Feather::xy(48.0, 0.0)` softens the left and right
edges and keeps the top and bottom hard. A mask also has an expansion
(moving its edge out or in), an opacity, and can be inverted. It's a
general operation for wipes, vignettes and soft windows; the charts use
it for tick labels leaving the plot ([charts.md](charts.md)).

**The soft edge is Vello's blurred rounded rectangle**, a closed-form
Gaussian edge drawn as one primitive with no blur pass
(`draw_blurred_rounded_rect` on the GPU, `fill_blurred_rounded_rect` on
Vello CPU). Its standard deviation is a fifth of the feather's width: it
paints about two and a half deviations either side of the edge, so the
fade spans the feather. Unequal feathers blur one rectangle in a space
stretched along the narrower axis; a hard axis extends the blurred
rectangle three deviations past the mask's bounds (its edge grown by half
the feather), whose hard edge then cuts it. `Mask::soft_edge` and
`Mask::bounds` give every backend the same geometry. Corners blur as
rounded, approximately under unequal feathers and squared on a hard axis.
Different corner radii blur as four quarters about the mask's centre,
each one blurred rectangle with its own radius (`SoftEdge::pieces`), as
shadows do; wgpu's shader picks each pixel's corner instead.

**Vello and Vello CPU compose layers.** `push_mask` opens a layer clipped
to the mask's bounds (unbounded when inverted), with the mask's opacity;
the content draws into it; `pop_mask` opens a second layer that composes
with `DestIn` (`DestOut` when inverted) and draws the blurred rectangle
in white, then closes both. The first layer isolates the content, so the
mask doesn't also erase what's under it. Since the mask comes after the
content, each recorder keeps a stack of open masks and draws one when
it's popped. The second layer reaches two pixels past the bounds
(`Mask::layer_bounds`): its own antialiased edge would otherwise let a
faint line of content through at a soft edge. A hard, opaque mask with
sharp corners is a plain clip. Luminance-mask layers were not used: Vello's GPU one also
masks what was drawn before it in the current layer and only affects
alpha, and Vello CPU's `Mask` is a full-canvas pixmap, too costly to
rebuild every frame. `DestIn` works the same on both.

**Only a sharp-cornered hard mask is a clip** (2026-12-25). A clip cuts
each item on its own: where an edge half covers a pixel, the upper of two
items covers half of what the lower left there, and some of the lower
shows. Every backend but classic Vello draws clips so. Taking a hard round
mask for a clip therefore broke what a mask promises, that its content is
one picture, along its corners; CSS masks are groups too. A sharp mask is
still a clip, for charts and wipes, which are many and mostly end on whole
pixels; one that doesn't can show the same fringe on that one line of
pixels. On wgpu a round mask costs a layer only if items overlap where it
cuts them.

Vello evaluates the blurred rectangle at each pixel's top-left corner,
Vello CPU at its centre, so their soft edges are half a pixel apart (a
mean difference of 2 of 255 over `against_vello.rs`'s masked frame, at
most 40 on a steep edge); the wgpu backend's tests allow for it as they
do for gradients.

**The wgpu backend masks shapes in the shader**, with no layer or extra
pass. A mask takes the clip-table entry's one box (its bounds, which cut a
hard axis, or its rounded edge when nothing is soft), and the entry gains
the blurred rectangle, the stretch between axes, inversion and opacity:
112 bytes instead of 64 (176 since masks have a radius per corner). The shader ports Vello's closed form, with every
term that doesn't depend on the pixel computed once per entry on the CPU,
so a masked pixel costs two error-function approximations and a
superellipse distance. Clips aligned with the screen still narrow the
entry's rectangle inside a mask. A chain whose box is taken (by a turned
or rounded clip, or another mask) goes to Vello as before, as do text and paths:
Vello items get the chain's mask layers when their run is replayed.

Masking each shape on its own equals masking the group except where items
overlap and the mask fades them: there the lower shows through the upper
(by up to a quarter for opaque items at mid-fade), which is how the
engine's group opacity behaves today. So when the plan meets a mask the
shader could draw, it looks ahead at the mask's items and sends the chain
to Vello's layers if any two screen boxes overlap where the mask changes
them: outside its fully shown middle, or anywhere when it's faded or for
an inverted mask inside its bounds. Tick marks, wipes over separate
shapes and soft windows over one backing stay instanced; a card of
stacked shapes in a soft-edged window goes to Vello, correct. Against
Vello CPU, `against_vello.rs`'s masked frame differs by a mean of 0.64 of
255 (at most 28, four pixels visibly), within the plain shapes' bounds.

**Text and paths: Vello's layers, not the composite.** Drawing a masked
Vello run into the scratch texture and multiplying in `composite.wgsl`
doesn't hold in general: a run holds every Vello item of one overlap layer,
from any chains (different masks, or none), the first run draws straight
into the target with no scratch texture, and splitting runs per mask would
add a Vello render (about 0.25 ms of CPU) each, where Vello's own layers
inside the run add none. So Vello items keep the mask layers they get when
their run is replayed.

**Cost** (`benches/frames.rs`, RTX 3080, Vulkan, 1920×1080, one run): an
x-axis strip of 24 tick marks and 24 four-glyph labels.

| Strip | Vello CPU | wgpu CPU | Vello frame | wgpu frame |
| --- | --- | --- | --- | --- |
| open | 0.208 ms | 0.197 ms | 0.323 ms | 0.304 ms |
| hard clip | 0.202 ms | 0.223 ms | 0.371 ms | 0.357 ms |
| mask, 48-unit side feather | 0.221 ms | 0.201 ms | 0.380 ms | 0.360 ms |
| background gradient overlay | 0.200 ms | 0.195 ms | 0.346 ms | 0.340 ms |

The mask costs about what an overlay does (0.02 ms more per frame). In
the masked strip the wgpu backend drew everything with Vello (no
instances): glyph runs' screen boxes are conservative (origins plus two
ems), so the look-ahead finds labels overlapping tick marks in the soft
band. Tighter glyph bounds would keep the marks instanced; at 24 marks it
doesn't matter. The other strips are drawn by Vello alone too, since 24
instances don't pay for a scratch run.

**Open:** masks haven't been checked in a window (winit), only in tests
and offline frames, and Vello CPU has no frame bench for them.

## Box shadows (2026-12-13)

Status: done (2026-12-13): the sink, the backends, `scenery_2d`,
authoring and costs. A box shadow is CSS's `box-shadow`: a rounded
rectangle's own shape, offset, grown by a spread and blurred, painted
outside the box that casts it, or inside it when inset. It lifts cards
and buttons, glows, and (inset) highlights and pressed states, and is
animated like any other field. CSS is the standard for its parameters and
behaviour, so the future UI crate on `scenery_render` gets CSS shadows
without translation; zgui and GPUI are the reference implementations.

**Box shadow, not drop shadow.** CSS has two shadows. `box-shadow` is
computed from the box's geometry alone, in closed form: cheap, with a
spread and an inset form, but only ever the shape of a rounded rectangle.
`filter: drop-shadow()` is the shadow of whatever was drawn, its alpha
blurred: it follows text, paths and transparent parts, has no spread or
inset, and needs the content rendered offscreen and blurred in passes.
Both are worth having in motion graphics, but they are different
operations. This section is the first; the second is a general filter
over a group (like a mask, pushed and popped), later, together with blur.
Only rectangles and circles (a rounded rectangle whose radius is its own)
cast box shadows.

### What a shadow is

`scenery_render::Shadow` holds CSS's values: an offset, a blur, a spread,
a colour and whether it's inset, as one CSS shadow and GPUI's
`BoxShadow` do. It's built from its colour, the one value with no useful
default, with builders for the rest (`Shadow::new(color).offset(..)
.blur(..)`), or written out as a struct; its fields are public, so
animations reach each one. The blur is CSS's blur radius, a Gaussian of standard
deviation half of it. The shape it casts is the box offset and grown by
the spread, corners growing with it except sharp ones, which stay sharp
(as `Mask::edge` and zgui grow them). An outer shadow is never painted
inside the box casting it, so a translucent or unfilled box doesn't show
its own shadow through it. An inset shadow paints the box minus a blurred
hole, the box offset and shrunk by the spread, and stays within the box;
a spread past half the box closes the hole. Corners are per corner and
circular (see "Per-corner radii"); CSS's `corner-shape` superellipses
are a later change the design leaves room for.

A sink gets `box_shadow(transform, shape, shadow)`: the casting box and
the shadow, which says which side it's on. It's a required method, as masks were:
the backends draw shadows their own way, and a sink that can't would
need the layers below anyway. `Shadow::cast` resolves the values against
a box into a `CastShadow` (the blurred shape, the caster, the standard
deviation, what it paints), so every backend starts from the same
geometry, as `Mask::soft_edge` gives the same blurred rectangle to each.

### Backends

| | wgpu | Vello | Vello CPU |
| --- | --- | --- | --- |
| Outer, blurred | an instance | one blurred rectangle in an area with the box cut out | the same |
| Inset, blurred | an instance | a clip layer, the colour, and the blurred hole in a `DestOut` layer | one inverted blurred rectangle in the box |
| Hard (no blur) | an instance | a clip layer and a fill | a clip and a fill |
| Per-corner radii | in the shader | four quarters, one blurred rectangle each | the same |
| Elliptical or superellipse corners | possible (zgui's shader) | not possible: the blurred rectangle has one circular radius | not possible |

**wgpu** draws a shadow as a shape kind (`Kind::Shadow`, its own
`shadow.wgsl`), in the same instanced pipeline as boxes, so shadows and
boxes batch together and keep their order. The instance holds the blurred
rectangle, the standard deviation, the colour and the side; a per-frame
record (as gradients have) holds the corner radii and the caster, 48
bytes. The fragment shader is GPUI's, by way of zgui (Apache-2.0,
attributed in the file) without zgui's superellipse terms: exact across
each row of the shape (the difference of two error functions where the
corner circle crosses the row) and four Gaussian-weighted samples down
it, picking each pixel's corner by quadrant; the caster's distance cuts
the outer shadow out of the box and keeps the inset one in it. It was
chosen over the `soft_edge` closed form the masks use (Vello's,
cheaper per pixel) because it handles per-corner radii exactly and
reaches elliptical and superellipse corners later, and a few shadows a
frame cost little either way.

**Vello** has a blurred rounded rectangle brush (Raph Levien's closed
form) with one circular radius and no inversion. An outer shadow is one
brush draw in an area: the shadow's reach with the box cut out as a hole
wound the other way, so the non-zero fill leaves it empty, with no layer.
An inset shadow has to subtract the blur, which only a compose can do: a
clip layer to the box, the colour, and the blurred hole drawn in a
`DestOut` layer, two layers. A hard shadow is a filled rounded rectangle:
outside the box through an even-odd clip, inside it the box filled
even-odd around the hole. Different corner radii split the shadow into
quarters about the box's centre, each a brush draw with its own radius,
as the shader picks a corner by quadrant: exact while the blur is small
next to the box, close otherwise.

**Vello CPU** has the same brush and also an inverted one (`1 - blur`,
made for inset shadows), so an inset shadow is one draw in the box, with
no layer.

The two evaluate the blur differently, so wgpu and Vello shadows differ
slightly, mostly where the blur is large next to the box; the target is
that they look the same, not that they match pixel for pixel. Against
Vello CPU, `against_vello.rs`'s shadow frame differs by a mean of 0.75 of
255 for Vello (the half-pixel shift masks have) and 1.6 for wgpu, at most
62, no pixel wrong. The largest gaps are Vello's: on a 12-unit chip with
a blur of 30, the Gaussian's true peak is about 0.097 of the colour,
which wgpu draws (48 of 255 over the background) and Vello's closed form
overshoots (59). A shadow drawn by Vello inside the
wgpu backend (under a path clip, say) looks like a Vello shadow.

### In the world and the authoring layer

Few objects have shadows, so they live in an optional set, as gradients
and masks do, not in the kind rows: a world without them pays nothing,
and the rectangle row stayed 88 bytes (112 since per-corner radii). A node's shadows are a list, as
CSS's `box-shadow` and GPUI's are (`World::set_shadows`, a
`Box<[Shadow]>` per node): any number, inset or not, the first on top.
The painter draws a rectangle's or circle's outer shadows before it and
its inset ones between its fill and its stroke (CSS paints them over the
background, under the border), splitting the item in two only then.
Offsets are in canvas units, y up, like positions, and turn and scale
with the object, as CSS's do under transforms. A list's length is fixed
when it's set: `World::shadows_mut` gives a slice, so animation changes
values, never how many there are.

`scenery_motiongfx` gives rectangles and circles (the `Shadowable` trait)
`.shadow([..])`, the list, each shadow a fixed value or a source to
follow. `card.shadow(i)` is a target for one of them, whole (every value
interpolating, as CSS transitions `box-shadow`) or by value: `.offset()`,
`.blur()`, `.spread()`, `.color()` and `.inset()`, so two animations can
change different values at once. A shadow that appears later is kept in
the list as `Shadow::NONE` (transparent) to animate in.

Field paths are static, so they can't index a list. The index goes in
the subject instead: each shadow is its own subject, `ShadowId { node,
index }`, and its fields are plain paths (`Shadow.blur`), with no change
to core. An index past the end of the node's list panics when the scene
compiles, as indexing a slice past its end does, rather than leaving an
animation silently undone or growing the list. Between an inset and an
outer shadow a whole shadow switches halfway, as CSS's transitions do,
since a shadow can't be partly inset. The `box_shadows` example lifts
cards with two stacked shadows each, presses a button and lights a
ball.

### Costs

`benches/frames.rs` draws 1,000 rounded cards in a grid (RTX 3080,
1920x1080, frame times): with a 16-unit blurred outer shadow each, Vello
0.63 ms and wgpu 0.40 ms; with an 8-unit inset shadow, Vello 1.01 ms and
wgpu 0.16 ms. Plain shapes cost Vello about 0.31 ms per thousand, so an
outer shadow costs Vello about as much as its card, and an inset one,
with its two layers, twice that. Vello CPU's inverted brush would make
that one draw, but Vello's GPU brush has no invert. wgpu draws either
shadow as one instance; its outer shadows are bound by the fragments in
their 3σ margin (the pixels under the card stop before the blur), its
inset ones by the CPU. Painting a world with no shadows measured −1.44%
to +0.35% instructions against the commit before (see
[scenery-2d.md](scenery-2d.md#optional-sets)).

### Steps

1. `Shadow`, `CastShadow`, `Sink::box_shadow` and the display list, with
   Vello and Vello CPU (one commit: a required sink method breaks the
   backends otherwise). The wgpu backend sends shadows to Vello.
2. The wgpu shape kind, checked against Vello CPU in `against_vello.rs`.
3. `scenery_2d`: the set, `World::shadows`, the painter.
4. `scenery_motiongfx`: setters and fields, and an example.
5. Costs: CPU work by instruction count (`scripts/callgrind/ab.sh`), GPU
   frames with `benches/frames.rs` (outer and inset shadows per backend).

### Open

- A target for the whole list (`card.shadows()`), beside `card.shadow(i)`.
- Drop shadows (a filter over a group, with blur) and superellipse
  corners, as above.

## Per-corner radii (2026-12-19)

Every rounded box takes four radii, as CSS's `border-radius` does, and
every backend draws them the way it draws one: a box with different
corners is still a box, never a path handed to Vello.

### Storage

- **Values:** kurbo's `RoundedRectRadii` (four `f64`s, `top_left`,
  `top_right`, `bottom_right`, `bottom_left`: CSS's shorthand order),
  from scenery_2d's fields to the display list. What is stored and
  animated is the value as authored (CSS's computed value); it is fitted
  to the box only when drawn (the used value). Circular corners only,
  as GPUI's; elliptical ones (`border-radius: 40px / 10px`), which zgui
  takes from Stylo, would change this type and aren't planned.
- **Shape: our own `RoundedBox`** in `scenery_render`, a `Rect` and its
  radii, in `Sink::rect`, `ClipShape`, `Sink::box_shadow` and
  `Mask::edge`. kurbo's `RoundedRect` caps each radius at half the
  shorter side; CSS instead scales all four down by one factor, only
  where two corners on a side would overlap, so a 100 by 30 tab with
  `rounded-t-full` has top corners of 30 in CSS and 15 in kurbo.
  `RoundedBox::new` fits radii CSS's way, and the box implements
  `kurbo::Shape` with a path iterator that allocates nothing, so the
  Vello backends draw its path and hit tests use `contains`. It is also
  where `corner-shape` superellipses go later, as one more field, which
  kurbo has no room for.
- **Names are as seen.** scenery_2d's nodes are y-up and painted through
  a flip, but the flip only moves the rectangle (`Clip::y_down` negates
  its y range); the radii are named for the corners on screen, so
  nothing swaps.

### Drawing

- **wgpu:** instances hold four `f32` radii, and clip entries hold four
  radii the same way. An instance stays at 64 bytes, a cache line,
  because the box is centred on its space's origin: the transform takes
  the centre (moved in `f64`, so exactly), and the instance holds only
  the half size, 8 bytes where `[x0, y0, x1, y1]` took 16. `rounded_corners` in
  `shape.wgsl` takes the sharp box's distance and, for each corner whose
  square the point is in, the distance from that corner's circle; with
  CSS-fit radii two corners' squares can overlap (a tab's top corners on
  a short box), and taking the larger keeps it exact there, where
  picking one corner by quadrant, as GPUI's quad does, would not. One
  path, not a fast path for uniform corners: the work is the same for
  every pixel of an instance, and zero corners still take the sharp
  branch, while a second pipeline would split batches wherever the two
  alternate. GPUI, zgui and Skia's Graphite draw every rounded rectangle
  with one analytic shader; Skia's older backend split "simple" from
  "complex" ones only because its analytic shaders couldn't do the
  latter. Shadows and soft clips pick their corner's blur terms by
  quadrant.
- **Blurs approximate past half the box.** Vello's blurred rounded
  rectangle takes one radius at most half the shorter side, so shadows
  and soft masks with uneven corners draw as four quarters, and every
  backend blurs with `RoundedBox::limited_radii` (each radius capped at
  half the shorter side) so they agree. They differ from the hard shape
  only where the CSS fit leaves a radius larger than that; the hard
  edges (the box, its clip, a shadow's cut-out) use the fitted radii.
- **Checks:** `against_vello.rs` has a `corners` scene (uneven, a CSS
  tab, a leaf, turned and outlined boxes), a clip, a soft mask and a hard
  mask with uneven corners, all within the usual limits (the corners
  scene: mean 0.25 of 255, no pixel wrong); the shared test frame that
  `against_vello_cpu.rs` draws has a tab, an uneven clip and an uneven
  soft mask.

### Authoring

`scenery_motiongfx` keeps one setter taking any radii, so code with one
radius is unchanged:

```rust
// All four.
Rectangle::new(200.0, 120.0).radius(12.0)
// Per corner, in CSS's order: top left, top right, bottom right, bottom left.
Rectangle::new(200.0, 120.0).radius((12.0, 12.0, 0.0, 0.0))
// A signal (or computed value, or property) of one radius drives all four.
Rectangle::new(200.0, 120.0).radius(&corner)
```

`rect.radius()` targets all four (`.to(0.0)` or `.to((0.0, 0.0, 24.0,
24.0))`), and `rect.top_left_radius()` and its three siblings target one
corner, so corners can animate on their own timings. Groups' clips have
the same: `.clip_radius(..)`, `card.clip_radius()`, and
`card.clip_top_left_radius()` and its siblings. `compiled[rect.radius()]`
is a `RoundedRectRadii`; the fork's `peniko_motiongfx` interpolates and
springs it. scenery_2d's `Rectangle` row grew from 88 to 112 bytes.

**Costs.** Against the commit before, by instruction count
(`scripts/callgrind/scenery_2d`): painting 10,000 flat nodes +2.3%
(about nine instructions a rectangle, the fit and four radii scaled
instead of one), 1,000 active of 100,000 +3.8%, nested 10,000 −0.6%;
the larger row costs updates of 10,000 of 100,000 +1.8% and the small
propagation cases up to +2.2%; seeking, churn and the large propagation
cases are unchanged.

`benches/frames.rs` against the commit before, built and run alternately
in one session (RTX 3080, 1920x1080, CPU time per frame):

| Scene | Vello | wgpu |
| --- | --- | --- |
| 10k simple shapes | 3.07–3.11 → 1.80–1.81 ms | 0.76–0.80 → 0.70–0.71 ms |
| 50k simple shapes | 14.8–14.9 → 8.33–8.41 ms | 3.74–4.06 → 3.31–3.46 ms |
| 2k bars | 1.17–1.20 → 0.48–0.49 ms | 1.35 → 1.37 ms |
| 1k cards, outer shadows | 0.63–0.69 → 0.44–0.45 ms | 0.23 → 0.21–0.23 ms |

Vello got faster because of the path, not the radii: Vello reads a
box's path twice (fill and stroke), and `RoundedBox`'s writes each
corner under about 367 tolerances as its one cubic directly, where
kurbo's `RoundedRect` finds the same cubic through `powf`, `sin` and
`cos` (35 ns a box against kurbo's 212). The first version wrapped
kurbo's arc iterator and took 374 ns, which made Vello a third slower
than before; `the_path_divides_arcs_as_kurbo_does` keeps the output
kurbo's, point for point.

wgpu's CPU time is almost all the frame plan (`Plan::rebuild`, 0.68 of
0.76 ms at 10k shapes), and four radii first made it 4–8% slower at 10k
to 50k shapes in time but 1.1% in instructions
(`scripts/callgrind/wgpu_plan`): the cost was memory, 72-byte instances
staged, copied into layer order and uploaded. Two changes took it below
where it was:

- **Centred boxes**, 72 to 64 bytes with nothing lost (see "Drawing").
  Packing the radii as `f16`s instead was tried and dropped: it loses
  precision (a part in 2^11, half a unit at a radius of 1,000), and
  `half`'s conversion, a call per value it can't inline, cost what the
  smaller copy saved.
- **No reordering when there's nothing to reorder.** The plan zero-filled
  the instance buffer every frame and copied each staged instance into
  its layer's place. When the instances were staged in layer order
  already, as whenever shapes don't interleave with Vello content, the
  staged buffer is the result and the two swap. This predates per-corner
  radii.

The plan now takes 0.62 ms at 10k shapes and 3.12–3.18 ms at 50k,
against 0.68–0.72 and 3.46–3.78 before per-corner radii (three
alternating runs each). By instruction count it is +2.4% for the shapes
and +6.7% inside a turned clip: about 35 instructions an instance are the
centring's float work, and in the clipped scene libc's copies grew too,
which isn't pinned down; the time is what's lower.

## Vello GPU (2026-12-17)

Status: done (2026-12-18); step 6, the fork, declined. The wgpu backend
draws its paths with `vello_gpu` straight into the frame instead of with
classic Vello, and `vello_gpu` is a backend of its own. This removed the
scratch texture and composite every Vello run over shapes cost (2b), and
is the "path rasteriser" of the Direction above.

**What upstream has now.** Upstream renamed `vello_hybrid` to `vello_gpu`
and moved classic Vello under `research/`. `vello_gpu` 0.5.0 (crates.io,
2026-12-07, tag `sparse-strips-v0.5.0`) resolves the three things the
plan waited for:

- **wgpu 30**, as our Vello 0.11 is, so it shares the device, queue and
  encoder with the shape pipeline.
- **Drawing over the target.** `Renderer::render` takes `RenderOptions`;
  `TargetInit::SrcOver` loads the target instead of clearing it. It
  records into the caller's `CommandEncoder` and renders, not computes,
  so the target needs no `STORAGE_BINDING`. It blends premultiplied, as
  the shape pipeline does.
- **The same `vello_common` as `vello_cpu` 0.5.0**, and the same stateful
  drawing API with the same signatures (`set_transform`, `set_paint`,
  `set_paint_transform`, `set_stroke`, `fill_path`, `stroke_path`,
  `fill_rect`, `push_clip_path`, `push_clip_rect`, `pop_clip`,
  `push_layer`, `pop_layer`, `fill_blurred_rounded_rect_in`,
  `glyph_run`). One sink can drive both.

What it can't do: mask layers (`push_layer` with a `Mask`) and
destructive per-draw blend modes panic. Neither is used here: our masks
are layers composited with `DestIn`/`DestOut`, which it accepts. Upstream
main has since replaced the stateful API with draw descriptors
(`FillDraw`, `StrokeDraw`; unreleased), in both crates in the same change
and with the same `vello_common::draw` types: the two are converging.

**Decisions.**

- **One sink for both sparse-strip renderers.**
  `scenery_render_vello_common` holds a `Context` trait for the drawing
  methods `vello_cpu` and `vello_gpu` share, and `Canvas`, the `Sink`
  over it; `_vello_cpu` and `_vello_gpu` each implement `Context` for a
  wrapper of their renderer and glyph caches (the orphan rule forbids
  implementing it on their types) and forward `Sink` to their `Canvas`.
  Glyph runs go through glifo's `GlyphRunBuilder`, which both crates use
  with their own backend. In lines it's about even with two copied sinks
  (about 810 against 720 today, 670 against 720 once the descriptor API
  shrinks the trait to about 8 methods), so lines don't decide it. What
  does: the sink's logic (shadow cut-outs, mask layers, glyph stretches,
  fast paths) is written once, and the `Sink` is set to grow (shapes,
  opacity layers, images, drop shadows), which with copies is each
  feature written twice and kept identical by hand. Upstream is making
  the two crates' APIs more alike, not less. Where a backend does differ
  (images reach the GPU differently), it's a `Context` method. anyrender
  and imaging keep separate CPU and GPU sinks, but theirs differ in
  structure already. The cost: a crate and a public trait, and about 160
  lines of forwarding per backend.
- **The wgpu backend uses `vello_gpu` only, so no rasteriser trait
  yet.** Classic Vello can't draw over the target; keeping it in the
  wgpu backend would keep the scratch texture, the composite pipeline
  and shader, the Vello-only fallback and its threshold, and the
  layer-0 shortcut, all for a rasteriser we're replacing. Without it, a
  trait would have one implementation. The comparison classic Vello
  would have given is made against the commit before the switch
  (`scripts/callgrind/ab.sh`, and a `benches/frames.rs` baseline saved
  first), and the switch lands only if it's no worse. Classic Vello
  stays a complete backend (`_vello`, `Backend::Vello` in the player),
  and the reference. The trait arrives with a second rasteriser for the
  wgpu backend (our own), in a small crate of its own, as anyrender's
  is: the rasteriser crates implement it and depend on it, the wgpu
  backend is generic over it, and no backend depends on another.
- **The wgpu backend owns its `vello_gpu` renderer.** `vello_gpu`'s
  renderer is made from a device and queue, so hosts no longer lend one;
  `Renderer::render` loses its `vello` argument, and the backend drops
  its `vello` and `_vello` dependencies for `_vello_gpu`. The player's
  and the editor's wgpu paths change only at that call; neither changes
  backend (the player's choice of backend is a phase of its own).
- **The overlay becomes a `DisplayList`.** `Frame::overlay` is a
  `vello::Scene` today, which the wgpu backend could no longer draw. The
  player's controls (`playback.rs`, `labels.rs`: about 8 fills and
  strokes) paint through the `Sink` instead, which also lets the Vello
  and CPU backends draw them.
- **Published crates first; a fork for small upstreamable fixes that
  measure faster.** None was needed (step 6 declined), so Scenery uses
  the published crates. Had one been: a Vello fork, checked out beside Scenery
  (`../vello`), with a branch from `sparse-strips-v0.5.0` holding our
  fixes. Scenery patches every sparse-strips crate to it (`vello_common`,
  `vello_cpu`, `vello_gpu`, `glifo` through `[patch.crates-io]`), so
  they keep sharing one `vello_common`. Each fix is also offered
  upstream against main, which has the same code; the patch goes when
  upstream releases them.

**Steps.** Each verified on its own (tests, `against_vello.rs`, clippy).

1. `vello_cpu` 0.4 → 0.5 in `scenery_render_vello_cpu`: `reset_and_resize`
   becomes `reset_with` (0.5's only breaking change we use). Pixels
   unchanged: the CPU tests and `against_vello.rs` pass as they are.
   Done (2026-12-17).
2. `scenery_render_vello_common`: the CPU backend's sink moves there as
   `Canvas`, generic over `Context`; `_vello_cpu` keeps its `Renderer`
   and pixmap. No behaviour change, and the CPU instruction count must
   not move (`scripts/callgrind/vello_cpu`). Done (2026-12-18): painting
   the test frame +0.009%, painting and rendering it +0.006%.
3. `scenery_render_vello_gpu`: `Context` for `vello_gpu::Scene`, and a
   `Renderer` drawing a display list into a wgpu texture. Passes
   `against_vello.rs` against Vello CPU, each difference a named
   tolerance. Done (2026-12-18): `tests/against_vello_cpu.rs` draws the
   test frame (glyphs included), shapes, shadows and a mask, cleared and
   drawn over existing content, within 4 of 255 per channel (3
   measured, floating-point against 8-bit blending).
4. The overlay as a `DisplayList`, with the player's controls through the
   `Sink`. Frames unchanged. Done (2026-12-18): `PlaybackControls::draw`
   and `labels::paint` take any `Sink` (`labels::draw` keeps its
   `vello::Scene` for the low-level examples), and a demo that paints no
   display list is drawn by Vello alone, as its scene used to ride in the
   overlay. Those examples, `VelloDemo` and `labels::draw` were removed
   later (2026-12-18): they demonstrated Vello, not Scenery. The overlay
   itself went on 2026-12-21, for `Sink::section`: a mark in the list that
   has what follows drawn in runs of its own, wherever in a frame a part
   changes apart from the rest.
5. The wgpu backend draws path runs with `vello_gpu`: each into the
   target with `SrcOver`, then submitted. Removed: the scratch texture,
   `CompositePipeline` and `composite.wgsl`, the Vello-only fallback
   (`SHAPES_PER_SCRATCH_RUN`, `Stats::scratch_runs` and `vello_only`),
   and the `STORAGE_BINDING` the target needed. Measured against the
   commit before with `benches/frames.rs` and the `sorting` bench (no
   instruction counts: callgrind can't drive a GPU). The bar, set after
   measuring: no worse on real scenes, with the cost on path-heavy ones
   written down. Done (2026-12-18); see "Measured" below.
6. Fork: one submit per frame (see "A submit per path run"). Declined
   (2026-12-18): it saves too little, and upstream has since chosen the
   submit-per-render contract; see that entry.
7. This section, the Crates table and 2b updated with what was measured.
   Done with step 5 (2026-12-18).

**Measured** (step 5, 2026-12-18). RTX 3080, Vulkan, 1920×1080, release,
pinned to the performance cores; before is the commit with classic Vello's
runs, scratch texture and Vello-only fallback. `benches/frames.rs`, CPU
then frame time (as in 2b's measurements):

| Scene | Before | After | Vello alone |
| --- | --- | --- | --- |
| 2k bars, curves under and over | 0.64, 0.95 ms | 1.35, 1.26 ms | 1.21, 1.19 ms |
| the same, in a plot clip | 0.70, 1.12 ms | 1.41, 1.32 ms | 1.22, 1.20 ms |
| 10k + 101 gradients, by Vello (26 runs) | 4.03, 4.19 ms | 1.82, 1.84 ms | 3.24, 3.14 ms |
| 10k and 50k simple shapes, shadows | unchanged | unchanged | |
| 500 curves, nothing instanced | 0.34, 1.55 ms | 12.4, 11.8 ms | 0.30, 1.89 ms |
| 50 layers of shapes and dashes | 5.91, 5.94 ms | 14.3, 14.0 ms | 5.77, 5.60 ms |
| axis strip, open | 0.21, 0.32 ms | 0.18, 0.16 ms | 0.22, 0.39 ms |
| axis strip, clipped | 0.24, 0.38 ms | 0.22, 0.21 ms | 0.26, 0.50 ms |
| axis strip, feathered mask | 0.25, 0.42 ms | 0.29, 0.27 ms | 0.25, 0.49 ms |
| axis strip, gradient overlay | 0.24, 0.38 ms | 0.18, 0.17 ms | 0.23, 0.50 ms |

The real scene, the `sorting` bench's middle frame (64 instances, two
lines of text in one run), by Criterion against a baseline saved in the
same session: frame 399 → 87 µs (−78%), CPU 325 → 171 µs; its text run
alone 369 → 63 µs. Vello alone is unchanged at 402 µs.

Why: a `vello_gpu` run costs about 40 µs of CPU against about 250 µs for
a classic Vello run through the scratch texture, so scenes of text and
shapes in several runs gain most. (Glyphs are prepared as paths: its glyph
atlas is off by default.) But `vello_gpu` flattens, strokes and makes strips on the CPU, single
threaded (0.5 has no multithreading or strip caching; SIMD is detected),
where classic Vello does it in compute shaders. A stroke spanning the
frame costs about 20 to 25 µs, a long dashed one more: 40 such curves
add about 0.7 ms, 500 add 12. The commit before won where many
instanced shapes met a few long paths (the bars scenes, by 15 to 25%);
where nothing is instanced it only matched Vello alone. For path-heavy
movies the player's `Backend::Vello` remains; a rasteriser trait to keep
classic Vello in the wgpu backend was weighed and declined: it would
pick one rasteriser per renderer while the winning case needs a choice
per frame, it keeps about 200 lines (scratch, composite, storage usage,
the lent renderer) for stress scenes, and upstream has moved classic
Vello to `research/` as experimental. Revisit if a real scene measures
CPU-bound on paths; the first answer then is a per-frame choice of
renderer, or strip caching or threads in `vello_gpu`.

**Risks and open questions.**

- **CPU cost.** `vello_gpu` makes strips on the CPU, which classic
  Vello does in compute shaders. Measured in step 5 (above): path-heavy
  scenes cost more CPU; real ones cost less.
- **A submit per path run, because of glyphs.** `render` uploads a run's
  strips, paints and config through a `StagingBelt` into the caller's
  encoder, in command order, so several runs could share one encoder.
  New glyphs break that: `render_to_atlas` rasterises them with its own
  encoder and submits at once, ahead of runs already recorded but not
  submitted, and it writes the resources those runs share (the config
  buffer is re-uploaded only when the size changes, so an earlier run
  would read the atlas's). Atlas clears and pixmap uploads use
  `queue.write_texture`, which also runs ahead of recorded commands. So
  step 5 submits each run before the next, as classic Vello's are today:
  no worse than now. The fork's fix (step 6) records the atlas work into
  the caller's encoder: `render_to_atlas` without its own encoder and
  submit, and the two `write_texture` calls (`clear_atlas_region` in
  `render/wgpu/mod.rs`, `write_pixmap_to_atlas` in `atlas.rs`) through
  the staging belt it already has. Three call sites, all `pub(crate)`:
  no public API changes, the WebGL backend and `text.rs` are untouched,
  and main has the same code. It saves one submit per path run after the
  first. It also fixes a second ordering bug: evicted glyph slots are
  zeroed with `queue.write_texture`, which runs before every command in
  the next submit, so an encoder holding more renders than glifo's
  `max_entry_age` (64 by default; a frame is one `render` call) could
  zero a glyph an earlier run in it still draws. With every upload in the
  encoder, renders sharing one behave as if submitted apart, which lifts
  the limitation `render`'s docs state. No flag: callers who submit
  after each render see the same order of GPU work. One behaviour
  change to handle: today a failed `render` has still committed its
  atlas work; after the change, a caller dropping the encoder on error
  leaves cached glyphs that were never drawn. The fix either forgets
  the glyphs that call added when it fails, or documents submitting
  regardless. Tests: two renders in one encoder, the second rasterising
  new glyphs, and more renders than `max_entry_age` with eviction,
  each against the same renders submitted apart; and the error path.
  About 40 to 60 lines with the tests, against 0.5.0.

  Declined (2026-12-18), for three reasons. **Too little to gain:** an
  extra submit after each run, added to step 5's renderer to measure
  what the fix would save, cost about 5 µs a run on the 26-run gradients
  frame (1.84 → 1.98 ms) and about 20 on the 50-layer frame (14.0 →
  15.4 ms), nothing measurable on two runs, and real scenes have one or
  two. **Upstream chose the contract:** open PRs on main build on
  submitting before the next render. #2130 (`render_to_encoder` for
  classic Vello) copies `vello_gpu`'s contract and says lifting it would
  need deferring buffer reuse until the GPU is done and recording atlas
  uploads in the encoder, adding that "nothing needs that yet". #2157
  evicts cached glyphs under atlas pressure, clearing their slots ahead
  of the next render, and asks for a submit before the next `render`.
  **No longer small:** after #2157 the fix would also have to keep
  every glyph a recorded but unsubmitted render draws from being
  evicted, tracking renders in flight until the GPU finishes, in code
  #2164 (WebGPU staging) is also changing. No upstream issue or PR
  proposes the fix. Scenery meets the contract: it submits before each
  `vello_gpu` run. Revisit if a real scene has dozens of path runs;
  then the contribution is an issue giving the use case (several
  renders sharing an encoder) and these costs, once #2157 and #2164
  have settled.
- **Alpha.** Both pipelines blend premultiplied, so the "background
  should be opaque" caveat (2b) may go; check with a transparent
  background before saying so.
- Target sizes are `u16` in `vello_gpu` (up to 65,535 pixels a side).
- Text: `glyph_run` takes the renderer's `Resources` (its glyph atlas),
  which the sink borrows per run.

## Text methods (planned 2026-12-19, decided 2026-12-22)

Every producer (scenery_2d's painter, so scenery_motiongfx's scenes, and
`scenery_ui`) lays text out with `scenery_text` and hands glyph runs to
`Sink::glyphs`. Each run says how it is to be drawn; a backend draws it
that way if it can, and otherwise as vector outlines.

### Methods

| Method | Suits | Where |
| --- | --- | --- |
| Vector (`vello_gpu`) | anything; the default and the fallback | today |
| Atlas | small, axis-aligned text (UI labels), hinted | `scenery_render_wgpu`, feature `text-atlas` (default) |
| Slug | text under any scale, rotation or perspective, exact | added when built, behind its own feature |
| MSDF | none yet: only for a measured case Slug and the atlas don't cover | not planned |

The CPU backends draw every run with `vello_cpu`'s glyph path.

### Choosing one: the producer says, explicitly

- `GlyphRun::method` is a `GlyphMethod`: `Vector` (the default, today's
  drawing) or `Atlas`. `Slug` joins it when it is built. There is no
  `Auto`: a run says what it wants.
- `scenery_ui` sets `Atlas`. scenery_2d and scenery_motiongfx leave the
  default; their choice is designed later, in those crates.
- **Never per-frame heuristics.** Choosing by the current transform would
  switch a run between methods as it animates, and hinted atlas glyphs
  differ visibly from exact outlines: text would pop when it starts to
  move. Moving and scrolling never switch method.
- **Falling back.** An `Atlas` run the atlas can't draw is drawn as vector
  outlines, never an error: one turned, skewed, flipped or scaled
  unevenly, a glyph with its own transform, a stroked run, one over 128
  physical pixels, one whose font has colour glyphs, or one that doesn't
  fit even after eviction. A uniform scale (the window's scale factor) is
  not a fallback: it is part of the size.

### Crates

- **`scenery_atlas`**, no wgpu: a general atlas over opaque keys and
  texture kinds, modelled on zgui's `zgui-atlas`. etagere packs; one
  page per kind starts at 1024 texels, doubles up to the device's limit
  (the GPU side copies what it holds into the larger texture), then
  evicts. Eviction is least-recently-used by generations (one per frame),
  one generation at a step, never anything the current frame uses, with
  a soft limit on the texels held. Uploads wait in a queue until the
  renderer sends them. Its tests use made-up images; there is no
  rasteriser trait until a second rasteriser exists.
- **Its `glyph` module**: swash's greyscale coverage and the glyph key.
  swash stays inside the module: the atlas, its keys and the wgpu side
  never name swash types. A font is identified by its bytes (the blob's
  id and the index in it) and its variation coordinates. Only greyscale
  glyphs are built now; colour emoji, SVG icons and images are later
  users of the same atlas, not atlases of their own.
- **`scenery_render_wgpu`**, feature `text-atlas`: the texture and its
  uploads, and an image kind in the shape pipeline (`kind.rs` composes
  the shader). It fits the 64-byte `Instance`, so glyphs batch with boxes
  and share their clips and masks. The kind draws a stored image tinted
  by a colour; an untinted (colour) image waits for an RGBA texture kind.

### Glyph pixels

- swash's greyscale coverage (about 130 KB, measured; the same skrifa
  0.44 as Parley), through one `ScaleContext` with a stable cache id per
  face, as zgui's `identity` builds it
  (`zgui-text-parley/src/raster/glyphs.rs`), so a face's hinting
  programs run once, not once per glyph.
- Hinting on for Windows and Linux, off on macOS, as native text there.
- Not glifo's atlas, which `vello_cpu` has: it records draw commands for a
  Vello renderer to run, its pages are RGBA, it would add submits, and it
  calls itself experimental. Its cache key is borrowed
  (`glifo/src/atlas/key.rs`: font, index, glyph, size, hinted, subpixel
  bucket, variation coordinates), and its limits: 4 horizontal subpixel
  positions, 128 px.

### Placement and sampling

- The key holds the size in physical pixels, so a change of scale makes
  new entries, and eviction removes the old.
- A glyph's origin snaps to whole pixels vertically and to quarter pixels
  horizontally: whole-pixel scrolling then never needs new glyphs.
- Glyphs are read exactly (`textureLoad`), never filtered: a glyph's
  image lies on whole pixels.

### The texture

- One R8 texture per renderer, so every window on a device shares it.
- New glyphs are rasterised while the frame is planned, before it is
  recorded, and uploaded together.
- If the device is lost, the CPU side drops every entry and rebuilds what
  the next frame asks for, by key.

### Gamma and contrast

- The standard correction (Windows Terminal's `dwrite.hlsl` formula, as
  GPUI's `shaders.wgsl` and zgui-render-wgpu's globals use it: gamma
  2.2, greyscale contrast 0.5), behind a switch. Its default is chosen by
  comparing the same font against native text and against `vello_gpu`'s
  text. Vector fallback text is uncorrected.
- Greyscale only; no LCD subpixel text.

### Stats

`Stats` gains atlas hits, misses, glyphs drawn and the texture's size.

### Order (about 1,000–1,500 lines with tests)

1. `GlyphRun::method`; `scenery_ui` sets `Atlas`; every backend still
   draws vector.
2. `scenery_atlas`, with tests that need no GPU: the atlas core with
   made-up images (keys, packing, growth, eviction, never evicting what
   the frame uses); the glyph module (hinted against unhinted output,
   subpixel buckets, scale changes).
3. The image kind in `scenery_render_wgpu`: WGSL, instances, plan,
   uploads, fallback, `Stats`.
4. Checks and measurements: compared with vector text by image; frames
   with moving and scrolled text before and after (callgrind on
   `scripts/callgrind/wgpu_plan`, and GPU timing); the gamma and contrast
   default.

All four done (2026-12-22).

### Results (2026-12-22)

- **Against outlines, by image** (`atlas_text_matches_vector_text`, 320 ×
  200, five lines at 12–24 px, one clipped, one at scale 1.5): a mean
  difference of 2.1 of 255 per pixel, 233 pixels past 96, all at glyph
  edges, where hinting moves them. Text moved by whole pixels draws the
  same pixels, moved, with no new glyphs; growing the texture keeps what
  it held. Images checked by eye; no window was.
- **Planning** (callgrind, `scripts/callgrind/wgpu_plan`, 10k letters at
  16 px in 100 runs): 0.77M instructions as outlines, where the cost is
  `vello_gpu`'s and not counted here; 3.47M from the atlas when every
  glyph is in it, the same when scrolled 37 px, and 15.9M for the first
  frame, which rasterises them. That is about 350 instructions a glyph:
  the lookup, the snap and the instance. Snapping by a truncating
  conversion rather than `f64::round` (a software routine without
  SSE4.1) took 11% off.
- **Frames** (`benches/frames.rs`, 1920 × 1080, RTX 3080 on Vulkan,
  median ms; the scene moves an eighth of a pixel, or scrolls a whole
  one, every frame):

  | 10k letters | CPU, outlines | CPU, atlas | frames back to back, outlines | atlas |
  | --- | --- | --- | --- | --- |
  | moving | 13.68 | 0.24 | 13.74 | 0.24 |
  | scrolling | 13.53 | 0.26 | 13.47 | 0.25 |

  Outlines that don't move reuse their prepared run and take 0.51 ms;
  atlas text takes the same whether it moves or not.
- **Gamma and contrast**: Fira Sans at 12, 14 and 16 px, light on dark
  and dark on light, against WPF's text (DirectWrite, greyscale, display
  formatting, so hinted), by the ink each puts down: outlines 13–15%
  less than native, plain atlas text 8–10% less, corrected atlas text 13%
  more light on dark and 19% less dark on light. The correction is right
  in direction for light text, but overshoots it and thins dark text
  further, so it is off by default (`Renderer::set_text_correction`).
  Uncorrected, atlas and fallback text also stay close in weight.
- **Not checked:** a window drawing atlas text (only off-screen images
  were looked at), macOS (where hinting is off), and colour fonts, which
  fall back by their tables.

## Partial redraw, shared (planned 2026-12-27)

Motion graphics often move a small part of the frame, and on the CPU drawing
pixels is most of what a frame costs. `scenery_ui` already draws only what
changed there; a movie in it is drawn whole. The aim is one way to say what
changed and to draw only that, for both, that layers and the GPU then use
without rework.

**Today.** The player's movie is a `surface()` node. It is painted straight
into the window's display list, which the one backend draws, so nothing is
copied between the two and a `canvas()` would only add a recording. But:

- a playing frame in which anything in the movie changed marks the node's
  whole box;
- `scenery_2d` keeps which rows' transforms and opacities were written, but of
  shapes, texts, clips, masks, gradients and shadows only that some were.

### Who does what

| Part | Where | Shared |
| --- | --- | --- |
| `Damage`: a few rectangles, merged as they overlap | `scenery_render` | yes |
| What an item covers: strokes, shadows, glyphs, clips, masks | `scenery_render`: a `Sink` that adds up areas rather than drawing | yes |
| Drawing only some areas; buffers older than the last frame | `scenery_present` and the backends, as now | yes |
| Layers: a picture kept in a texture, with its place and opacity | an item in `scenery_render`'s display list | yes |
| Which things changed | `scenery_ui`: its nodes' flags. `scenery_2d`: its rows | no |

The last isn't shared as the two have nothing alike there: a tree of nodes
restyled by events, and columns written by a timeline. Everything after "this
changed, and it covered this" is.

The sink that adds up areas is what keeps the areas right: an object is
measured by the code that paints it, so a new kind of shape or stroke can't be
painted and forgotten by its bounds.

### A movie's frame

`Movie` has a step before painting, which runs before the presenter chooses
what to draw (built 2026-12-28, without `Areas`):

```rust
/// Goes to `time`, and returns what looks different from the last update.
fn update(&mut self, time: Duration) -> Changes;
/// Paints the picture as last updated.
fn paint(&mut self, view: View, sink: &mut impl Sink);

enum Changes { Nothing, Everything /* then Areas(Damage) */ }
```

A movie that can't tell returns `Everything`. `update` isn't given the view:
areas are in that of the last `paint`, and one painted through another view is
drawn whole. `paint` is to be told the areas drawn, to leave out what isn't in
them. A capture paints whole frames.

For a scene, `World` keeps each drawn object's area as last painted. An
update takes the objects written, and all under them, adds where they were
and where they are, and what came and went. It is `Everything` when the
camera, the background, the drawing order or the view changed, and past either
of two limits, both to be measured:

- **so many objects changed** that working areas out costs more than it saves:
  an eighth of the rows to begin with, as in `World::update`;
- **the areas cover most of the frame,** as one large object moving makes them.
  Drawing them then costs what the frame does, and the CPU goes over the
  drawing once for each area.

The player hands the areas to the `Ui` for the surface node, through what the
timeline's playhead needs as well ([painting a part from outside an
event](scenery-ui.md#steps)). The dev tools' *Flash what changes* flashes the
damage the `Ui` has, so it shows a movie's as it is.

### Partly or whole, chosen each frame

Drawing only some areas isn't a Cargo feature. Which is cheaper differs from
frame to frame, so both have to be there, and a feature would only add builds
to test. Instead:

- each frame draws its areas, or everything past the limits above;
- each backend says whether drawing a part pays: `vello` and `vello_gpu` draw
  whole frames, so no areas are worked out for them;
- a switch for debugging draws every frame whole, to compare the two by eye
  and in tests.

### Comparing display lists instead (to measure before 4)

Areas can also be found without knowing what was written: paint the frame's
display list, and compare it with the last one, item by item or by a hash of
what touches each tile, as [Blick does for an immediate-mode
UI](https://blickeditor.com/blog/caching-an-immediate-mode-ui).

- **For it:** it needs no record of which rows changed, can't miss a change,
  and works for any movie, not only a `scenery_2d` scene. It could replace
  step 4, the largest.
- **Against it:** the whole list is painted and compared every frame, however
  little moved. A scene of many still objects pays the most.

It needs step 3's areas too, so it is measured after that, on the `frame` and
`scenery_2d` harnesses: the cost of comparing against that of painting the
list and of drawing its pixels. If comparing is a small part of the frame, it is
built in place of step 4.

### Layers

A layer keeps a node's or an object's picture in a texture, to be moved,
turned, scaled or faded without being painted again
([planned for the UI](scenery-ui.md#layers-planned-2026-12-23)). For both, it
is one item in the display list, holding a texture's key, its transform and
its opacity, and the backends draw it.

- **Damage is the same:** a layer that moved changes where it was and where it
  is. What it saves is painting its content, so on `wgpu` it helps even where
  whole frames are drawn.
- **For a scene** it suits a group of many objects, or heavy text and paths,
  that moves or fades as one. It is asked for, as `will-change` asks for it,
  never guessed: on the CPU each layer costs a pass over its area.
- **Scaling and turning** a texture blurs it, so its content is painted again
  once it has been scaled past some limit, as browsers do, or all along in
  a capture, where quality comes first.

### On the GPU

`wgpu` is to draw only what is damaged into a texture it keeps, and copy that
to the window ([planned for the UI](scenery-ui.md#paint-and-the-player)). It takes the same
areas from the presenter as the CPU, so nothing above changes for it. `vello`
and `vello_gpu` alone go on drawing whole frames, and gain only from frames
in which nothing changed.

### Order

Each is measured before the next, and of use alone.

- [x] 1. **A frame in which nothing changed isn't drawn** (done 2026-12-28):
  `Movie::update`, with `Nothing` and `Everything`. With step 11 of the
  [player](scenery-ui.md#steps); it helps every backend.
- [x] 2. **`Damage` in `scenery_render`,** and painting a part of a node from
  outside an event, a surface's too (done 2026-12-28): see [the UI's
  plan](scenery-ui.md#steps).
- [ ] 3. **The sink that adds up areas** (200–350), tested by drawing: no
  pixel an item touches is outside its area, on every kind of item.
- [ ] Before 4: measure [comparing display
  lists](#comparing-display-lists-instead-to-measure-before-4), which could
  take its place.
- [ ] 4. **A scene's areas** (400–700): which rows of each kind were written,
  the areas last painted, and painting only some.
- [ ] 5. **Layers,** when the UI's are built, for groups of a scene as well.
- [ ] 6. **`wgpu`'s partial redraw,** if measuring says it pays.

**What to check.** Partly drawn frames match whole ones pixel for pixel, over
the example scenes and seeks at random. Instructions and memory for the areas
kept, over the `frame` and `scenery_2d` harnesses: a scene in which everything
moves may not get noticeably slower. And the CPU's drawing time, on scenes
that move a little and a lot.

**Risks.** Many small things moving everywhere merge into nearly the whole
frame, where only the bookkeeping is left. Fixed strokes, which keep their
width as the camera zooms, and soft masks, which fade what is under them,
make an object's area depend on others'.

## Later

- **More shape kinds** as descriptors: capsules, rings, arcs, regular
  polygons, stars, arrowheads, so much explainer geometry stops being
  general paths. Each SDF kind is also a kurbo shape, so Vello and the CPU
  backend draw it as a path; the public `Sink::shape` arrives with the
  first one.
- **Custom kinds and shaders:** a kind defined outside the crate with its
  own WGSL, in its own pipeline, or an effect pass over a layer.
- **WESL** (imports, `@if` variants, shader packages through Cargo) when
  custom kinds arrive, so a user's kind can import the prelude's types
  instead of relying on concatenation. The WGSL files are kept
  import-shaped (shared types and helpers only in the prelude, kinds using
  only its names) so the move is mechanical.
- **`vello_hybrid`**, now `vello_gpu`: done, see "Vello GPU
  (2026-12-17)".
- **Caching unchanged path runs:** done for whole runs, see "Unchanged
  runs" above. One moving path still prepares its whole run again.
  Splitting paths that change from those that don't would narrow that
  here; reusing a single path's strips needs support in `vello_gpu`,
  offered upstream.
- **Text:** layout and shaping stay on Parley; how glyphs are drawn is
  in "Text methods": the atlas for UI text, Slug for scene text, vector
  as the fallback, MSDF only for a measured case. Room is left for, not
  built:
  - colour emoji (an RGBA texture kind, swash's colour sources);
  - SVG icons drawn once per size, tinted if single-colour, else colour;
  - images, sampled filtered;
  - LCD subpixel text, as a texture kind;
  - synthetic bold and italic in the glyph key (zgui and glifo have
    them);
  - `text-shadow` as a blur of the glyph image;
  - native rasterisers per platform (DirectWrite, Core Text, perhaps
    through font-kit) in place of swash in the glyph module;
  - hinting `Atlas` runs in `vello_cpu`, so CPU and GPU UI text match;
  - measuring `vello_cpu`'s built-in glifo atlas (`.atlas_cache(true)`);
  - Slug for scene text: evaluate
    [sluggrs](https://github.com/folknor/sluggrs) (version 0.1, built
    with an LLM) before porting the method; it is a Rust crate, so "no
    Rust crate" no longer holds;
  - underlines, selections and carets are boxes, and need nothing from
    the atlas.
- Layers with their own camera and projection, composed in order (one
  layer draws straight to the target); a future 3D layer is one more
  pipeline.

## Several gradients in one fill

Built 2026-12-25. CSS gives a box any number of backgrounds, painted over
each other and over its `background-color`, and rounds them together
([CSS Backgrounds 3](https://www.w3.org/TR/css-backgrounds-3/)). Drawn as
as many boxes, each has its own antialiased edge, and the lower ones show
along round corners. `Fill::Gradients` takes a slice of `PlacedGradient`s,
the first on top, which are blended first and cut by the shape once.
`Fill::Gradient` stays for one, borrowed, with nothing to put in a slice.

- **A colour under gradients is in the lowest one's stops**
  (`PlacedGradient::lay_over`), where it costs nothing on any backend.
  Stops interpolated premultiplied over one colour are the same as each
  stop over that colour, interpolated. That holds only for premultiplied
  stops mixed in the space they are blended in, sRGB: `vello_common`
  honours a gradient's own colour space. Under any other gradient the
  colour becomes a gradient of its own, the same at both ends.
- **The display list** keeps them in a row in its gradient table, whose
  entries are `PlacedGradient`s, so a list is read back as a slice of it.
- **wgpu:** the box stays one instance. `Record::info`'s last word is one
  more than the record under it, and the shader blends down that chain
  before it applies coverage, stopping at an opaque pixel. The vertex shader
  gives the point in the top gradient's space; those of the others are
  worked out per pixel. If the shader can't draw one of them, all their
  records and stops are taken out again and the shape goes to Vello.
- **Vello, `vello_cpu`, `vello_gpu`:** a sharp box whose edges are on whole
  pixels (`RoundedBox::fits_pixels`) is a rectangle for each. Any other
  shape, a sharp box between pixels too, opens one layer clipped to it and
  draws in it rectangles reaching two pixels past it (`layer_area`), so only
  the clip has an edge there.

**Tiling** (`background-repeat`, [a step of its
own](scenery-ui.md#steps)) is a tile added to `PlacedGradient`, which is
`#[non_exhaustive]` for that: each gradient has its own, as in CSS.
`lay_over` then gives a tiled gradient that leaves gaps a colour under it
rather than in it.

**Tests.** `test_util::several_gradients` is held to the usual bounds on
wgpu against Vello and Vello CPU (a mean of 0.60 and 0.22 of 255, differing
visibly only where curves are antialiased) and on `vello_gpu` against Vello
CPU. `css_gradients` holds the kinds only CSS makes (circles that start
away from their centre, part of a turn, two colours in one place) to Vello
CPU on both GPU backends; Vello itself, sampling at pixels' corners, has a
sharp change up to a pixel away. `stacked_gradients` puts opaque blue over green in a round box, a
turned one, a circle and a path; no backend shows any green.

**Cost of one gradient**, by callgrind (`scripts/callgrind/wgpu_plan` and
`vello_cpu`), 10,000 round boxes or 1,000 on the CPU, before and after:

| | Before | After |
| --- | --- | --- |
| recorded in a display list | 5,660,525 | 5,400,526 (−4.6%) |
| planned for wgpu | 13,804,696 | 13,554,696 (−1.8%) |
| painted into `vello_cpu`, sharp | 2,867,110 | 2,873,104 (+0.2%) |
| painted into `vello_cpu`, round | 13,988,982 | 13,999,978 (+0.1%) |

Handling several puts a second call beside the common one, which stops LLVM
inlining it: 30 to 50 instructions a box. Copying stops as memory, and not
converting those that are sRGB already, more than pays for that.

## Verification

- **Same frames:** every example is sampled at 59 times (forward steps
  and jumps back and forth) and each frame's `vello::Scene` encoding is
  fingerprinted (all streams, glyph runs by font bytes). The fingerprints
  recorded with `vello_motiongfx` must match after the move. Set
  `MGFX_FINGERPRINTS=<dir>` when running the examples' tests to write them.
- **Cost:** instruction counts (callgrind) for drawing a mixed scene of
  2,000 objects, warm and cold, before and after. The display list adds a
  pass, which must not make encoding measurably slower.
- `vello_motiongfx`'s tests move with the code they test.

## 7a results

- **Same frames:** all 708 fingerprints (12 examples, 59 frames each)
  match the ones recorded with `vello_motiongfx`, and the 51 renderer
  tests, which compare encodings against scenes built with direct Vello
  calls, pass unchanged in `motiongfx_2d`.
- **Cost** (instruction counts, 2,000 mixed objects): +3.0% per warm frame
  (197M to 203M for 20 frames) and +7.4% for the cold first frame, where
  the list's buffers grow once. What remains is writing each item and
  stroke into the list and reading it back, about 60 instructions per item
  against roughly 4,900 per object for painting and Vello encoding
  together; `#[inline]` on the list's push methods took it from +4.2%.
  7b step 1 removed it: the Vello path now records directly.
