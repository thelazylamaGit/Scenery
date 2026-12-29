# scenery_2d: storage design (phase 8)

Status: storage, shapes and Text implemented, 2026-12-04. Phase 8 of
[scenery-plan.md](scenery-plan.md). The design sketches below record the
choices considered; Results records what was implemented. M7 and the
integration questions in phase 8's exit criteria remain open.

Scenery is built for motion graphics: timeline-driven scenes, custom
animations and reusable components. Simulations that only step forward
work, but don't drive the design; games and open-ended simulations are
better served by an ECS (Bevy or a separate crate).

## The workload

What a frame does today, and what storage decides about it:

| Stage | Cost today | Set by storage? |
| --- | --- | --- |
| Sampling: queue the touched sequences, write each value | 75–95 ns per write ([large-scenes.md](large-scenes.md#measurements)); most of it core's hash lookups and queue, a few ns the write itself | Barely. Phase 5 (a dense sampling plan in core) is the lever |
| Bindings (`computed`, `bind_mut`) | Only those whose inputs changed | No |
| Parent transforms | Recomputed per object while painting (`parent_transform` recursion) | Yes |
| Painting: walk every object in draw order into the display list | 14 µs for the 64-bar sorting frame | Yes: walk order, locality, skipping unchanged work |
| Drawing | 0.33 ms for that frame, mostly Vello's fixed cost ([render.md](render.md#measurements)) | Only through change tracking (caching static runs) |

So storage is chosen for walking, hierarchy, change tracking and adding
or removing objects, with direct typed writes for sampling.

## Requirements

1. **Typed handles.** `rect.fill()` is checked at compile time; a handle
   can't name a field its kind lacks.
2. **Direct writes.** A sampled value lands with an index and a field
   projection: no hashing, no type lookup.
3. **Draw order** walked front to back cheaply, and changeable (bring to
   front, reparent).
4. **Hierarchy.** Any object can be a parent (today only rectangles and
   circles), groups have no geometry, children inherit transform and
   opacity. Flat scenes pay nothing for it.
5. **Adding and removing** objects in O(1), and timeline lifetimes later:
   a despawned object frees its slot and caches, and seeking back into its
   lifetime brings it back under the same authored handle.
6. **Change tracking** cheap enough to run on every write, so the painter
   and renderer skip what didn't change and an idle editor does no work.
7. **Layout later** (cephal over the node tree, phase 14) without
   reshaping storage.
8. **Custom kinds** defined outside the crate, still typed.
9. **3D-ready boundary**: world machinery kept apart from 2D specifics.
10. **Small objects**: no allocation per object except variable-size data
    (paths, text).

## Proposed design

### The world

```rust
pub struct World {
    nodes: Nodes,              // every object: hierarchy, transform, opacity
    rectangles: Table<Rectangle>,
    circles: Table<Circle>,
    lines: Table<Line>,
    paths: Table<Path>,
    texts: Table<Text>,
    triangles: Table<Triangle>,
    chevrons: Table<Chevron>,
    custom: CustomTables,      // tables registered by other crates
    camera: Camera,
    background: Color,
}
```

Built-in kinds are fields, so access is static. Custom kinds live in a
small type-keyed list looked up once when a handle is created, not per
access (see "Custom kinds").

### Nodes: what every object has

```rust
struct Nodes {
    // Columns, indexed by dense node index.
    kind: Vec<KindSlot>,         // which table and row draws this node
    parent: Vec<Option<NodeIndex>>,
    local: Vec<Transform>,       // position, scale, rotation (authored)
    world: Vec<Affine>,          // computed: parent world × local
    opacity: Vec<f32>,           // authored; multiplied down the tree
    visible: Vec<bool>,
    // Derived, rebuilt when the hierarchy changes (rare on a timeline).
    order: Vec<NodeIndex>,       // draw order: parents before children
    slots: Slots,                // generational handle → dense index
    changed: ChangeBits,
}
```

- **Transform and opacity move to the node.** Every kind has them today,
  each in its own struct. On the node they are one column for every
  object: `position()`, `rotation()` and `opacity()` are the same field
  for every kind, propagation is one pass, and layout writes beside them.
  How a kind applies scale (a rectangle scales its size but not its
  stroke) stays the kind's painting rule. *Open: measure that per-kind
  scale rules survive the move; see M1.*
- **Columns here, structs in kind tables.** The node fields are read
  together by one pass (propagation) over every object, where columns
  help; a kind's fields are read together per object by its painter,
  where a struct helps.
- **Draw order** is `order`: a depth-first walk, siblings in the order
  added. It is rebuilt only when the hierarchy or a sibling order
  changes, which a timeline does rarely, so the dense columns stay in
  insertion order and removal stays a swap.
- **Untouched objects cost nothing to update:** `update` recomputes only
  written rows and the subtrees under them, and a node without a parent
  just copies `local` to `world`.

### Kind tables: one struct per kind

```rust
pub struct Table<T> {
    rows: Vec<T>,                // dense
    node: Vec<NodeIndex>,        // each row's node
    slots: Slots,                // generational handle → dense row
    changed: ChangeBits,
}
```

Each kind is one plain struct (`Rectangle { size, anchor, fill, stroke,
stroke_width, radius, cap, join }`, about 90 bytes once transform and
opacity move to the node). Rare fields could move to a side table; at
this size they don't need to.

Why a struct per kind rather than a column per field:

- Field lenses stay plain projections (`path!(Rectangle.fill)`), exactly
  as today: zero-cost and checked by the compiler.
- The painter reads all of an object's fields together.
- Sampling writes are scattered (a few fields of some objects), so
  columns save nothing there.
- Column-per-field wins only for wide passes over one field of many
  objects, which on a timeline happen in the node table, already columns.

*Open: M1 compares this against hot and cold column groups at 100k
objects.*

### Handles and IDs

```rust
pub struct Id<K> { index: u32, generation: u32, _kind: PhantomData<K> }
```

- 8 bytes, typed by kind; a stale handle (its object removed) is detected
  by the generation, never aliases a newer object.
- A handle reaches both the kind row and its node; the table row stores
  its node index, so one handle is enough.
- `Slots` maps index to dense row with free-list reuse (slot-map style);
  removal swaps the last row into the gap and patches its slot.
- A write through an ID costs about 1.5 ns more than a plain `Vec` store
  (M2): the slot lookup and generation check, which exist so objects can
  be removed safely, plus the `moved` bit that makes `update`
  change-aware. Against a whole sampling write (75–95 ns, mostly core) it
  is about 2%.
- *Change tracking for consumers* is one flag for the node columns and one
  per kind table, behind `World::is_changed`. It was a bit per row, for
  retained renderers that redo only changed objects, but nothing read the
  rows: the painter rebuilds every frame. Setting two bits on every
  sampled write cost sampling about 0.7%; with flags, sampling matches
  `motiongfx_2d` (see [scenery-integration.md](scenery-integration.md)).
  A retained consumer would bring back finer tracking, preferably a
  version per column or chunk (scenery-plan.md).
- *Possible later optimisation:* a compiled timeline never removes
  objects (lifetimes are `set_active`), so rows stay put during
  playback. The
  integration could resolve each animated field to its row once while
  compiling and write rows directly, skipping the lookup; this fits core's
  dense sampling plan (phase 5). Not measured; after the flag change the
  lookup is within 0.1% of `motiongfx_2d`'s sampling.

### Lifetimes: inactive objects

Objects that come and go over a timeline are all added once and switched
with `world.set_active(id, false)` and `true` (CSS's
`display: none`, Unity's `SetActive`). An inactive object keeps its ID,
row, data, caches and place among its siblings. It and its subtree aren't
painted, and their transforms and opacities aren't recomputed, even when
an ancestor moves; activating marks the object written, so the next
update recomputes its subtree from where its parent is then. Writes to an
inactive object still land. Seeking never allocates, and the compiled
timeline's IDs stay valid. `world.remove` stays for removing
outright, which bumps the generation; a simulation or an editor deleting
an object uses it. A removed ID reads as `None`, `remove` returns `false`
for it, and changing it panics with the caller's line.

`update` keeps two more orders: `drawn`, what is painted, without
inactive subtrees or groups; and `live`, what is kept up to date, without
inactive subtrees. Both are rebuilt only on updates where something was
activated, deactivated, added, removed or moved in the hierarchy, in one
walk that steps over each inactive subtree in one jump. The full
propagation pass walks `live`; a written subtree of more than 64 rows
finds its live rows in `live` by binary search, and a smaller one is
walked, stepping over inactive rows. Steady frames pay only for what is
in the scene, however many objects are inactive, even under a parent that
moves. Replaying enter and exit on a seek is the timeline's: in
`scenery_motiongfx`, `handle.set_active(..)` sets the `active` field
instantly, and core replays them like any other change.

### Change tracking

- Every `get_mut` through a table or the node columns sets one bit per
  row (`ChangeBits`: one `u64` word per 64 rows, plus a word-level summary
  bit so a scan skips clean regions) and bumps the table's version.
  Sampling's `apply_source` goes through `get_mut`, so it is tracked
  without anything extra.
- The painter clears the bits once it has consumed a frame. A frame with
  no bits set anywhere is skipped entirely (the editor at rest, a paused
  player).
- Later consumers: caching unchanged Vello runs ([render.md](render.md),
  "Later"), uploading only changed instances, layout re-running only on
  dirty subtrees.

### Variable-size data

Paths keep `Arc<BezPath>` (shared, cheap to clone and compare). Text keeps
its string and shaped layout in its row, with the shaping cache as today.
No arena until a measurement asks for one.

### Optional sets

Data only some nodes have lives in a `NodeSet<T>`: values packed densely,
found through an index by node slot (EnTT's sparse set). A world without
any such value pays nothing; once a set holds one, every node costs four
bytes of index in it. Slots are stable while rows move, so the world only
mirrors removal. A set has one changed flag rather than per-row bits: its
values are few.

The clip (`World::set_clip`, added 2026-12-06) is the first set, not a
node column as first planned. The painter turns the clips into spans of
the drawing order (a node and its subtree are contiguous) and opens and
closes them through the sink's `push_clip`/`pop_clip` as it walks.
Gradients followed the same day (`World::gradient_mut`), as
`NodeSet<Option<Arc<Gradient>>>`: writing one creates the entry, so an
animation can give a gradient to any filled shape, and clearing it leaves
`None`. Rows went back to their sizes before gradients (rectangle 88,
circle 48, triangle 72, path 72 bytes). A clip's corners can be rounded,
each its own (`Clip::with_radius`), and clip paths (`World::set_clip_path`) are a third
set: CSS keeps `clip-path` apart from `overflow` and `border-radius`, and
a node with both is drawn within their intersection, the painter
opening a span for each. Masks (`World::set_mask`, 2026-12-12) are a
fourth set, of `scenery_render::Mask` in the node's own space: the painter
opens a mask's span after the node's clips, through `push_mask`/
`pop_mask`, and its open stack records which kind each span is so it
closes the right one. Like clips, a world with no mask does no per-node
lookup: spans come from iterating the sets. The walk that opens and closes
spans is out of line, behind an emptiness check, so painting a world with
neither keeps the per-object loop as compact as before: painting 1,000
circles for 60 frames (`scripts/callgrind/frame`) measured 0.26% more
instructions with it inlined and 1.06% fewer out of line, both from how
the loop compiles rather than from work done.

Box shadows (`World::set_shadows`, 2026-12-13) are a fifth set: a list
per node, `Box<[Shadow]>`, CSS's `box-shadow`, drawn by rectangles and
circles as [render.md](render.md#box-shadows-2026-12-13) describes. They
sit in a set rather than a column because most nodes have none. (They
were first one outer and one inset shadow, 96 bytes; a list is CSS's and
GPUI's shape, and painting without shadows measured within 0.31% of it.) Painting reads the gradient and shadows set
behind one emptiness check per object, and each shape compiles twice:
the common case passes a constant `None`, folding the shadow code away,
and a node with shadows calls an out-of-line copy. A first version that
branched inside the shape cost 5–9% more instructions to paint worlds
with no shadows (`scripts/callgrind/scenery_2d`): building the paint
before the branch, and closures borrowing the shape, turned the display
list's in-place pushes into copies. As it landed, painting measured
−1.44% to +0.35% against the commit before shadows, and updating no
change.
Blur and layout are to follow ([charts.md](charts.md)).

### Custom kinds

```rust
pub trait Kind: Sized + 'static {
    fn paint(&self, node: NodeView<'_>, sink: &mut impl Sink, cx: &mut PaintCx);
    fn bounds(&self, node: NodeView<'_>) -> Option<Rect>;
}
```

Built-in kinds implement the same trait. A custom kind registers its
table once (`world.register::<Gauge>()`); its `Id<Gauge>` then reaches the
table through an index resolved at registration, so access stays typed
and needs no lookup per sample.

### Text selections and composites

Text selections stay a side table owned by the text kind (ranges of one
text object, not nodes). Composite objects (a labelled
arrow, a plot; a line's tips are part of the line) become subtrees under a group node, which also gives them
a transform and opacity of their own.

### Module boundary for 3D

```
scenery_2d
  storage/ ids, slots, Table<T>, change bits, row sets, node hierarchy
           and order, with no 2D types
  world    the World: node columns, propagation, the kind tables
  kinds/   Rectangle, Circle, Line, Path, Text, …: data and geometry
  paint/   the Painter (moved from motiongfx_2d): walks `order` into a Sink
  camera, background, colors
```

Nothing in `storage/` is generic over the transform type yet; that waits
for `scenery_3d`, when it moves to `scenery_world`.

## What moves where (phase 9)

| From | To |
| --- | --- |
| `motiongfx_2d`: object structs, geometry, styles, camera, `Canvas`, `Painter`, caches | `scenery_2d` (world rebuilt as above) |
| `motiongfx_2d`: `Object<T, M>` builders, `Handle<T>`, field macros, capabilities, `Input`, `Model2d` | `scenery_motiongfx` |
| `scenery_motiongfx`: `Scene`, `Animation` and combinators, signals, `computed`, bindings, springs, simulations | `scenery_motiongfx` (folded in: one model, so `World<M>` and `WorldObject` become direct access to Scenery's world) |
| `motiongfx_audio`: engine, voices, decoding, output, player | `scenery_audio`, with no MotionGfx dependency |
| `motiongfx_audio`: instruments and samples as `Animation`s, scores | `scenery_motiongfx` (`audio` feature) |
| `motiongfx_text` | `scenery_text` |
| `peniko_motiongfx`, `Interpolation` markers | `scenery_motiongfx` |

MotionGfx keeps `motiongfx` and `motiongfx_interp`, world-agnostic, which
Bevy uses.

## Measurements

Built as benches in `scenery_2d` and run through `scripts/bench.ps1`,
against today's `Canvas` where a counterpart exists:

| # | Measures | Scenes | Decides |
| --- | --- | --- | --- |
| M1 | Painting into a display list | 10k and 100k rectangles and circles, flat; and nested three deep | Node table plus struct per kind vs today's `Canvas`; struct vs hot/cold columns; per-kind scale rules from the node transform |
| M2 | Sampling writes through `apply_source` | 10k writes a frame to random objects | Generational lookup plus change bit vs a plain `Vec` index (expected within a few ns) |
| M3 | Transform propagation | 100k flat; 10k in a deep tree; one changed parent with 1k children | Order walk; skipping clean subtrees |
| M4 | Add, remove, despawn and respawn | 10k objects, a seek across 1k lifetimes | Inactive objects vs swap removal |
| M5 | An idle frame | 100k objects, nothing changed | Change bits let the frame be skipped |
| M6 | Memory per object | each kind | Struct sizes and column overhead |
| M7 | A cephal pass | 10k nodes in rows | That cephal's tree traits fit the node table (cost only; layout itself is phase 14) |

### Results so far

Measured with `scenery_2d`'s `world` bench and `motiongfx_2d`'s `paint`
bench (Criterion means, pinned to the performance cores):

| # | Case | Result |
| --- | --- | --- |
| M1 | Paint 10k / 100k flat | 168 µs / 1.85 ms; `Canvas` 172 µs / 1.91 ms |
| M1 | Paint 10k nested | 47 µs |
| M1 | Parity | Bit-identical items to `motiongfx_2d` (`motiongfx_2d/tests/scenery_2d_parity.rs`) |
| M2 | 10k transform writes through IDs | 25 µs (2.5 ns each); plain `Vec` 9.7 µs |
| M3 | One write, 100k flat | 0.33 µs (was 416 µs as a full pass) |
| M3 | 10k writes, 100k flat | 255–270 µs, writes included |
| M3 | One write over a 10k tree | 47 µs (the whole tree) |
| M4 | Remove and add 1k of 10k | 85–99 µs (was 102 ms) |
| M4 | Seek across 1k lifetimes of 10k, there and back | 14 µs |
| M4 | Paint 1k active of 100k | 16.7 µs if their rows are adjacent, 27 µs if every hundredth; 1k objects alone 16.7 µs |
| M5 | Idle, 100k | 1.4 ns |
| M6 | Per node | 149 B of columns; Rectangle 88 B, Circle 48 B, Triangle 72 B, Chevron 48 B, Path 56 B, Line 176 B (both tips inline), +4 B each |

Decided by them:

- **Hierarchy:** each node's children are a doubly linked list by slot,
  so add, remove, raise and reparent are O(1). The flat drawing order is
  rebuilt only after the hierarchy changes, and it records where each
  subtree's run starts and how long it is, so a subtree is a slice of it.
  The first design re-sorted the whole order on every removal, which made
  M4 cost 102 ms.
- **Propagation:** writes mark their row in a set that only `update`
  clears, separate from the consumer's change bits. `update` recomputes
  each marked row's subtree run, or does one pass in drawing order once
  more than an eighth of the rows are marked. Walking the linked lists
  instead of the run cost 40% more on a deep tree.
- **Removal** takes a subtree backwards in drawing order, by slot, so
  children always go before their parent even when a reparented child sits
  in a lower row.
- **Lifetimes:** hiding and showing rather than removing and adding, 7×
  cheaper per seek and with no allocation. Painting from the `drawn` order rather
  than skipping hidden subtrees while painting: skipping cost 207 µs a
  frame with 99k hidden objects, against 27 µs. The rebuild makes a seek
  cost 14 µs instead of 2.7 µs, paid only on frames where something comes
  or goes.
- **Hidden objects cost nothing per frame;** the scattered case is
  slower only because each shown object's columns sit on cache lines of
  their own. Objects that appear together are usually added together,
  so this is left alone.
- **Rows stay in insertion order.** Moving every row column into drawing
  order whenever the hierarchy changed was tried, on a nested scene built
  breadth-first so its rows started out of order: updating and painting
  10k nested gained under 1%, 100k nested nothing (537 against 539 µs),
  while removing and adding 1k of 10k doubled (103 to 203 µs), since
  every swap removal breaks the order. Propagation reads one parent per
  row and writes rows in a predictable pattern, which the prefetcher
  already hides.
- **Opacity down the tree is stored** (`total_opacity`), computed with
  the world transform, so painting reads one column instead of
  multiplying up through every ancestor. Parents stay `Option<u32>`: a
  `u32` with a sentinel saved 4 B a node but cost 2–3 instructions a row
  in propagation and the order rebuild.
- **The parent's transform is looked up, not stored.** Painting reads a
  child's parent from the parent's `world` entry. Keeping a copy per node
  (48 B) saved nested painting 1.3% but cost updates 5–7% and removing
  and adding 2.6%, as propagation wrote two transforms a node.
- **Whether a node is active is a `bool` column** of its own, read by
  the `drawn` and `live` rebuild and by propagation's walk of small
  subtrees.
- **Inactive objects aren't updated** (2026-12-05), measured against
  `6001366` with the `propagate` cases in both harnesses. Instruction
  counts (`scripts/callgrind/scenery_2d`): a moving parent of 100k
  objects, 1% active, −98.9%; writes to 1–10% of 100k flat rows −7.9% to
  −8.6%; the full pass at 15–50% −0.7% to −0.8%; nested writes −0.8% to
  −1.1%; one write at a 10k nested root +0.6%; removing and adding 1k of
  10k +4.5% and deactivating and activating 1k of 10k +62%, the `live`
  rebuild and the returning objects' recompute, paid only on frames where
  objects come or go. Criterion, the old commit built in its own target
  directory and measured just before: the moving parent 440 → 7.3 µs,
  sparse writes −1.5% to −23.5%, the full pass −2.4% to −3.4%, nested
  writes −8.1% to +0.9%, removing and adding unchanged. Written leaves
  take a path of their own (a whole run for one row cost 34 instructions
  a row, +15%). A written small subtree doesn't check its ancestors:
  under an inactive one it is recomputed from stale values, unseen and
  redone on return; checking cost the per-row path 7–14%.
- **Groups are left out of `drawn`.** It costs about 3 instructions a row
  when the order is rebuilt (seeking across 1k of 10k lifetimes +13% on a
  flat scene with no groups) and saves building a frame for every group on
  every painted frame (painting 10k nested −28%).
- <a id="tips-today"></a>**Tips are a style of the line or path** (there
  is a [proposal](line-tips-proposal.md) to take any shape instead), as Figma's line ends, Motion
  Canvas arrows and SVG markers are: `Line::new(a, b).end_tip(
  Tip::triangle(12.0, 0.8))` stores `start_tip` and `end_tip:
  Option<Box<Tip>>`, a shape (circle, triangle, chevron) and a size. A tip
  is drawn in the stroke's colour and opacity; a chevron is stroked
  with the stroke's width, caps and joins. A path's tips sit on its drawn
  part's ends, facing along the chord from each tip's back edge to its
  point, and its stroke (not its fill) stops at their back edges; both
  are worked out when the path is retrimmed, so a still path costs
  nothing more. Tips are boxed because most lines have none: inline, two
  `Option<Tip>`s were 64 of a line's 176 bytes; boxed, a line is 128 and
  a path 88 (from 72). A sparse node set, as clips use, was considered:
  tips belong to two kinds, not to every node, and boxing keeps them in
  the kind, where builders and field paths reach them. So animating the line's colour
  animates its arrowheads. Tips have no colour, transform, opacity or
  outline of their own: a colour override was tried, but `None` meaning
  "the line's colour" made animating it from unset need resolving
  against the line. A head styled apart from its line is a `Triangle`
  child of the line, with an `end_offset` to stop the line at it.
- **Why fields, not child nodes** (Manim's tips are sub-objects): a tip's
  place derives from the line's ends, trim, reveal and the other tip,
  which a parent transform can't express. As nodes, they needed a
  per-node tip flag, a walk that skipped them, a reach cache keyed by the
  tip's transform, and rules for a tip moved or written to. Child nodes
  are for things with their own identity placed relative to an object (a
  label on an arrow); fields for what derives from its geometry.
- **Drawing tips:** the shaft is a stroke and a tip a fill, so they are
  separate items; the shaft stops at each tip's back edge, so its cap and
  dashes don't show through. How far a tip reaches back is exact by
  construction (its `size`: a triangle's or chevron's length, a circle's
  radius; an open chevron covers none of the line), so nothing about
  placement is cached; tips that don't fit shrink together. A future
  `Path` reuses this with its end tangents. Line is 176 B with both tips
  inline (112 B without).
- **Painter caches are keyed by content** (a triangle's or chevron's
  size, angle and radius; a path's geometry pointer and range), per table
  row and per line end. A row that now holds another object, or a tip
  that changed kind, fails the key, so caches need no change bits and
  survive swap removal. Outlines are kept already flipped for drawing.
  Rebuilding chevrons every frame instead cost the line-heavy frame 11%.
  `circle` and `rectangle` carry `#[inline]`: without it, painting 10k
  rectangles and circles cost 4% more; with `#[inline(always)]`, the
  world bench's nested scene cost 3% more.
- **Cameras** are nodes of kind `Camera`, with no kind data and no table
  row: the node's transform is the view (position looked at, rotation,
  scale as zoom), and painting uses the inverse of its world transform. As
  nodes they can be children, riding with a parent, and can have children
  that stay on screen. A world holds any number; `World::camera` is the
  active one, the first added until `set_camera` switches (instantly).
  Animating the view between two cameras is left for later. A camera's
  opacity columns (16 bytes) go unused except by its children; giving
  kinds their own columns would add a branch per node to `update`.
- **Background** lives on the world (`background_mut`), marking it
  changed.
- **Hot/cold columns:** not needed. The struct-per-kind tables already
  paint faster than `Canvas`.

Instruction counts (callgrind, `scripts/callgrind/ab.sh` with the
`scenery_2d` harness) for all the kinds against rectangles and circles
alone (`affd959`): painting +0.5–2.3%, a nested update ±0, 10k writes of
100k −0.7%, seeking across lifetimes +0.7%, removing and adding 1k of 10k
+3.8% (dispatch over seven tables). Small functions on the removal and
lifetime paths (`hide`, `show`, the tables' and tree's `swap_remove`)
carry `#[inline]`, and the panic for a removed ID sits in a `#[cold]`
function: with seven kinds the callers grew past LLVM's inlining
threshold, which cost seeks 13% and removal 6%.

Against `motiongfx_2d` painting the same frames (instruction counts from
`scripts/callgrind/scenery_2d_vs_motiongfx_2d`, removed with `motiongfx_2d`
in phase 9; scenes from the parity test, freeing the scene not counted):

| Frame | `motiongfx_2d` | `scenery_2d` | |
| --- | --- | --- | --- |
| 10k rectangles and circles | 4.71M | 4.38M | −7.0% |
| 2k lines with tips, triangles, chevrons, paths | 2.48M | 1.51M | −39% |
| The same, a new painter's first frame | 5.21M | 4.40M | −16% |

The first frame reuses a display list that held a frame before, as a
host's does: growing one from empty is the same work on both sides, but
how often `realloc` can grow in place depends on the heap the setup left,
which moved the comparison by 3%.

Still to measure: M7.

Phase 5 (core's dense sampling plan) is the larger lever for sampling
cost and is independent of this storage; it can run before, during or
after phase 8.

## Text decisions (step 0, 2026-12-04)

`Text` stores content, `LayoutStyle`, fill, stroke and stroke width. Its
private shaped state owns the layout, selection centres and glyph-to-selection
mapping. `World::update` shapes only after a text write or a font change;
`LayoutCache` checks content, style and font version before reshaping. Paint
changes therefore revisit the cache but do not shape again. The sealed
`Stored::SHAPED` constant marks text writes without adding text work to writes
of other kinds.

The world's `FontSystem` is created lazily by shaping or `fonts_mut()`. It
is boxed: on Windows x64 it is 2,112 B, and the world is 1,112 B with the
pointer rather than reserving that font context inside every world. A world
without text allocates no font context.

Selections belong to the text row. Overlapping opacities multiply; transforms
nest with the longest range outside; the last selection's fill wins. Outlines
use the text's stroke colour; every outline run is painted before any fill
run. Both passes carry the selections' opacity and transforms. Line alignment
belongs to `LayoutStyle`; the same alignment anchors the whole block at the
node position. Source ranges remain tied to their starting content, so seeking
back to that content restores their effect.

The mapping coalesces adjacent glyphs with the same covering selections into
spans when layout or selections change. Painting resolves colour and opacity
once per span. Stationary text uses a glyph iterator without transform work;
transformed selections use the same spans and apply nested transforms. There
is no per-frame collection or second layout cache in the painter. The sink
still receives per-glyph colours and linear transforms in normal glyph runs.

Per-glyph runs and stroked glyph runs are complete in `scenery_render`
(`9f87289`). Vello conjugates glyph transforms by `FLIP_Y` for its y-up font
space; Vello CPU takes the y-down transform directly. Existing recorder tests
cover turn direction. Text parity with `motiongfx_2d` remains bit-identical,
ignoring font blob IDs and using faded selections to avoid its colour
interpolation rounding.

### Step 0 instruction counts

WSL Ubuntu, Callgrind/gungraun, 2026-12-04; setup, shaping and freeing the
world are outside the measured paint frame. The display list has held a
previous frame. These measure painting, not sampling or GPU rendering.

| Parity frame | `motiongfx_2d` | `scenery_2d` | Change |
| --- | ---: | ---: | ---: |
| `texts_500`, warm | 714,106 | 678,577 | -4.98% |
| `bars_10k`, warm | 4,705,506 | 4,303,648 | -8.54% |
| `shapes_2k`, warm | 2,501,003 | 1,519,526 | -39.24% |
| `shapes_2k_cold` | 5,226,834 | 4,432,232 | -15.20% |

The first text measurement was 1,051,119 against 702,988 instructions.
Span mapping and separate stationary/transformed iterators removed repeated
selection work and transform checks. Small helper inlining and boxing the
lazy font context also affect code generation. Use the final same-binary
comparison above, rather than comparing a new result with the first old count.

Initial non-text `scenery_2d` A/B against `9f87289` (before the follow-up below):

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Paint 10k flat | 3,340,871 | 3,258,398 | -2.47% |
| Paint 10k nested | 964,105 | 924,136 | -4.15% |
| Paint 1k active of 100k | 477,871 | 473,898 | -0.83% |
| Update 10k nested | 1,662,223 | 1,652,566 | -0.58% |
| Write/update 10k of 100k | 3,143,679 | 3,196,841 | +1.69% |
| Remove/add 1k of 10k | 1,763,569 | 1,782,904 | +1.10% |
| Hide/show 1k of 10k | 527,642 | 527,670 | +0.005% |

That initial result met the painting comparison but still regressed on
write/update, churn and hide/show. The follow-up below diagnoses those costs
and replaces that incomplete result.

Reproduce from PowerShell (the extra Vello recorder is needed to resolve
`motiongfx_2d`'s dev-dependency manifest):

```powershell
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh text - scripts/callgrind/scenery_2d_vs_motiongfx_2d motiongfx motiongfx_interp scenery_motiongfx motiongfx_2d peniko_motiongfx scenery_text scenery_render scenery_render_vello scenery_2d'
wsl -d Ubuntu -- bash -lc 'bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh text-shape-regression 9f87289 scripts/callgrind/scenery_2d scenery_2d scenery_render scenery_text'
```

The login shell finds Cargo and gungraun. Git Bash additionally needs
`MSYS_NO_PATHCONV=1`. A bare `GUNGRAUN_ARGS=texts_500` selected zero cases
with this runner, so the final measurement ran all eight parity cases.
Neither windows nor audio were checked by a person.

### Follow-up: cause and fix of the non-text regressions

Compared `211d1a7` with the pre-Text `9f87289`, using the saved profiles,
source attribution and disassembly. These were not comparisons with
`motiongfx_2d`, and the hide/show case is a storage-lifetime batch, not core
timeline seeking.

The original extra instructions were accounted for exactly:

- Write/update: +50,000 in propagation, +3,137 in the rest of `World::update`,
  +24 in `memcpy`, +1 in the benchmark body (total +53,162).
- Churn: +19,991 in `Tree::update`, -6,000 in subtree traversal, +5,000 in
  propagation, +320 in the rest of update, +24 in `memcpy` (total +19,335).
- Hide/show: +24 in `memcpy`, +6 in update, -2 in the benchmark body
  (total +28 across the entire 1,000-object hide/show batch).

No text shaping ran in those cases. Text adds one stale-text check per
update; it does not add a text check per node. The larger world also costs
more to move through the benchmark's by-value arguments/return value.
Disassembly showed changed register allocation and stack reloads in the
propagation loop. The sparse path called that function once per dirty
subtree, so an extra five instructions per call became 50,000 instructions
for 10,000 one-node subtrees. Unchanged tree code also compiled differently.
This is an actual generated-code difference, not timer noise or extra
tree traversal. The exact LLVM optimization pass responsible was not isolated.

An ablation removing the three added transform/propagation inline hints
removed the churn regression but left the sparse-update regression. The fix
keeps the two small transform helpers inline, removes the propagation hint,
and invokes propagation once over a borrowed iterator of dirty subtree
ranges. It preserves traversal order, including repeated overlapping
subtrees. A single subtree remains a direct slice traversal: flattening that
case too was measured and cost 7.2% on the nested workload, so it was rejected.
There is no new allocation, clone, dirty tracking scheme or evaluator.

Final counts with the review fixes applied, using the same `ab.sh`
`text-shape-regression` command and `9f87289` baseline above:

| Case | Before Text | After follow-up | Change |
| --- | ---: | ---: | ---: |
| Paint 10k flat | 3,340,871 | 3,288,400 | -1.57% |
| Paint 10k nested | 964,105 | 937,470 | -2.76% |
| Paint 1k active of 100k | 477,871 | 475,900 | -0.41% |
| Update 10k nested | 1,662,223 | 1,652,231 | -0.60% |
| Write/update 10k of 100k | 3,143,679 | 2,803,724 | -10.81% |
| Remove/add 1k of 10k | 1,763,569 | 1,741,611 | -1.25% |
| Hide/show 1k of 10k | 527,642 | 527,640 | -2 instructions |

All seven non-text cases now use fewer instructions than the pre-Text
baseline. The two-instruction hide/show difference is a whole-batch total
including benchmark moves; it is not a claim of a per-object speedup or of
eliminating the stale-text check.

Final same-binary parity-frame counts (`text` command above):

| Frame | `motiongfx_2d` | `scenery_2d` | Change |
| --- | ---: | ---: | ---: |
| `texts_500` | 714,106 | 684,785 | -4.11% |
| `bars_10k` | 4,705,506 | 4,303,648 | -8.54% |
| `shapes_2k` | 2,501,003 | 1,522,194 | -39.14% |
| `shapes_2k_cold` | 5,226,834 | 4,410,378 | -15.62% |

The [Rust review](scenery-rust-review.md) also fixed font redraw invalidation,
cross-run outline ordering and span-buffer reuse. The allocation finding is
verified by inspection; reshaping setup performance has not been benchmarked.
All prescribed package tests, doctests, clippy, formatting and all-feature
audio checks passed. Existing bit-identical parity and randomized propagation
tests still pass. New tests cover font redraw invalidation and multiple-run
outline ordering. Windows were not visually checked; audio was not heard.

### Later: write-on

Leave room for Manim's `Write`; no example currently needs it. Add `write:
f64` (0..1) to both Text and Selection so words can be written with pauses.
Stagger glyph progress in source order: trace the outline over the first half,
then fade in the fill over the second half. Fully written glyphs stay on the
normal glyph-run path.

Partly written glyphs would use a new
`scenery_text::glyph_outline(font, coords, id) -> Option<BezPath>`, backed by
skrifa (already a Parley dependency). Cache outlines in the painter by font,
glyph and normalized coordinates, trim with `geometry::trace_range`, and send
them through `Sink::path`. This is a design note, not an implemented API.

## Exit criteria

- `scenery_2d` builds with no MotionGfx dependency (its `independence`
  check extended), with the world, tables, nodes, built-in kinds and the
  Painter.
- M1–M7 measured and recorded here, each open question above decided.
- Painting matches today's frames exactly (the 708 fingerprints) once
  phase 9 moves the examples over.

## Integration readiness after the audio extraction

The authoring foundations now live in `scenery_motiongfx`. Its private Circle
prototype proves inline inputs over this independent world using existing
`Input` and `ObjectDefinition`; no `IntoField` / `Build<K, X>` extension machinery
is needed in Scenery. Public builders and handles have not yet been ported.

Phase 8's remaining integration questions:

- M7 (the measured cephal pass) is open. Layout is not needed to port current
  examples and remains separate from timeline sampling.
- Kind fields use ordinary projections borrowed through `World::get_mut`,
  preserving change bits; node transforms and opacity are their own subjects
  (`WorldObject<Id<K>>` for `Transform` and `f64` in
  `scenery_motiongfx::canvas`).
- Cross-kind morphing is open. The port needs a shared path representation
  where examples require it; no alternate timeline or old-bit emulation.
- The Painter gathers primitives into existing render sinks. Further instance
  gathering/storage measurements remain open; do not claim phase 8's full
  done-criteria are satisfied by the inline-input prototype.

Phase 9 moved the examples onto this world and removed `motiongfx_2d`, its
parity test and the side-by-side harness, keeping every frame fingerprint
but `bezier_explainer`'s (see [scenery-integration.md](scenery-integration.md)).
Circles, triangles and chevrons now paint from the world transform `update`
composed rather than recomposing the parent's with the local one, which
changes the last bits of their transforms but no fingerprinted pixel.

## Fixed strokes (2026-12-13)

`World::set_fixed_strokes` keeps a node's and its subtree's stroke widths in
canvas units however they are scaled, camera included, as SVG's
`non-scaling-stroke`; dashes keep their lengths too. A grid places objects
in cell units under one scaled group, where a 3-unit route would otherwise
be 3 cells wide. SVG's property isn't inherited; it is here, so the grid sets
it once on that group rather than on each object a scene adds there.

The painter applies it, so every backend gets it: objects in a fixed
stretch go through `FixedStrokes`, a sink adapter dividing each stroke's
width and dashes by its transform's scale (the geometric mean, for
non-uniform ones), then multiplying by the view's pixels per canvas unit.

Which nodes are fixed is a sparse `NodeSet`, as clips are; the painter
turns it into stretches of the drawing order each frame and walks them
alongside the objects. Measured with `scripts/callgrind/ab.sh` on the
`scenery_2d` harness against no feature:

| Design | Paint | Add and remove | Update, propagate |
|---|---|---|---|
| Inherited column computed with transforms | +0.9% | +2.6% | +4.5 to +7.8% |
| Columns recomputed on hierarchy changes | +0.9% | +2.2% | 0 |
| The same packed in one byte column | +1.4 to +2.1% | +1.7% | up to +0.4% |
| Sparse set and spans (kept) | +0.2 to +1.5% | +0.5% | 0 |

The paint cost is one comparison per object. Splitting the loop so a world
without fixed strokes skips it, or moving the fixed path out of line, made
painting 4 to 8% slower by changing how the shape functions inline.

## Planned stroke trimming for shapes

Circles, rectangles (including rounded corners) and triangles should expose
the same animatable `start` and `end` properties as paths. They select a
fraction of the outline by arc length. With linear timing the stroke tip
travels at a steady speed around a fixed shape. Document a stable start
point and direction for each outline so that a reveal is predictable.

Keep the timing in the scene. For example, set `end` to zero and the fill
to transparent, then animate `end` to one and the fill to blue. Sequence
the two animations to draw the border first, or overlap them to start the
fill earlier. Neither sequence needs a dedicated animation method.

### Fill behaviour

| Mode | Interior | Empty range |
|---|---|---|
| `FillMode::Full` | Fill the original shape independently of the stroke | Only the fill remains |
| `FillMode::Trimmed` | Fill the visible contour, closing each open subpath with a straight line | Nothing remains |

The closing line affects only the fill. A half-drawn circle in trimmed
mode has a semicircular interior and a curved stroke without a diameter.
Default to `Full` on primitives and preserve `Trimmed` on existing paths.
Expose the choice on both. Solid and gradient fills use the same rule.

### Storage and painting

Store primitive ranges and their fill mode in a sparse
`NodeSet<StrokeRange>` on `World`, following gradients. Reads of an unset
range return the full interval (0 to 1) without inserting an entry.
Create entries on demand and clear them on node removal. Keep the existing
inline range and `trim_by` on `Path` as its single source of truth.

The painter chooses geometry from the current sample, including after a
backward seek. An absent or complete range uses the ordinary shape painter,
even when a previous sample needed a partial outline. For a partial range,
reuse the outline while its geometry is unchanged and trim it with the
existing path machinery. In full fill mode, paint the original interior
first and the partial stroke separately. In trimmed mode, send the visible
path with both paints. Preserve local gradient coordinates and stroke widths.

This keeps eligible circles and rectangles on the wgpu instance pipeline
when complete. Partial paths use the existing Vello route. Triangles already
emit outlines. No renderer-specific animation API is needed.

### Verification for implementation

Cover empty, partial and complete ranges in both modes, including a reverse
seek and a return to native drawing. Check that the closing chord receives
no stroke, that changing the geometry invalidates the cached outline and
that removing a node clears its range before its slot is reused. Compare
output across backends and measure the cost to scenes without trimming.

