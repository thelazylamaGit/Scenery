# Scenery and MotionGfx: plan

Status: implementation in progress. Text, rendering and phase 8 storage exist;
phase 9 authoring foundations and the audio split are implemented. Graphics
integration, host migration and example migration remain open. Work proceeds
within the approved migration scope; repository creation needs approval.
"Future" sections record directions to keep possible; they are not
instructions to build them.

## Goals

- Animation targets that are plain data where they can be, so scenes can be
  serialised, shown in an editor, edited in a node graph and hot reloaded.
- A `.back()` that returns a property to where it would have settled, even
  when it was interrupted (like a CSS transition).
- **Scenery**: a family of standalone 2D crates with no dependency on
  MotionGfx and no compromise between its two uses:
  - a data-oriented **canvas** world (`scenery_2d`) built for many
    objects changing every frame: motion graphics and timeline animation
    first, with simulated effects alongside. Games are out of scope: Bevy
    and others exist for them, and MotionGfx already works with Bevy
    through `bevy_motiongfx`;
  - a retained, incremental **UI** framework (`scenery_ui`, future) built
    for small changes doing small work, as zgui does;
  - shared, policy-free libraries underneath both: text, rendering,
    windowing and input, audio.
- MotionGfx stays world-agnostic. Scenery connects to it through one
  integration crate, `scenery_motiongfx`, the way Bevy connects through
  `bevy_motiongfx`.
- Authoring stays as flexible as today: signals, `.map`, `computed!` and
  `.fill(signal)` while building objects.

## Decisions

| Question | Decision |
| --- | --- |
| How targets are stored | Unchanged: closures. Returns (`.back()`) are actions without a closure, resolved while baking. A data form of `.to()` is deferred; see "MotionGfx changes". |
| `.back()` semantics | Returns to the value the property would have settled at without this animation. Resolved while baking. Sampling doesn't change. |
| `.wait(d)` | Sugar for `chain([self, wait(d)])`; the counterpart of `.delay(d)`. |
| Reactivity in `computed` | Stays as Rust closures. A data expression form only arrives with a node graph or scripting language. |
| Shared reactivity between timeline and UI | No. The timeline keeps authoring's prepared `BindingPlan`. A future UI picks a fine-grained system (`reactive_graph` is the lead candidate). |
| Middle 2D layer (`motiongfx_2d`) | Removed. Explicit integration crates instead. |
| Naming | `motiongfx_*` for crates that work with any world; `scenery_*` for the framework; `scenery_motiongfx*` for the integration. |
| World storage | Built for motion graphics and timelines: a node table (hierarchy, transform, opacity, draw order) as columns, one dense table of structs per kind, typed generational IDs, change bits per row. Designed and measured in [scenery-2d.md](scenery-2d.md). Simulations that step forward work but don't drive the design; games and open-ended simulations are better served by an ECS (Bevy, or a separate crate). |
| Parallelism | Data parallelism inside fixed pipeline stages, behind a feature. No system scheduler. |
| Adding and removing objects | Supported in the world and on the timeline (lifetimes that respawn on seek). |
| Inline reactive fields | Integration-owned builders use existing typed `Input` / `ObjectDefinition` preparation. Scenery objects stay plain data. Import the appropriate prelude to retain `Circle::new(radius.map(..)).fill(RED)`. No shared `IntoField` extension machinery. |
| Macros | None that hide design. Kinds, fields and capabilities are ordinary traits and types. A `macro_rules!` may later remove purely mechanical repetition, written after the hand-written version exists. |
| Canvas and UI | Separate worlds, pipelines and reactivity, each optimised for its workload. They share only policy-free libraries (text, rendering, windowing and input, audio, easing and springs). See "Canvas and UI". |
| UI authoring | A builder API first. Later a Svelte-like component DSL (markup, Rust in place of `<script>`, scoped styles) that compiles to the builder API. |
| GUI, now and later | Now: zgui for GUI (the editor), showing the canvas through `zgui-wgpu`'s surface element. Later: our own `scenery_ui`, Stylo-free, taking much from zgui's design, reusing Scenery's shared crates and driven by the custom DSL. See "Relation to zgui". |
| Rendering | `scenery_render`: our own wgpu renderer with instanced pipelines for simple shapes (rects, rounded rects, circles, rings, borders, capped lines, box shadows, atlas glyphs) and Vello as one pipeline for general paths, dashed and joined strokes, and SVGs. Static vector content is rasterised once into an atlas. A display-list interface, as `zgui-render` has. It replaces `vello_motiongfx`. Instanced becomes the default once measurement and image comparison confirm it; a Vello-only mode stays as the reference, fallback and benchmark baseline. |
| `scene.add` | Kept: immediate and typed (unlike Bevy's deferred, untyped `spawn`). |
| Layout | Optional, per subtree, using [cephal](https://crates.io/crates/cephal) (zgui's engine) directly over the node table, through its `LayoutTree`/`CacheAccess`/`Incremental` traits. No abstraction over several engines: users write a small layout vocabulary of ours (`row`, `gap`, `align`, …) that one module converts to cephal styles. Layout and animation compose through separate transform layers. |
| Invalidation | Each field description states what changing it invalidates (transform, paint, shape, layout), like a browser's compositor/paint/layout tiers. |
| Serialisation | Scenery saves worlds. `motiongfx_scene` saves animations that refer to named fields, resolved by the integration. |
| 2D and 3D | Separate worlds (`scenery_2d`, future `scenery_3d`) sharing generic machinery, extracted into `scenery_world` only when 3D starts; one authoring API over both; the renderer composes layers. See "2D and 3D". |
| Why split at all | Ownership and reuse: the renderer and world are meant for experiments beyond timelines (sims, effects, UI). The split is done with the storage rewrite, built once in its final form, not as a 1:1 move first. |
| `motiongfx_authoring` | Moved into `scenery_motiongfx`; generic authoring remains intact while direct Scenery graphics builders are migrated. Core stays world-agnostic. |
| Audio | `scenery_audio` is the engine, voices, decoding, mixer and output, with no MotionGfx dependency (a simulation can trigger sounds directly). Instruments and samples as `Animation`s, and scores built from a compiled scene, go to `scenery_motiongfx`. |

## Target architecture

### Crates

```
MotionGfx (agnostic of any world)
  motiongfx_interp     interpolation, springs                      no_std
  motiongfx            timeline, bake (incl. returns), sample     no_std
  motiongfx_scene      serialisable animation documents

Scenery shared libraries (no MotionGfx dependency, no world of their own)
  scenery_text         shaping, layout, glyph mapping; later editing support
                                                         (was motiongfx_text)
  scenery_render       paint sink and display list   (was vello_motiongfx)
  scenery_render_*     backends, one crate each, named after the library they
                       wrap: _vello, _vello_cpu, and _wgpu (our instanced
                       pipelines, Vello for general vectors; later atlases,
                       layers, effects, retained recordings for UI)
  scenery_winit        window, surface, input events, accessibility adapter,
                       frame loop               (window half of scenery_player)
  scenery_audio        instruments, voices, mixer, output (engine half of motiongfx_audio)

Scenery 2D world (no MotionGfx dependency)
  scenery_2d           world: nodes, kinds, optional sets, transforms,
                       camera, draw order, change versions, registry
  future: canvas layout through cephal (feature or scenery_2d_layout)
  future: scenery_3d, and scenery_world for the machinery both share
                       (see "2D and 3D")

Scenery UI (future; no MotionGfx dependency)
  scenery_ui           document tree, styles, incremental style → layout →
                       paint pipeline, events, focus, accessibility, widgets
  scenery_ui_dsl       Svelte-like component compiler targeting the builder API

Integration
  scenery_motiongfx    authoring (absorbs motiongfx_authoring: Animation,
                       Scene, signals, computed, bindings, springs),
                       model, handles, field descriptions, builder hook,
                       Interpolation markers (absorbs peniko_motiongfx),
                       timeline sound events, playback module,
                       features: text, audio, layout, player (window)
  zgui_editor          zgui UI on scenery_motiongfx; shows the canvas
                       through zgui-wgpu's surface element

Unchanged and outside this work: bevy_motiongfx (excluded from the workspace)
```

Removed at completion: `motiongfx_2d`, `motiongfx_authoring`, `motiongfx_text`,
`motiongfx_audio`, `peniko_motiongfx`, `vello_motiongfx`,
`scenery_player`. Their contents move as listed.

Guard rule: no `scenery_*` crate except the integration depends on a
`motiongfx` crate, apart from `motiongfx_interp` (easing and springs, which
has no timeline and could later be renamed to reflect that). A Scenery-only example
proves this with every change, and `scenery_render`'s `independence` test
checks the manifests.

No standalone Scenery crate currently uses the permitted `motiongfx_interp`
exception; audio does not need it either. The exception remains available for
easing/springs without a timeline dependency.

Repository (done 2026-12-04, differently: the integration and examples
moved too, and the MotionGfx fork keeps only core; see
[the split](backend-separation.md#repository-split)). Scenery moves to its
own repository when it stands alone:
`scenery_2d` exists with `motiongfx_2d`'s world, MotionGfx keeps only the
`scenery_motiongfx` integration, and the APIs have settled enough that
changes don't routinely span both. Until then the crates live in this
workspace so changes across both stay atomic, and the move is mechanical
(`git filter-repo` or `git subtree split` keeps their history). A plain
`scenery` umbrella crate, re-exporting the family behind features as
`bevy` and `xilem` do, comes with the move, when there is a family to
gather and outside users to serve.

### What moves where

| Today | Goes to |
| --- | --- |
| `motiongfx_2d`: `Canvas`, shapes, geometry, styles, transforms, parenting, draw order, camera, background | `scenery_2d` |
| `motiongfx_2d`: `Object<T, M>`, `Handle<T>`, field markers, capability traits, `bind_mut` targets, `Model2d`, aliases | `scenery_motiongfx` |
| `motiongfx_text`: shaping, layout, glyph mapping, bounds | `scenery_text` |
| `motiongfx_text`: `Interpolation` impls (`FontWeight`, …) | `scenery_motiongfx` (local marker type) |
| `peniko_motiongfx` | `scenery_motiongfx` |
| `motiongfx_authoring` | `scenery_motiongfx` (implemented) |
| `motiongfx_audio`: synthesis, samples, voices, output | `scenery_audio` |
| `motiongfx_audio`: `instrument.note(..)` as an `Animation` | `scenery_motiongfx` (`audio` feature) |
| `vello_motiongfx`: drawing, caches | `scenery_render` (drawing API) and `scenery_2d` (walking the canvas world into it) |
| `scenery_player`: window, surface, event loop | `scenery_winit` |
| `scenery_player`: clock, play/pause/seek, audio sync | `scenery_motiongfx::playback` |
| `scenery_player`: keyboard controls, preview window | `scenery_motiongfx`, `player` feature |

## MotionGfx changes

### `.back()` and `.wait()` (phases 1-2)

Designed in [back.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/back.md): where a property returns to (its settled
value, also after interrupts), the additive core API (`back`,
`back_builder`, `TrackFragment::with_back`), how baking resolves it, the
authoring syntax and the tests.

Fixed targets were later added in their own column, next to closures
(`TimelineBuilder::to`); see [back.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/back.md) for what shipped and the
measurements. Findings from the first attempt, a `Target` enum per action,
so they need not be rediscovered:

- `.back()` doesn't need it: core stores returns without a closure and
  resolves them while baking.
- Its only measured gain was about 6% of build time for authored scenes
  (one heap allocation per captured value, at compile, never per frame). A
  closure that captures nothing already allocates nothing, so direct core
  users with inline constants gain nothing.
- Offset and multiply can't be data in core: their operand is often a
  different type from the field (a `Point` plus a tuple), so storing them
  means a column per type pair and dynamic dispatch again. They stay
  closures; documents describe them through `motiongfx_scene`'s named ops.
- Storing an enum of target kinds per action pads every closure entry to
  the largest kind (measured: +8 bytes for small types, +40 for `Affine`).
  A future closure-free kind belongs in its own column.
- Making core targets clonable with `Arc` regressed building with
  capture-less closures by 10-16%: `Arc::new` always allocates, while a
  boxed zero-sized closure doesn't.

It can return as one more closure-free action kind, next to returns, if
build time starts to matter (for example hot reload recompiling often).

### Sorting flash (phase 3)

```rust
// before: a glow signal per bar, a mapped fill, a Bar struct
fn flash(&self, value: usize) -> Animation {
    let glow = &self.bars[value].glow;
    all([
        chain([glow.to(1.0).over(LIGHT_TIME), glow.to(0.0).over(FADE_TIME)]).interrupt(),
        self.instrument.note(bar_note(value)).over(NOTE_TIME),
    ])
}

// after
fn flash(&self, value: usize) -> Animation {
    all([
        self.bars[value].fill().to(WHITE).over(LIGHT_TIME).back().over(FADE_TIME).interrupt(),
        self.instrument.note(bar_note(value)).over(NOTE_TIME),
    ])
}
```

`Bar`, the 64 `glow` signals and their 64 binding nodes go away. Measure the
sorting bench before and after.

## The canvas world (`scenery_2d`)

The storage design itself, with its open questions and measurements, is
in [scenery-2d.md](scenery-2d.md); where the two differ, that document
wins. This section keeps the reasoning that led to it.

### Three layers of storage

```
node table     every object: parent, ordered children, local transform,
               layout offset, world transform, visibility, clip, draw layer
               (dense; a traversal-order array, parents before children)
kind tables    Rectangles, Circles, Paths, Texts, …: render data per kind
               (dense columns, typed generational IDs)
optional sets  Layout, LayoutResult, Interactive, Focus, user components
               (sparse sets keyed by node, EnTT-style)
```

- **Kind tables** are column-oriented (struct of arrays). Hot fields used by
  rendering (transform, size, fill, opacity) are separate columns. Cold fields
  (stroke dash, cap, join) are grouped. The prototype tunes this.
- **Typed IDs** (`RectId`) mean that `.fill()` on a handle is checked when
  compiling. With an ECS, handles would be untyped entities and a missing
  component a runtime error.
- **Variable-size data** (path commands, strings) lives in arenas, with
  handles in the columns.
- **Custom data** on any object: an optional set defined by any crate.
- **Composite objects** (a plot, a labelled arrow): a subtree of built-in
  nodes under a group node. This covers most custom objects and keeps them on
  the fast rendering paths.
- **New kinds of primitive**: `Kind` is a trait. A user crate defines a kind
  table, registers it once and supplies its render function. Access stays
  typed (no type lookup per sample).

Why not a general ECS: our object kinds are a small fixed set, objects don't
change kind, and the frame is a fixed pipeline. This is ECS-shaped storage
(kind tables are archetypes declared at compile time, optional sets are
EnTT's sparse sets) without runtime composition or a scheduler, which is
what costs an ECS typed handles and per-access type lookups. Storage is
tuned for motion graphics and timelines; the cost of that, slower queries
across several optional components, falls on game-like code we don't
target. An archetype ECS (Flecs,
`bevy_ecs`, `hecs`) is best at runtime-composed component sets and
scheduling systems, which we don't use. Per-kind tables are effectively
archetype tables declared at compile time. Optional sets give EnTT's
strengths where data really is optional. If Scenery ever needs
runtime-composed objects, revisit then.

### Object lifetimes

- `world.add(..) -> RectId` and `world.remove(id)` are immediate and O(1)
  (swap-remove plus a generational index), for simulations and tools.
- On a timeline, an object has a **lifetime**. Every object the timeline
  uses is added once, and its lifetime switches it with
  `world.set_active(id, false)` and `true` (CSS's `display: none`,
  Unity's `SetActive`): an inactive object keeps its ID, data and caches,
  isn't painted or updated, even when its parent moves, and costs nothing
  per frame; activating recomputes it from where its parent is then.
  Seeking never allocates and compiled IDs stay valid. Measured in
  `docs/scenery-2d.md` (M4, and "Inactive objects aren't updated").
- In `scenery_motiongfx`, `handle.set_active(..)` sets a node's discrete
  `active` field instantly, and `.active(false)` builds an object that
  enters later. Core replays them like any other change, so
  a seek applies only the ones it crosses, forwards or backwards.
- Lifetimes are separate from opacity: a fade is how an object looks
  within its lifetime, so authored fades and lifetimes never fight.
- **Intro and outro transitions** (as Svelte's `in:`/`out:` or Vue's
  `<Transition>`) are plain animations: entering activates the object and
  plays its intro; exiting plays its outro and deactivates the object at
  the outro's end. A timeline knows the future, so unlike Svelte nothing
  has to keep a removed object alive. Reusable transitions (fade, pop,
  write-on) are functions returning an `Animation`, chains around
  `set_active(true)` and `set_active(false)`. Live, untimed transitions need a clock and
  belong to `scenery_ui`.
- **Layout will build on this.** An inactive object is left out of
  layout, as `display: none` is, so entering and exiting reflows its
  siblings. When the layout API lands, decide whether lifetimes also need
  a variant that keeps the object's space (CSS's `visibility: hidden`),
  how a reflow on enter and exit animates (decided in
  [layout.md](layout.md): `remove()` leaves the flow, exits in place, then
  deactivates), and that layout skips inactive subtrees as propagation
  does.
- If memory matters in very long timelines, hidden objects can drop
  their render caches and rebuild them when they return; their IDs and
  data stay.

Uses: different bar counts per sorting algorithm, transitions between scenes
with different objects, freeing off-screen objects in large zoom-outs.

### Transforms

```
world = parent_world × layout_offset × local_transform
```

Layout writes `layout_offset`. Animation and simulation code write
`local_transform`. A laid-out box can still move, scale or `.back()` without
fighting its layout (CSS keeps `transform` separate from layout the same way).
Nodes with no parent and no layout have `world = local`, so flat scenes pay
nothing for hierarchy.

### Simulated effects

Time belongs to the driver, not the world: the timeline seeks, a
simulation steps. Each effect picks one of three forms:

- **A function of time** (`generate`): seekable and stores nothing.
- **Recorded:** steps or checkpoints kept while compiling, as `simulate`
  does now; seekable at the cost of memory.
- **Live:** steps forward only and can't seek (the editor shows it in a
  live mode).

All three write the same columns, so the world needs nothing per form.

### Change tracking and the registry

- A version per column and per chunk (not per element). Render caches and a
  future retained UI redraw only what changed. Animation pays one cheap
  version bump per written column.
- A static description of every kind, component and field (names, value
  types, invalidation tier), written as ordinary trait impls (see "Rust
  patterns"). Serialisation, the integration's field resolution and a future
  node graph all read it.

### Frame pipeline and invalidation tiers

The host calls each stage explicitly; there is no plugin system or scheduler:

```
sample → bindings → layout → bindings that read layout → transforms
       → text layout → render preparation → render
```

Each field description states what a write invalidates:

| Tier | Examples | Work after a write |
| --- | --- | --- |
| Transform | `local_transform`, `layout_offset` | propagate that subtree (nothing for flat nodes) |
| Paint | fill, opacity, stroke colour | instance data only |
| Shape | path, text content, font size | rebuild that object's geometry or text layout |
| Layout | gap, padding, size of a laid-out node | re-run layout for its layout root, write `layout_offset` |

The sampler marks the right stages dirty from the tier, so a scene that only
animates transforms and colours never runs layout or shape rebuilding (the
browser's "compositor-only properties" fast path).

### Parallelism

Data parallelism inside each stage, behind a feature (Wasm and no_std may
lack threads):

- Sampling: columns are separate `Vec`s, so Rust gives disjoint `&mut`
  borrows without `unsafe`, and each column splits into chunks. Core's
  sampler is one sequential loop over its queue: phase 5 gave each clip
  its own sampler but kept the queue's write order, so splitting the
  writes into independent groups to run in parallel is still to design.
- Transforms: parallel subtrees from the traversal order.
- Render preparation: per kind, then per chunk.
- Text layout: one task per changed text.
- Bindings: parallel graph levels only if measurements justify it.
- Vello encoding: possibly chunks encoded into separate scenes and appended;
  untested.

Requirements designed in now: no global mutable state, separately borrowable
columns, `Send + Sync` closures (authoring already requires them). Measured
at 10k+ objects; at 64 bars threads cost more than they save.

## Integration (`scenery_motiongfx`)

Authoring and audio foundations are implemented; see the
[migration record and instruction counts](scenery-integration.md) and the
[original audio audit](scenery-audio-audit.md). `scenery_audio` has no MotionGfx
dependency, including `motiongfx_interp`. Its controller triggers sounds
directly. `scenery_motiongfx::audio` owns sound animations, compiled-scene
collection and timeline playback. Window clock/audio synchronization remains
in the old host until phase 11.

### Sources for core

Kind data is lent through `World::get_mut`, which sets change bits. Node
transforms and opacity live in their columns and need typed projection sources
in the integration. This mapping remains part of the graphics migration;
there is no extra evaluator or shadow copy of the world.

### Builders and `.fill(signal)`

Integration-owned builders prepare existing `Input` values through
`ObjectDefinition` and insert plain data into Scenery's world. Rust's orphan
rules prevent adding inherent methods to Scenery's types, but permit local
builders with the same short names, imported through a prelude:

```rust
let radius = signal(3.0);
scene.add(Circle::new(radius.map(|r| r * SCALE)).fill(RED));
```

Named reusable computed descriptions are borrowed; inline descriptions can
move. A private compile-checked Circle prototype covers constants, inline
computations, borrowed reusable computations and backward sampling. The
public builders are `scenery_motiongfx::canvas`'s.
Scenery's own `Circle::new(3.0)` and `world.add(..)` accept plain values.
There are no `IntoField`, `Extension` or `Build<K, X>` hooks in Scenery.
`scene.bind(handle.field(), &signal)` remains the explicit alternative.

Builder preparation happens during insertion, using existing bindings; no
new per-frame wrapper or dispatch is introduced. Current instruction counts
cover authoring foundations on the old Canvas backend. The Scenery graphics
port must independently pass parity and instruction counts.

### `scene.add`

Kept. It calls `world.add`, records the object for compiling and returns a
typed handle. Building is single-threaded and immediate, so Bevy's deferred
`Commands::spawn` (made for parallel systems) has no advantage here.

### Playback and the player

- `scenery_motiongfx::playback`: clock, play/pause/seek, looping, audio sync
  (`audio` feature). No window; the editor uses it too.
- `player` feature: keyboard controls and the preview window on
  `scenery_winit`. Becomes its own crate only if it grows its own UI.

### Layout animation (`layout` feature)

Designed in [layout.md](layout.md), which wins where the two differ.

- **Animated layout inputs** (gap, padding, sizes, `grow`): layout
  re-runs for that subtree on each sample. Seeking works because layout is a
  pure function of its inputs.
- **Structural and discrete changes** (insert, remove, reorder, a new
  layout): FLIP computed while compiling. Each moved node gets the offset
  from its new box back to its old one, drawn over the live layout and
  tweened to zero, as Framer Motion does, so changes to other inputs
  during the transition still end exactly in place. Playback costs a
  tween per moved node.
- Timing, interruption and removal follow Framer Motion, GSAP Flip and the
  Web Animations API.

## Reactivity

- Timeline: authoring's `BindingPlan`, prepared once, sorted, pulled once per
  sample, deterministic for backward seeks. Unchanged.
- `BindingPlan` gains "layout" as a node in its order, so a `computed` that
  reads a laid-out size runs after layout.
- UI: push-based fine-grained reactivity with effects and owned cleanup:
  `reactive_graph` (from Leptos) behind `scenery_ui`'s own wrapper and its
  `reactive` feature ([scenery-ui.md](scenery-ui.md)). Only `scenery_ui`
  depends on it.
- The two meet at the world: UI writes columns, the editor's inspector reads
  sampled values from the world.

## Serialisation and node graphs (future)

- `scenery_2d` saves and loads worlds (and `scenery_ui` documents, later): entities and components through the
  registry, `serde` behind a feature. Useful without MotionGfx too.
- `motiongfx_scene` saves animations that refer to entities and named fields
  (`FieldRef("Fill", ".color")`). `scenery_motiongfx` resolves names through
  Scenery's registry. Its current per-field "stage" seeds become a reference
  to a Scenery world snapshot.
- Gaps to fill in `motiongfx_scene` then: `any`, markers, sounds,
  `.interrupt()`, `.back()`, springs, object creation, bindings as named
  nodes. Evaluate its compiler and registry fully before extending them.
- A node graph lists nodes from the registry (components, animatable fields,
  their types) and emits `Target` values. Its expressions plug into the
  `BindingPlan`'s node slots alongside Rust closures.
- Data, not closures, also enables hot-reload diffing: compare old and new
  animation data and rebake only changed tracks.

## Rendering (`scenery_render`)

Vello encodes the whole scene on the CPU and runs its full compute pipeline
on the GPU every frame. A kept `Scene` can be appended again to skip CPU
encoding of unchanged content, but the GPU work repeats. For many simple
shapes an instanced renderer is cheaper: one instance (about 48–64 bytes) per
shape, only changed instances uploaded, antialiasing from a distance
function in the fragment shader, one draw per batch. It also needs no
compute shaders. zgui's `zgui-render-wgpu` uses this split (instanced marks
plus Vello for vectors) and is the reference to study (Apache-2.0; borrow
with attribution, don't depend on its internal crates).

| Instanced pipelines | Vello pipeline |
| --- | --- |
| rects, rounded rects, circles, ellipses, rings, borders | general paths, Béziers |
| straight lines with caps; possibly triangles and chevrons | dashes, joins, open path strokes |
| box shadows (analytic blurred rounded rect) | SVGs |
| glyphs from an atlas (UI text) | text under heavy scale animation (to measure) |
| atlas copies of static vector content rasterised once by Vello | vector content whose shape changes |

### Text rendering methods

How glyphs become pixels is the backend's choice, never `scenery_text`'s:
`scenery_text` shapes and lays out text into positioned glyphs (and glyph
outlines), and the display list carries glyph runs (font, glyph IDs,
positions, colour), so a new method changes no scene or text code.

- **One method per renderer**, set where the host creates it; one method
  suits a whole scene. Today every backend draws glyphs with Vello.
- **Path effects always use Vello outlines**, whatever the setting:
  strokes, write-on and text turned into paths only exist as paths.
- **A backend without the chosen method draws with Vello**: the same
  picture, only slower, and `Renderer::stats` reports it.
- **Variant names say what the method is**, with its trade-offs in the
  docs: a GPU curve method such as Slug (exact at any scale, the likely
  first), an MSDF atlas (rounds sharp corners at extreme zoom) or a bitmap
  atlas (crisp small static UI text). The choice is fixed per renderer, so
  text never changes method mid-animation, unlike renderers that pick by
  on-screen size.
- **No setting exists until a second method does:** the enum arrives with
  the first non-Vello method. A per-text override waits for a real need,
  most likely `scenery_ui`'s static text.
- **Per-glyph transform and colour** on glyph runs arrive with phase 8's
  Text kind, for staggered and per-letter animation. Curve methods draw
  them per instance; Vello splits the run where they differ.

Hard parts, all inside `scenery_render`:

- **Draw order across pipelines.** Batch only where no other pipeline's
  content lies between in draw order; regroup batches whose bounds don't
  overlap. Vello output is rasterised separately and composited as a quad in
  order.
- **One colour and blending convention for every pipeline.** Premultiplied
  values, one encoding, attachment formats that don't silently move blending
  into linear light (zgui documents this trap: 50% grey over white reads 191
  as CSS specifies, 225 with an sRGB attachment).
- **Matching antialiasing** between distance-function AA and Vello coverage.
- **Effects** (layer blur, masks, layer opacity) as our own passes over both
  pipelines; Vello alone has no general blur.
- **Partial redraw** into a persistent target, for the UI.
- **Layers.** The display list composes layers in order into one target,
  each drawn by its own pipelines with its own camera and projection. A
  frame with one layer draws straight to the target, so 2D-only frames pay
  nothing for this. A future 3D layer is one more pipeline, not a redesign.

Measure before moving anything: instanced quads vs Vello on 10k shapes, CPU
and GPU time per frame (GPU via timestamp queries).

Defaults and modes:

- Instanced pipelines for simple shapes and Vello for the rest become the
  default once three things hold: it is measurably faster, draw order
  across pipelines holds up (scenes that alternate pipelines often are
  benched specifically, since each run of Vello content is its own pass),
  and image comparisons against Vello show no visible differences in
  edges, thin strokes or corners.
- A Vello-only mode stays, as an option rather than a crate: the reference
  image for those comparisons, a fallback, and the benchmark baseline.
- The display list accepts instances per kind (slices of rectangle or
  circle instance data), not only one item per object. Before
  `scenery_2d` exists, an adapter fills those slices from
  `motiongfx_2d`'s `Canvas`; afterwards the canvas columns feed them almost
  directly, and the renderer doesn't change.

## Canvas and UI

The canvas and the UI have opposite workloads, so each gets its own world,
pipeline and reactivity. Forcing one model onto both would slow one of them:

| | Canvas (`scenery_2d`) | UI (`scenery_ui`) |
| --- | --- | --- |
| Typical change | many values every frame | a few values per event |
| Goal | throughput: dense writes, instanced drawing | latency: a small change does small work |
| Storage | a node tree in traversal order (fast per-frame propagation, optional cephal layout) plus typed column tables | a document tree that keeps child order under frequent insertion and removal |
| Retention | geometry and text caches; instances rebuilt per frame | style, layout, text and paint recordings kept per node, each invalidated separately |
| Time | seekable timeline, deterministic | live; transitions run forward only |
| Reactivity | the timeline's prepared `BindingPlan` (in MotionGfx) | fine-grained push (`reactive_graph` is the lead candidate) |
| Styling | plain properties | style rules with states (hover, focus, pressed), tokens, transitions |

What they share has no opinion on either model, so sharing it costs neither
side anything:

- `kurbo` and `peniko` (geometry and colour).
- `scenery_text`: shaping, layout and glyph caches. The UI adds inline flow
  and editing on top; the canvas uses source-text selections.
- `scenery_render`: a display list and wgpu renderer that accepts both
  retained recordings (UI: reuse a node's recording until it changes) and
  batches (canvas: instanced runs of one kind). Layers, clipping, damage
  regions, atlases and effects live here. See "Rendering".
- `scenery_winit`: window, surface, input events, accessibility adapter.
- `scenery_audio`.
- `motiongfx_interp`'s easing and springs (`no_std`, no timeline) for UI
  transitions.
- cephal, run by each world over its own tree through cephal's tree
  traits. zgui uses it too, so the editor and the canvas share one layout
  behaviour.

Both worlds have hierarchies; they differ in how the tree is stored and
updated, not in whether it exists.

Visual features (strokes, gradients, shadows, clipping, masks, blend modes,
blur, images) are implemented once in `scenery_render`, so both worlds get
them. Each world then exposes a feature in its own terms: an animatable
column and field description in the canvas, a style property in the UI.
Vello currently offers a blurred rounded rectangle (enough for box shadows)
but no general layer blur or filters; those would need passes of our own in
`scenery_render`.

They connect without merging: a UI element can host a canvas (an editor
viewport draws a canvas world into its rectangle through `scenery_render`),
and a canvas can lay out its own subtrees with cephal for layout animations.

## 2D and 3D

A future `scenery_3d` (simple 3D animation, as in Manim's 3D scenes) is a
separate world, not 3D objects inside the 2D one:

- **Transforms and rendering differ.** 2D uses a 24-byte affine transform
  and draw order; 3D uses a 40–64-byte transform, depth, projection and
  usually lighting, and meshes and materials instead of shapes and paths.
  One shared world would make every 2D object carry and propagate 3D
  transforms (Bevy's single `Transform` does this).
- **They share mechanism, not data:** the node table and hierarchy, typed
  IDs, per-kind column tables, lifetimes, change versions and the
  registry, generic over the transform type. Generic, not dynamic: each
  world compiles its own version, so neither pays for the other.
- **Extract `scenery_world` only when `scenery_3d` starts.** Until then
  `scenery_2d` keeps that machinery separate from its 2D specifics inside
  the crate, and phase 8's prototype keeps that boundary.
- **One authoring API.** Authoring is generic over the scene's model, so
  a model holding both worlds (`struct Model { flat: World2d, space:
  World3d }`) animates both on one timeline. The integration implements
  the authoring traits for each world's handles. A 2D-only scene's model
  holds only the 2D world.
- **Mixing them:** a 2D node can show a 3D view rendered to a texture (an
  extra pass and texture, paid only when used); 2D labels fixed to the
  screen draw as a layer over 3D; later, a 2D canvas on a plane in 3D.

### Canvas future work

- Layout: cephal over the node table through its tree traits; measures
  text through `scenery_text`. Use the `cephal` crate, not `zgui-layout`
  (the full CSS box tree, far more than a canvas needs). It is at 0.2:
  check its maintenance before depending on it.
- Feeding instanced pipelines straight from kind-table columns.

### UI future work

- Pipeline: reactive update → style → layout → paint recording → composite,
  each stage keeping what it can reuse, as zgui does.
- Hit testing (a spatial index only when something is interactive), input
  routing and bubbling, focus, scrolling and clipping, text editing
  (Parley), accessibility (an AccessKit tree from the document), theme
  tokens.
- Authoring, in order:
  1. A plain builder API, the source of truth.
  2. A Svelte-like component DSL: a markup section with bindings, Rust in
     place of `<script>`, and a scoped `<style>` section. It compiles to the
     builder API. Styles are parsed and checked at build time into typed
     style values, so there is no runtime CSS engine; state-dependent rules
     (`:hover`, `:focus`) become typed variants. The DSL is a language, so
     a procedural macro or build-time compiler is the right tool there; it
     hides no design, because everything it emits is the public builder API.
  Svelte is a good model here: it compiles components into direct,
  fine-grained updates with no virtual DOM, which matches a retained,
  incremental pipeline.

## Relation to zgui

[zgui](https://github.com/zortax/zgui) is a browser-engine-style application
framework: Leptos's `reactive_graph`, Stylo for real CSS (selectors,
cascade, media queries, transitions), its own block/inline/flex/grid layout,
a retained display list, Vello and wgpu rendering, AccessKit, several
platforms (winit, Wayland, DRM, web, headless) and a component library,
across about 60 crates.

`scenery_ui` aims at the same retained, incremental behaviour, with two
deliberate differences:

- **Styles compile to typed values** (from the builder API or the DSL's
  scoped styles) instead of running Stylo's cascade at runtime. Scoped styles
  can mostly be resolved per component at build time.
- **It shares text, rendering and windowing** with a canvas world designed
  for motion graphics.

zgui's breadth (full CSS, block and inline flow, many platforms, IME,
clipboard, drag and drop, a component library) is the scope to match over
time, not a starting point.

Decided order:

1. **Until now:** the canvas side (`scenery_2d`, `scenery_render`,
   `scenery_motiongfx`) was built first, with zgui for the GUI:
   `zgui_editor` shows the canvas in a zgui window.
2. **Now (revised 2026-12-18):** our own `scenery_ui`, built with the
   player as its first user, designed in [scenery-ui.md](scenery-ui.md).
   It takes zgui's runtime discipline (frame requests, animation tiers,
   damage, the AccessKit projection, the stable-address arena), Masonry's
   widget tree and passes, GPUI's Tailwind-style API and Floem's
   fine-grained signals; it has no DOM and no cascade, and paints through
   `scenery_render`, so every backend, the CPU included, draws it. The
   player reaches the editor's features on it, and `zgui_editor` and the
   zgui fork are then removed. The builder API comes first, the DSL after.

Why not zgui for motion graphics as well: every animated object would be a
document element carrying records built for parallel selector matching and
the cascade; free-form shapes would live in `zgui-canvas` shape lists
updated as a whole by revision, without per-shape animatable fields; its
transitions run forward on a clock, while MotionGfx needs arbitrary seeking.
A `zgui_motiongfx` integration (writing sampled values into zgui's per-node
override columns) could still suit animating real UIs; it is not planned.

Why our own DSL rather than Svelte's compiler: Svelte's compiler is a
JavaScript toolchain whose parser expects JavaScript expressions and whose
output targets the DOM. The DSL borrows Svelte's design instead: `{#if}`,
keyed `{#each}`, `bind:`, event attributes, `class:` directives, scoped
`<style>`, runes as signals, `transition:` and `animate:flip` (the same
FLIP idea as canvas layout animation). A procedural macro inside `.rs`
files keeps the Rust code under rust-analyzer; prior art: Leptos `view!`,
Dioxus `rsx!`, `zgui-view-macro`. Styles are parsed at build time with
`cssparser` into typed values.

## Rust patterns

The design should read as a reference for clean library code. The patterns
it uses, and where:

- **Newtypes**: typed IDs (`RectId`), columns that share a value type
  (`Fill(Color)`, `Stroke(Color)`).
- **Generational indices**: stable handles that detect use after removal.
- **Traits with associated types and constants** describe kinds and fields
  without macros:

  ```rust
  pub trait Column: Copy + Send + Sync + 'static {
      type Value;
      const NAME: &'static str;
      const TIER: Tier;
  }
  /// A kind whose table stores column `C`.
  pub trait HasColumn<C: Column>: Kind {
      fn column(table: &Self::Table) -> &[C];
      fn column_mut(table: &mut Self::Table) -> &mut [C];
  }
  ```

  A capability is a bound: `impl<K: HasColumn<Fill>> Handle<K> { fn fill(..) }`
  gives every kind with a fill column a `.fill()` handle method, replacing
  today's `Fillable`-style traits.
- **Zero-sized marker types**: `Motion` for the builder extension;
  `Interpolation` markers, which let a crate implement a foreign trait for a
  foreign type (the orphan rule needs one local type in the impl).
- **Inline inputs**: integration-owned builders use existing `Input` conversions.
- **Typestate, where a wrong call would be a bug**: `Scene` →
  `CompiledScene`; `BindingPlan` → `PreparedBindings`, returned by
  `prepare`; the window
  builder. Not for runtime facts such as whether an object is currently
  alive, and not for builders whose fields all have defaults.
- **Builders by value** with `#[must_use]`.
- **Split borrows** of separate column fields for parallel stages, with no
  `unsafe`.
- **Errors**: `#[track_caller]` panics for misuse visible while building,
  typed error enums from `compile`, `#[diagnostic::on_unimplemented]` for
  readable trait errors.
- **`#[non_exhaustive]`** on public structs and enums that may grow;
  additive Cargo features only.
- **Macros**: none that hide a design decision. `macro_rules!` only for
  mechanical repetition, after the hand-written version exists; no
  procedural macros in the core design.

## Phases

Each phase leaves every example building, its headless test passing, and
verification clean. Each starts only when approved.

### Before the split

Everything here works in today's crates and carries over unchanged, or moves
as a whole module, when the crates split. Work that depends on how the world
stores objects (instancing from columns, batches, lifetimes, layout) waits
for `scenery_2d`: today's `Canvas` is one `Vec` of whole structs per
kind with no node tree and no removal, so building on it would mean doing
the work twice.

Status, checked against each phase's exit criteria on 2026-12-05, is in
the tables. Phases 1–7 and 5b are done; 6 was completed by the
repository split rather than as its own step: `scenery_text`,
`scenery_audio`, `scenery_player`, `scenery_2d`, `scenery_render` and
`zgui_editor` depend on no MotionGfx crate (`scenery_render`'s
`independence` test checks the manifests), `FontWeight`'s interpolation
lives in `scenery_motiongfx`, and `scenery_player` keeps playback in its
own module. Phase 8's storage and Text are built; its remaining exit
criteria and measurements are in [scenery-2d.md](scenery-2d.md). Per-glyph
colours, transforms and stroked glyph runs are done (`9f87289`). In phase
4, `BindingPlan::prepare` returns `PreparedBindings`, the only type that
evaluates.

| # | Status | Phase | Main crates | Exit criteria |
| --- | --- | --- | --- | --- |
| 1 | Done (`9abe592`) | `.back()` in core: returns resolved while baking ([back.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/back.md)) | `motiongfx` | Core tests in back.md; Bevy crates unchanged and passing; core A/B measured |
| 2 | Done (`b7d1f2e`) | `.back()` and `.wait()` in authoring | `scenery_motiongfx`, `motiongfx_2d` | Authoring tests in back.md; `interruption.md` updated |
| 3 | Done (`4808732`) | Sorting flash on `.back()` | example | `glow` and `Bar` removed; sorting bench A/B |
| 4 | Done (`dead36b`) | Prepared binding plan as a type (`prepare` returns it), replacing the runtime `prepared` flag | `scenery_motiongfx` | Misuse is a compile error; no behaviour change |
| 5 | Done (fork `ab7cc2d`, `f373803`) | Dense sampling plan in core: lens, subject, ease and interpolation resolved once when compiling, sorted by source type and field | `motiongfx` | Sampling A/B measured; backward seeks still tested |
| 5b | Done (`efa8006`) | C1: sample only clips near the playhead ([large-scenes.md](large-scenes.md#c1-sample-only-clips-near-the-playhead-most-important)) | `motiongfx` | Instruction counts at 1k/10k/100k sparse sequences stay flat for frame steps; dense scenes and random seeks no slower; randomised seek tests |
| 6 | Done, by the split | Crate seams that match the future split | text, host, audio | `motiongfx_text` no longer depends on `motiongfx_interp` (its `Interpolation` impls move to `motiongfx_2d` with a local marker); `scenery_player` keeps window and loop separate from playback; `motiongfx_audio` keeps its timeline events in one module so the engine needs no authoring |
| 7 | Done | `scenery_render`, replacing `vello_motiongfx`: display list with per-kind instance slices, `vello_motiongfx`'s drawing as the Vello pipeline, instanced pipelines for rects, circles and capped lines, one colour convention, GPU timestamps, Vello-only mode. A small adapter on the MotionGfx side walks `Canvas` into the display list; hosts and `zgui_editor` draw through it | `scenery_render`, adapter | No MotionGfx dependency in `scenery_render`; every example draws through it; CPU and GPU frame times on 10k shapes and on pipeline-alternating scenes, Vello-only vs instanced; image comparisons; default decided and recorded |
| 8 | Built; open questions in scenery-2d.md | Storage built as the real `scenery_2d` crate and measured; decision record in [scenery-2d.md](scenery-2d.md) | `scenery_2d` and its benches | Measured: storage layouts, sampling writes, instance gathering into phase 7's slices, add/remove/seek, a cephal pass over 10k nodes, parallel stages; Integration-owned inline-input builders checked for inference and errors; no Scenery extension hooks. Settled: how animated fields map onto columns (a newtype per column vs a struct per kind with hot and cold groups, for speed and for how lenses address them); morphing between kinds (a square into a circle) through a shared path form; hierarchy reordering cost for timeline patterns (lifetimes respawning on seek, reparenting); the 2D-specific parts kept apart from the machinery a future `scenery_3d` would share |

### The split and after

| # | Status | Phase | Main crates | Exit criteria |
| --- | --- | --- | --- | --- |
| 9 | Done | Move the examples onto phase 8's `scenery_2d`; the rest of `motiongfx_2d` and all of `motiongfx_authoring` become `scenery_motiongfx` | `scenery_2d`, `scenery_motiongfx` | World and objects free of MotionGfx; examples on the integration with identical frame fingerprints; `motiongfx_2d` and `motiongfx_authoring` removed |
| 10 | Done | `scenery_text`: done during phase 8, which its Text kind needs; `FontWeight`'s interpolation moved to `motiongfx_2d` with a local marker | text | Text shaping free of MotionGfx |
| 11 | Done, as `scenery_player` | `scenery_winit`, playback and `player`; `scenery_audio` (audio extraction done) | hosts, audio | Old host crates removed; editor on the integration (zgui UI, canvas through `zgui-wgpu`) |
| 12 | Partial: no Scenery-only example | Standalone proof and docs | example, docs | Scenery-only example (a sim) runs; dependency guard holds; AGENTS.md, architecture.md, READMEs updated |
| 13 | Done (`531c9c0`, `73a7f33`), except sorting's bar counts; layout will build on it | Object lifetimes on the timeline, on phase 8's `set_active` | integration | Enter and exit with intro and outro animations; seeks across them tested; sorting uses a bar count per algorithm |
| 14 | Not started; designed in [layout.md](layout.md) | Canvas layout and layout animation | layout, integration | Animated inputs and FLIP reorders; sorting bars as children of a row |
| 15 | Not started | Cameras on the timeline: switch the active camera at a point in time, and animate the view from one camera to another | `scenery_2d`, integration | A switch lands exactly on its time when seeking either way; a transition blends position, rotation and zoom; `camera_zoom` uses both |
| 16 | Not started | A world-position source: read an object's position in world space, through its parents, as a binding or animation input | `scenery_2d`, integration | Follows parents' transforms; matches `update`'s world transforms; bindings that read it rerun when an ancestor moves |
| later | Not started | World serialisation and `motiongfx_scene` rework | | Separate plans |
| UI | Designed in [scenery-ui.md](scenery-ui.md) | `scenery_ui`, with the player at the editor's features on it; the DSL after | `scenery_ui`, player | Editor parity on every backend; `zgui_editor` and the zgui fork removed |

Phases 9–11 are done: the examples author with `scenery_motiongfx::canvas`
on `scenery_2d` and `motiongfx_2d` is removed (measurements in
[scenery-integration.md](scenery-integration.md)); `scenery_text` has no
MotionGfx dependency; `scenery_player` is the winit host, with playback
apart from the window, and `zgui_editor` draws through
`scenery_render_wgpu`. Phase 12 is partial: the dependency guard holds and
the top-level docs no longer name removed crates, but every example still
lives in `scenery_examples`, which depends on MotionGfx, so there is no
Scenery-only simulation yet. Phase 13 is done: `handle.set_active(..)`
switches an object's lifetime on the timeline, enter and exit animations are chains around them, seeks across them are tested,
and inactive objects are neither painted nor updated (`531c9c0`,
`73a7f33`). Sorting with a bar count per algorithm, the example from its
exit criteria, is left for the example work; the layout API will build
on lifetimes (see "Object lifetimes"). Phases 15
and 16 come from the camera and hierarchy work (2026-12-05): cameras are
plain nodes, and the active one is set with `World::set_camera`.

AGENTS.md's verification list changes in phases 9–12 as crates are renamed.

## Risks and costs

- **Migration size.** Phases 9–12 touch every example, both hosts and the
  editor. Done one crate at a time with examples passing at each step.
- **Graphics builder ergonomics.** The Circle prototype accepts constants
  and computations; all kinds and public diagnostics still need migration; the fallback (`scene.bind`
  after `add`) is longer to write.
- **Newtype sources.** Column storage needs a newtype per animatable column
  that shares a value type with another.
- **Layout compile cost.** Each structural change lays its container out
  twice while compiling ([layout.md](layout.md)).
- **Scope.** A retained UI on zgui's level is a large project of its own.
  It stays future work with its own plan; nothing in the canvas or
  MotionGfx phases waits for it, but the shared libraries are designed with
  its needs in mind (retained recordings, damage regions, editing).
- **Two reactive systems** once a UI exists, by design.
- **`bevy_motiongfx`** drifts further from the native crates. It is excluded
  and not maintained in this work.
- **Crate count** stays at 11 through phase 12 (six removed, six added), but
  the integration gains feature combinations to verify (`text`, `audio`,
  `layout`, `player`), and the future crates add three more.

## Rejected alternatives

- Building `.back()` as a sample-time layer (Core Animation's model value):
  adds a second value per property and work to the sampling loop.
- A `motiongfx_2d` middle layer for both Scenery and Bevy: designed against
  one real implementation; a stack of associated types with an adapter
  underneath anyway.
- A data expression language for `computed` now: two ways to write the same
  thing, worse errors and slower evaluation, with closures still needed.
- One reactive system for timeline and UI: different workloads (prepared
  pull per frame vs dynamic push per event).
- A general ECS with a scheduler: its strengths are runtime-composed objects
  and system scheduling, which we don't use.
- Separate systems for layout animations and other animations: duplicates the
  timeline and sampling; invalidation tiers give the fast path instead.
