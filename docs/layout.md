# Canvas layout and layout animation

Status: **phase 14, steps 1 and 2 done, step 3 mostly**: static flex
layout in `scenery_2d` and its authoring and animated inputs in
`scenery_motiongfx`, each behind a `layout` feature (see "Step 1 as
built" and "Step 2 as built"); FLIP transitions, `.children(..)` and
the structural steps (see "Step 3: how FLIP is built"). The `layout`
and `layout_children` examples show what exists. This is the design record for
layout in `scenery_2d` and its animation in `scenery_motiongfx`. Where it
differs from [scenery-plan.md](scenery-plan.md), this document wins. All
Scenery code below is proposed API unless marked as existing.

## Goals

- Flex and grid layout for subtrees of the canvas, so examples stop placing
  items by hand (`slot()` in `insertion_sort`, `relayout()` in
  [large-scenes.md](large-scenes.md)).
- Layout animations that behave like the web's: Framer Motion's `layout` and
  `AnimatePresence`, GSAP's Flip plugin, the Web Animations API and View
  Transitions. Those libraries already solved interruptions, removal and
  timing; follow them unless a timeline gives us a better answer.
- Arbitrary-time sampling, including backward seeks, as for every other
  animation.
- Nodes outside any layout pay nothing, or close to it (see "Costs").

## Where it lives

```
scenery_2d            feature "layout", depends on cephal
  src/layout/         vocabulary (Layout, Align, …) with no world
                      dependency; conversion to cephal; the tree adapter;
                      text measurement through scenery_text
  Nodes               + layout_offset column
  World::update       + layout stage before propagation
  storage::Tree       + insert a child at an index
scenery_motiongfx     feature "layout" enables scenery_2d/layout
  canvas/layout.rs    builder methods, fields, structural steps, transitions
```

- **The world computes layout,** as `World::update` already owns text
  layout: it belongs to the frame (after sampling, before propagation),
  writes a node column, reads the private node table, and is useful without
  a timeline.
- **The integration authors and animates it:** everything about time.
- **No `scenery_layout` crate yet.** Each world lays out its own tree, so
  only the vocabulary could be shared, and `scenery_ui`'s will be far larger
  (block and inline flow, overflow, absolute positioning). Keep the
  vocabulary free of world types and move it into `scenery_layout` when
  `scenery_ui` starts. `scenery_ui` has its own world and its own adapter;
  `scenery_2d` is built for canvas throughput (its drawing order is rebuilt
  whenever the hierarchy changes) and doesn't suit a UI's workload.
- **cephal stays out of `scenery_2d`'s public API,** so its 0.x releases
  never break ours and only `src/layout/` would change for another engine.

## Engine: cephal

Decided: cephal, without a benchmark against Taffy. Both cover the same
CSS (cephal passes Taffy's 6,504 Chrome fixtures) and both lay out a
host-owned tree through traits. cephal is chosen because:

- It is built for retained, incremental layout: its scheduler recomputes
  dirty nodes deepest first and stops climbing when an answer doesn't
  change (Taffy clears caches up to the root), and `Tree::changed()` lists
  the nodes that moved.
- `scenery_ui` uses it too, so the player builds one layout crate, not
  two, and lays out the same way as the canvas.
- It tests incremental layout against cold layout bit for bit, which
  seeking relies on.

Risks: version 0.2 and one maintainer, contained by keeping cephal out of
`scenery_2d`'s public API.

### Driven through its traits, without a mirror

Decided: `scenery_2d` implements cephal's `LayoutTree`, `CacheAccess` and
`Incremental` over the node table, so there is one tree, results land in
our columns, and text is measured from our `Text` directly. A mirror (a
`cephal::Tree` of the laid-out nodes) was the alternative: less code,
since cephal's own tree does the bookkeeping, but a second copy of the
structure to keep in sync and results to copy out. zgui drives cephal
the same way over its box tree, and `scenery_ui` over its nodes.

cephal's scheduler, layout entry points and `StyleTable` are public. Two
things its own `Tree` does privately are done simply here:

- **What a style edit invalidates.** cephal's tree marks only the parent
  for placement-only edits (`flex-grow`, `align-self`); the adapter marks
  the node and its parent for every edit, which is always correct and
  costs a little more work. `scenery_ui` has the narrower rules
  ([as built](scenery-ui.md#what-a-change-of-style-lays-out)). Here only
  `grow`, `shrink` and `align_self` would gain by them.
- **Change tracking:** the adapter compares each stored result with the
  new one as it is written.

Correctness is tested against cephal's own `Tree`: random edits applied
to both must give equal layouts.

The current tree fits cephal's traits without reshaping storage:

| cephal needs | `scenery_2d` today | Work |
| --- | --- | --- |
| Stable node IDs | Generational slots (rows move, slots don't) | None: slots are `NodeId`s |
| Parent, children | Parent per row; children linked by slot, in order | None |
| `child_count`, `child_at(i)` | O(n) walks of the list | None: cephal's own `child_at` walks its list too |
| Style, cache, flags per node | Nothing | A sparse set for laid-out nodes, as box shadows have |
| Insert at an index | `append` and `raise` only | A child order a timeline sets, relinking the list (step 3, for `insert`) |
| y-down, top-left boxes | y-up, shapes placed by their centre | Conversion in the adapter |

cephal works in `f32`; the adapter converts. Its owned `Tree` rounds to
whole pixels by default; the canvas leaves rounding off, or motion steps a
pixel at a time.

## Positions: layout and transform are separate

```
world = parent_world × layout_offset × local
```

- `layout_offset` is written only by layout (and layout transitions). It
  can be read, not animated directly.
- `local` is today's `position()`, `rotation()` and `scale()`. Inside a
  layout it is CSS's `transform`: relative to the node's slot, never
  reflowing siblings. Outside a layout the offset is zero, so existing
  scenes don't change.
- The adapter puts a shape's centre at its box's centre, so rotation and
  scale pivot on the box centre (CSS's default `transform-origin`). A
  shape's `anchor` stays its pivot and doesn't move it out of its box.
- An item's authored size is its preferred size; when it grows or
  stretches, layout writes the size it draws at. `scale()` stays visual.
- Translation folds into the multiply: `parent × T(o) × L` is `parent × L`
  with `o` added to `L`'s translation.

## Step 1 as built

`World::set_layout(id, Layout)` gives a node a layout; a layout with a
direction makes it a container. `layout_offset` and `laid_out_size`
read the results after `update`. The adapter is
`crates/scenery_2d/src/layout/engine.rs`; the settle-in-step-1 questions
below were settled as recommended, except where this list says
otherwise.

- **A pass** runs in `update`, after texts are shaped and before
  transforms propagate, only when something it reads was written: a
  layout, a laid-out node's own data (`get_mut`, so its size or anchor),
  a container's children (added, removed, reparented, raised, activated
  or deactivated), or fonts. Writes record the node they touch, and the
  pass checks only those: their membership and style, and the containers
  to mark. A frame that writes nothing laid out runs no pass.
- **Places** are recomputed only for nodes whose box cephal changed, the
  nodes written, and the children of the containers among them.
- **A node whose container parent changes** (it becomes a root, or a
  root becomes an item) is marked even when its style didn't change:
  cephal asks it another question.
- **Every style edit marks the node and its parent** (cephal's `Own`
  case), until cephal exposes its narrower classification.
- **`active_mut`** records the value before; the pass marks the parent
  only if it changed.
- **cephal's per-node facts** (`query_meta`) come from what each style
  worked out when it was built, and leaves are cheap leaves on cephal's
  empty-leaf path, as cephal's own tree treats leaves with nothing to
  measure.
- **Sizes:** rectangles are drawn at the used size, circles at the
  largest radius that fits; texts ask for their shaped size and aren't
  wrapped by layout yet. Groups take their children's size. Paths,
  lines, triangles, chevrons and cameras are empty boxes at their
  origin.
- **Roots** (containers no container places) are laid out at
  max-content with their origin where their position puts it: a
  rectangle's anchor, a text's alignment point, otherwise the box's
  centre.
- **Not yet:** grid, `min`/`max`/`basis`, absolute items, text wrapping,
  `Rectangle::auto`, and inserting at an index.
- **Tests** compare incremental passes after random edits with cephal's
  own `Tree` laid out cold from the same structure, and painting with a
  hand-placed world.

### Measured

Instruction counts for one `update` after one write, from
`scripts/callgrind/layout` (`ab.sh`), before and after the pass was
driven by writes and the per-node facts cached:

| Case | Before | After |
| --- | --- | --- |
| A write outside any layout, with a 1,000-bar row | 595 | 595 |
| One bar's height, in a 1,000-bar row | 2,717,616 | 2,325,462 |
| One bar moved to the end of that row | 3,018,446 | 2,789,184 |
| One card's title, in 200 nested cards | 944,320 | 462,825 |

What remains in the row is cephal's flexbox over every child of the
container that changed, about 2,300 instructions per child: flexbox
places every sibling again when one changes. A row of thousands of
identical items (sorting bars) is cheaper placed directly; a fast path
for such containers is possible inside the adapter if a scene needs it.

## Step 2 as built

`crates/scenery_motiongfx/src/canvas/layout.rs`, as "Authoring" and
"Two ways to animate layout" describe, with these differences:

- **Names:** `Layout::new().flex_row()` and `.flex_col()`, as designed;
  `Direction` is exported but not in the prelude.
- **Containers** are groups and rectangles (`Layoutable`). Every object
  takes `.layout(..)`, `.grow(..)`, `.shrink(..)` and `.align_self(..)`;
  `.align_self` takes a fixed value (its target can still be animated).
- **Every object has a layout to animate:** one given none reads the
  defaults, and writing gives it them, so an item's `grow` animates
  without a layout being set first.
- **`.layout().to(layout)`** was interim until step 3, which made it a
  FLIP transition (see "Step 3: how FLIP is built").
- **A layout following a source** is written whole each frame, so
  inline setters after it are overwritten; give those values sources of
  their own.
- **Layout results** (`layout_offset`, `laid_out_size`) are read from the
  world after `update`, as painting runs it; they aren't targets to
  follow yet ("Where layout sits among bindings", below).
- Not yet: `Rectangle::auto()`, `.enter`, `.exit`.

## Step 3: how FLIP is built

The foundation is in `scenery_2d`: a node's `LayoutShift` draws it
`progress` of the way from a box of its own (an offset and a size) to the
box layout gives it now. Writing a shift lays nothing out again; it moves
the node's drawn place and, for kinds drawn at their laid-out size, its
size. Siblings are placed as if the node were in its box.

The rest is in `scenery_motiongfx`, in three parts.

**A transition step.** `group.layout().to(column)` lowers to:

- a switch of the layout at the step's start (a zero-length change);
- for each laid-out node under the container's layout root, a hold at
  its old box (`progress` 0) and a move easing `progress` to 1 with the
  step's timing.

The shift's values aren't known while lowering or baking. Core resolves
start values one field at a time, and a box depends on every sibling's
inputs at that moment. So each shift change follows a path prepared when
it bakes (`lower_prepared_change`), reading the old box from a record
that the plan below fills. Springs, easing,
`flow`, `.interrupt()` and the step's cue come from core as they are.
The record is shared and read lock-free (one `OnceLock` per transition).

**A plan after baking**, like `plan_source`'s, in time order of the
transitions' cues. For each start time `t`:

1. Sample at just before `t`, then `update`: each node's drawn box
   (place plus shift) before the change, including any shift still
   running from an earlier transition. That is the interruption rule:
   start from the box reached.
2. Fill each record with the node's old box. (A node that wasn't laid out
   before takes its size from a sample at `t`.)

All transitions starting at `t` share the two samples. A transition at
time zero has no "before" and applies at once, as on the web, where a
first render doesn't animate.

**Compile cost:** two samples and two layout passes per distinct start
time. **Runtime cost:** two shift changes per laid-out node under the
root (the hold is instant), and no extra layout.

Plumbing: `CompileContext` collects plans from lowering, and
`try_compile` runs them with `Scene`'s own.

Built as planned (`canvas/flip.rs`), with these notes:

- **`LayoutTarget`** is its own type rather than a `Target` alias, so
  `.to(..)` builds a transition; it forwards following and indexing to
  the whole-layout field. Its nested targets are unchanged.
- **Which nodes move:** the top container the target is in, and every
  node laid out under it or under the target, as the scene was built.
  A node that becomes a container only through an earlier transition
  isn't searched; widen this when an example needs it.
- **Two transitions in one layout that overlap in time** move the same
  nodes, so the later needs `.interrupt()`, even when it targets another
  container. Without it, compiling reports one overlap of `layout` per
  pair (whole-value fields are named for overlap errors, and identical
  reports merged).
- **Each node's change is two:** a zero-length hold that jumps it to its
  old box, then the move to its place. A path starts at the value
  before it (core's rule, which seeking backward relies on), so the jump
  is its own change, as `set` then `to` is anywhere else, and a staggered
  child waits in its hold until its move starts. Both read their records
  when sampled: core reads a prepared path's ends from the path, a fork
  change (the fork's `docs/prepared-interp.md`, "Ends read when
  sampled") offered upstream with prepared paths.
- **Moves head for the live layout.** A move draws its node at
  `lerp(old box, laid-out box now, eased progress)`, so a node waiting for
  its turn stays exactly in its old box (progress 0) whatever layout does,
  and a moving node heads for wherever its place is at each moment,
  landing in it. A first version drew the live box plus the old offset
  shrinking to zero (FLIP's usual form): waiting nodes then drifted with
  their new places when inputs changed during a stagger (bars widening as
  they moved slid out of their panel), and a moving node could first
  follow its place backwards. The blend is what Framer gets by measuring
  again on each layout change, exact every frame without restarting the
  ease, and needs only each node's old box.
- **`.back()`** returns with a transition back: the layout switches back
  and the boxes move from where they are then. The moves inside record
  no returns of their own, which would replay them the wrong way.
- **`.children(arrange)`** hands `arrange` one move per direct child of
  the target, in child order, each with the transition's timing and
  carrying what is laid out under that child; any combinator works
  (`flow`, `chain`, `all`, or a function of the author's). The container
  and nodes outside it move from the start. Direct children only, as
  Framer's `staggerChildren` and Flip's targets: a nested container
  staggers its own children with a transition of its own. On an
  animation with no transition inside, compiling reports it (a builder
  can't see inside, so it isn't a panic). A combinator that takes the
  moves directly needs no closure: `.children(chain)`. No `.stagger(..)`
  shorthand yet.
- **The plan's samples** are an instant apart (1 ns before the start, then
  the start). The switch is instant, so only the inputs animating
  alongside differ, by a nanosecond's worth.

### Structural steps as built

`group.insert(index, extra)`, `group.move_child(extra, index)` and
`extra.remove()` (`canvas/flip.rs`, `Structure`) are transitions of the
container, as `.layout().to(..)` is: the same holds, moves, plan and
`.children(..)`, with a different switch at the start. The
`layout_children` example ports Motion Canvas's insert and remove
scene and adds a move.

- **The order is a value.** `scenery_2d` keeps a `ChildOrder` (the
  children's IDs, shared) for each container a timeline reorders.
  Writing it relinks the children at the next `update` if it differs,
  which moves them in layout and in drawing order (the new order from
  the step's start, the web's default). Lowering creates it, so baking
  reads the order before each step; `raise`, `set_parent`, `add_to`
  and `remove` keep it up to date. cephal (like Taffy) has no CSS
  `order`, and integer `order` values couldn't express "move this one
  to index 3" as one value per node anyway.
- **Unopinionated.** The steps change the children and move the boxes;
  they don't animate the node itself. Its entrance or exit is an
  ordinary animation beside it, and `chain` or `all` chooses Framer's
  modes: `all([extra.remove(), extra.scale().to(0.0)])` is `popLayout`
  (it exits while the others close up), `chain([extra.scale().to(0.0),
  extra.remove()])` is `sync` (it keeps its space until it has exited),
  and `wait` is a `chain` of a removal and an insert. So there is no
  `.enter(..)`, `.exit(..)` or `.keep_space()`, and no reset to undo:
  a scene's own helpers (the example's `Pop` trait, an extension trait
  on `Handle<T>`) package the looks it wants. A first version scaled
  nodes in and out itself; that was an opinion in the step, and hid
  what changed.
- **`insert`** switches the order, `active` and `absolute` off at the
  start; the child has no old box (the plan finds it not shown), so it
  appears in its place as it is. It must already be the container's
  child (`scene.add_to(group, card.active(false))`); compiling reports
  another node. Between containers (`layoutId`) is not built.
- **`move_child`** switches the order only.
- **`remove`** (`popLayout`) makes the child `absolute` at the start,
  a new item setting (CSS's `position: absolute`, through cephal), so its
  siblings close up; it is pinned in its old box for the step's timing
  (a hold, then a pin instead of a move), then deactivated at the
  step's end, with `absolute` and its shift reset, and moved last. Its
  length is how long it stays: a step has a start and an end, and a
  removal needs both (out of the flow, then gone). Outside a container
  it only waits out its timing and deactivates.
- **Indices** count the container's children, inactive ones included,
  as Motion Canvas's do; since a removed child goes last, after
  removals they count the children shown. An index past the end is last.
- **`.back()`** doesn't undo a structural step: its return would be the
  opposite step (a removal for an insert), with an exit of its own.
- Not yet: between containers.

Then, in order: `Rectangle::auto`, and an accordion with wrapping text.

Estimated size:

- the transition, records and plan: one new file, `canvas/flip.rs`, of
  about 350 lines;
- about 80 lines in `canvas/layout.rs` and 40 in `scene.rs` and
  `animation.rs`;
- tests of about 250 lines;
- structural steps and `.children(..)`: another 300 to 400 lines across
  `canvas/flip.rs` and `canvas/node.rs`.

## Costs

Paid only by laid-out nodes: cephal's style, cache and flags (sparse set),
layout passes for containers whose inputs or structure changed, text
measurement for text items, and one blend tween per moved node during a
layout transition, as for any move (see "FLIP, computed while
compiling"). A frame that animates only transforms and paint runs no
layout.

Paid by every node: 16 bytes for `layout_offset`, an index into the sparse
set if it is EnTT-style, and one dirty check per update. Start with
`layout_offset` behind the feature and measure a flat scene with the
feature on and off; the alternative (the offset in the sparse set) costs a
branch per node in propagation instead.

## Authoring

GPUI's style: flat builder methods, any node can be a container, reuse
through functions and typed values. CSS's names, in full. A `Layout`
value works as a class; flat builder methods work as inline styles.

```rust
fn card(fill: Color) -> Object<Rectangle> {
    Rectangle::new(90.0, 120.0).radius(12.0).fill(fill) // exists
}

// Inline: flat methods, from a `Layoutable` capability trait (as
// `Fillable` and `Shadowable` give fill and shadows), writing into the
// node's layout.
let group = scene.add(Group::new().flex_row().gap(20.0).padding(20.0));

// A class: a plain `Layout` value, like `Shadow`, reusable through a `let`.
let row = Layout::new().flex_row().gap(20.0).padding(20.0).align_items(Align::End);
let group = scene.add(Group::new().layout(row));

// The class, then an inline override: later calls win, as with `.style(..)`.
let wide = scene.add(Group::new().layout(row).gap(32.0));

for fill in PALETTE {
    scene.add_to(group, card(fill)); // exists
}
let extra = scene.add(card(BLUE).active(false)); // exists

// A container that is also a visible card, sized to its content.
let panel = scene.add(Rectangle::auto().fill(SURFACE).flex_col().gap(12.0).padding(16.0));
```

- **One property, one value.** `Layout` holds a node's container settings
  (`flex_row`, `flex_col`, `gap`, `padding`, `align_items`,
  `justify_content`, wrapping) and its item settings (`grow`, `shrink`,
  `basis`, `align_self`, minimum and maximum sizes), as one CSS rule does.
  Container settings matter on a node with children; item settings on a
  child of a container. Only a container's direct children are laid out; a
  child of an item keeps its manual position unless the item is a
  container too.
- **The preferred size is the shape's own** (`Rectangle::new(w, h)`,
  `rect.width()`), not repeated in `Layout`; `Rectangle::auto()` and
  `Group` take theirs from their content.
- **The builder and the target follow the existing pattern** (`.fill(RED)`
  when building, `card.fill()` to animate): `.layout(row)` or the flat
  methods when building, `group.layout()` to animate, read or follow (see
  "Animation").
- **Nothing is inherited.** CSS doesn't inherit layout properties either.
- **No class names.** A `let` binding of a typed value is the class: a typo
  is a compile error. Components are functions returning builders, as in
  GPUI. A shared `Style` across every property is the agreed direction
  (see [authoring-architecture.md](authoring-architecture.md#which-api-to-use)).
- Full names rather than Tailwind's (`padding`, not `p`; no `gap_4`): they
  are also targets (`group.layout().padding()`), and `Text` already has
  `.align(TextAlign)`.

## Animation

### What the web libraries do

| | Framer Motion | GSAP Flip | Browser APIs |
| --- | --- | --- | --- |
| Layout changes | `layout`: any change in an element's box animates, whatever caused it | `Flip.getState(..)`, change anything, `Flip.from(state, vars)` | `startViewTransition(update)` |
| What animates | The resulting box | The resulting box, plus listed `props` | Snapshots of before and after |
| Removal | `AnimatePresence`: kept until its exit ends; `sync` keeps its space, `popLayout` takes it out of flow at once, `wait` runs exit before enter | `absolute: true` takes elements out of flow; `onLeave`/`onEnter` | The old snapshot fades out |
| Between containers | `layoutId` | Works across containers | `view-transition-name` |
| Interruption | Starts from the current visual box; springs keep velocity | `getState` mid-flight records the current box | A new transition skips the running one |
| Timing | Per value: `transition={{ layout: {..}, opacity: {..} }}` | One `vars` per `Flip.from`; other tweens added to its timeline | Per animation (`{ duration, easing, delay }`); per named element in View Transitions |

All three animate an element's **box** (position and size together) with
one timing per element, and give everything else (opacity, colour) its own.
None times x, y, width and height separately inside a layout animation.

### Two ways to animate layout, both kept

- **Inputs:** one number of the layout, `group.layout().gap().to(56.0)`
  (a nested target, the convention in
  [authoring-architecture.md](authoring-architecture.md)). Layout re-runs
  every sample, so every frame is a real layout. Suits continuous changes:
  gap, padding, a growing bar. Seeking works because layout is a pure
  function of its inputs.
- **Boxes:** the whole layout, `group.layout().to(column)`, or a
  structural change (insert, remove, reorder) moves each affected node
  from its old box to its new one (FLIP), as Framer and Flip do. This is
  the only way to animate discrete changes (direction, wrapping,
  justification), and smoother for large changes: with animated inputs,
  items jump between wrapped lines mid-way.

The rule: a single number interpolates; a whole layout or a change of
structure animates boxes.

### FLIP, computed while compiling

Framer and Flip both use FLIP: measure the **F**irst box, apply the change
and measure the **L**ast box, **I**nvert (offset the element back to where
it was), then **P**lay (animate that offset to zero). The offset is drawn
on top of the element's real new layout, never instead of it.

Scenery does the same while compiling, so playback does no extra layout:

1. At a structural step's start, lay out the container in its old and its
   new structure, with the inputs at that moment.
2. Each node whose box changed is held at its **old box**, offset and
   size.
3. It is drawn blended from that box to its live laid-out one, the blend
   tweened from 0 to 1 with the step's timing (see "Moves head for the
   live layout" under step 3).

- **Runtime cost:** one tween per moved node, the same as any move.
  Layout runs at the structural change (its structure changed) and
  whenever inputs change, as it would without the transition.
- **Compile cost:** two layout passes per structural step.
- **Changes during the transition stay correct.** The blend heads for the
  live layout, so if `gap` animates or a sibling grows meanwhile, nodes
  still finish exactly in place, never jumping.
- **The "before" layout** needs the inputs at the step's start. Compiling
  already resolves values there (`to_with`, `.back()`); inputs that follow
  signals need their bindings evaluated at that time too (to verify in
  step 3).
- **On the timeline** the structural change is a discrete field applied at
  the step's start (core replays these on seeks, as with `set_active`),
  and each blend is an ordinary field tweened to 1. Timing, springs,
  `.interrupt()`, `.back()` and `flow` come from core unchanged.

Shapes are redrawn at their blended size rather than
scaled like a snapshot, so neither Flip's `nested` option nor Framer's
scale correction is needed; children follow their parent's offset through
the hierarchy.

Rejected: laying out both structures on every sampled frame and blending
them (an earlier draft). It gives the same result except mid-way through a
transition whose inputs change, for two layout passes per frame.

### Steps

```rust
steps.push(group.insert(1, extra));       // activate, then move siblings apart
steps.push(group.move_child(extra, 3));   // reorder
steps.push(group.layout().to(column));   // a new layout, as one FLIP
steps.push(extra.remove());               // see "Removal"
```

The layout target uses `Animate`'s existing verbs, which behave as they do
for every other value:

| Call | Effect |
| --- | --- |
| `group.layout().to(column)` | Animate to `column` (FLIP) |
| `group.layout().to_with(\|l\| l.flex_col())` | Animate to a layout computed from the one at the step's start: changes only what the closure changes |
| `group.layout().set(column)` | Switch instantly |
| `group.layout().from(row)` | Hold `row` until this step, then animate to the current layout (an entrance) |
| `group.layout().gap().to(56.0)` | Animate one input (see above) |
| `Group::new().layout(&signal)` | Follow a signal, as any property can |

`Layout`'s implementation of the sealed `Build` trait is what turns a
change of the whole value into a discrete switch plus FLIP blends.

- `insert` and `move_child` are on the container (they need it and an
  index); `remove` is on the child, which has exactly one parent: the
  DOM's split (`parent.insertBefore`, `child.remove()`) and Motion
  Canvas's. `group.remove(extra)` would repeat information and fail at
  compile time for the wrong group.
- Changes to one container that start together with the same timing form
  one before/after pair, so a FLIP-style "describe the end state" needs no
  separate API: group them.

```rust
steps.push(
    all([
        group.layout().to(column),  // direction, gap, alignment: one FLIP
        group.insert(1, extra),     // part of the same pair
        extra.fill().to(BLUE),      // a non-layout field: an ordinary tween
    ])
    .over(ms(600))                  // exists: a group's timing applies inside
    .ease(ease::cubic::ease_out),
);
```

### Example: a row of cards becomes a column

```rust
let row = Layout::new().flex_row().gap(20.0).align_items(Align::Center);
let column = Layout::new().flex_col().gap(12.0).align_items(Align::Start);

let group = scene.add(Group::new().layout(row));
let cards: Vec<_> = PALETTE
    .iter()
    .map(|&fill| scene.add_to(group, card(fill)))
    .collect();

// All cards together, with the transition's own timing.
steps.push(group.layout().to(column).over(ms(600)).ease(ease::cubic::ease_in_out));

// A spring instead of a tween (Spring exists in motiongfx_interp).
steps.push(group.layout().to(row).spring(Spring::timed(ms(500)).bounce(0.2)));

// Change only the direction, keeping the rest of the current layout.
steps.push(group.layout().to_with(|layout| layout.flex_col()));

// One card after another, 40 ms apart, each move 500 ms; `.rev()` on
// `moves` starts from the last card.
steps.push(
    group.layout().to(column).children(|moves| flow(ms(40), moves)).over(ms(500)),
);

// With non-layout changes that keep their own timing.
steps.push(
    all([
        group.layout().to(row),
        all(cards.iter().map(|card| card.fill().to(BLUE).over(ms(200)))),
    ])
    .over(ms(600)),
);

// Out and back: `.back()` returns every property the step changed.
steps.push(group.layout().to(column).over(ms(400)).back().over(ms(400)));

// Instantly, with no animation.
steps.push(group.layout().set(row));
```

`.to(column)` replaces the whole layout, as switching a CSS class does;
fields `column` doesn't set take their defaults. Use `.to_with(..)` to
change part of it.

### Timing

Layout steps are ordinary steps: `.over()`, `.ease()`, `.spring()`,
`.delay()`, `.interrupt()` and `.back()` exist and apply directly;
`scene.defaults` is only the fallback.

What can be timed separately, following the web libraries:

| Part | How |
| --- | --- |
| The moves of a transition | The step's own `.over()`/`.ease()`/`.spring()` (Framer's `transition.layout`) |
| Non-layout fields changing alongside | Their own steps in the same `all`; one that sets its own timing keeps it (exists) |
| Entering and exiting nodes | `.enter(..)` / `.exit(..)` take an animation with its own timing |
| Siblings one after another | `.children(..)` hands the per-node moves, in child order, to the existing `flow` or any other combinator (GSAP's `stagger`, Framer's `staggerChildren`) |
| Animated inputs | Their own `.to(..)` steps |

**Defaults, as on the web:** without `.children(..)`, every affected node
moves together with the step's timing. Framer animates every `layout`
element at once unless a parent's transition staggers its children; Flip's
`stagger` defaults to 0; View Transitions run every group at once. Every
node whose box changes takes part, like Framer's `layout` and Flip's
captured targets, without opting in per node.

Each moved node has its own tween. A node whose move hasn't started yet
keeps its hold, so it stays in its old box, and staggering needs nothing
beyond `flow`.

Separate timing for position and size inside one move is possible here
(both are blended boxes, not a scale transform) but no web library offers it;
leave it out until an example needs it.

### Removal

As built, the exit is an animation beside the removal (see
"Structural steps as built"); the design below is kept as written.

`extra.remove()` follows `AnimatePresence`'s `popLayout` by default:

1. At the step's start the node leaves the flow; its siblings start closing
   the gap.
2. It stays at its last box, out of flow, like `position: absolute` in its
   container: still the container's child, so it follows the container.
3. Its exit plays (scaling down by default), then it is deactivated with
   `set_active(false)`. It keeps its ID and data, isn't drawn, and returns to
   the flow if a seek goes back before the removal.

Its local transform is untouched and never converted to world space; only
its slot is frozen.

```rust
extra.remove()                              // leave flow, exit in place, deactivate
extra.remove().keep_space()                 // AnimatePresence's sync mode
extra.remove().exit(fade().over(ms(150)))   // choose the exit and its timing
extra.set_active(false)                     // exists: instant, no exit
extra.absolute()                            // CSS position: absolute: out of flow, visible
```

`insert` mirrors it: the node is activated, enters the flow, and plays its
enter animation while its siblings move apart.

**Between containers** (Framer's `layoutId`): `other.insert(0, extra)`
while `extra` is in `group` reparents it. Its box starts at its old world
position, converted into the new parent's space, and moves to its new
slot. This is the only place layout uses world space; `local` is still
untouched.

### Interruptions

On the web, Framer measures the current visual box (layout plus the
running transform) and starts the new FLIP from it; GSAP's `getState`
mid-flight records the current box, and `Flip.from` kills earlier flips
of the same targets; View Transitions instead skip the running
transition to its end. Scenery follows Framer and Flip: compiling knows
the visual box at the cut (where the running blend draws it), so the
new transition starts from there, and `.interrupt()` cuts the old
blend's tween, which is core's existing rule (start from the value reached).
Interrupts cost nothing extra at runtime. Two overlapping transitions on
one container without `.interrupt()` are a compile error, as for any
property. Core carries the value across a cut but
not the speed; Framer carries velocity for springs. Springs that keep their
speed when cut are designed for core in the fork's
[interruption.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/interruption.md).

## Open questions

To settle in step 1, since they shape `scenery_2d` (recommendations
given):

- **Where a laid-out size goes.** CSS separates the *specified* value
  (`width: 100px` or `auto`, an input) from the *used* value (the box
  layout computes, read with `getBoundingClientRect`). A flex item's width
  is its preferred size, and `flex-grow` or `flex-shrink` change the used
  size without touching the style. Framer and Flip measure used boxes and
  never write them back into styles (Flip with `scale: false` sets inline
  sizes only during a flip and removes them after). Recommended, the same:
  a `layout_size` beside the node's layout data, which the painter draws
  with (blended during a FLIP) in place of the authored size. The
  authored field (`width()`, a circle's `radius()`) is never overwritten,
  so it stays the preferred-size input and animating it stays a pure
  function of time. Each kind maps its box to its geometry: a rectangle
  takes the size; a circle the largest radius that fits; a text the width
  as its wrap width; paths and lines keep their shape and are placed by
  their bounds, never stretched.
- **Where a root container sits.** Recommended: as a shape does, its
  `position` places its box's anchor (centre by default). Its available
  space is its own size when set, otherwise its content's (max-content).
- **Text items** are measured through `scenery_text`; a constrained width
  becomes the wrap width, and shaping is cached as today.
- **Which kinds take part.** Recommended: `Group` and `Rectangle` as
  containers (`Layoutable` on both); every kind as an item.

Later steps:

- **Drawing order during a reorder.** On the web, paint order follows DOM
  order, which changes at once: Framer's layout animations draw in the new
  order from the start (its `Reorder` raises only the dragged item, by
  `z-index`), View Transitions paint their groups in the new state's
  order, and Flip offers a `zIndex` option for elements while they flip.
  Recommended: the new order from the step's start, the web's default;
  raising a moving item stays the author's (the existing raise, or later
  an option like Flip's `zIndex` if an example needs it).
- **Staggering: the name `.children(..)`, and its misuse.** Framer puts it
  on the parent's transition (`staggerChildren`, `delayChildren`,
  `staggerDirection`; newer `delayChildren: stagger(0.1, { from: "last" })`);
  GSAP and Motion One take `stagger` with `from: "start" | "center" |
  "end" | "edges" | index`. Recommended: keep `.children(..)` after
  Framer's names, handing the moves in child order to `flow` or any
  combinator; GSAP's `from` options are iterator operations (`.rev()`,
  sorting by distance from a centre). On a step with no layout change,
  Framer and GSAP silently do nothing; recommended instead a
  `#[track_caller]` panic, AGENTS.md's rule for misuse visible while
  building.
- **Storage per laid-out node.** Browsers share identical computed style
  structs between elements (Servo's and Gecko's style sharing, through
  reference-counted structs). Recommended: measure `Layout` and
  `cephal::Style`; if large, store each distinct cephal style once and
  give nodes an index, as browsers share theirs. A container whose inputs
  animate gets its own entry.
  `scenery_ui` interns its styles this way (its `style_store.rs`); there
  styles are mostly shared. Here they aren't: a leaf's cephal style embeds
  its own size (`style(&entry.layout, preferred)` sets `style.size`), so
  nearly every leaf style is unique, and interning would only add a
  lookup, and churn whenever a size animates. A candidate to measure:
  move a leaf's size out of its style into `measure`, so leaves with the
  same layout settings share one style and its `StylePlan`. A/B it with
  `scripts/callgrind/layout`, and change it only if the counts improve.
- **Where layout sits among bindings.** In browsers, writing a layout
  input and then reading a box forces a synchronous layout ("layout
  thrashing"); Framer batches every read before every write in a frame;
  `ResizeObserver` delivers sizes after layout and reports a loop error
  when observers keep resizing what they observe. Recommended: layout
  becomes a node in `BindingPlan`'s order. Bindings that write layout
  inputs run before it, bindings that read laid-out boxes after it, and a
  binding that reads a box to write an input of the same layout is a
  cycle, reported by `compile` as the plan's other cycles are.

## Order of work

1. `scenery_2d`'s `layout` feature with static layout, settling the
   step 1 questions above; tests that incremental equals cold layout and
   that seeks agree. M7 measures its cost under callgrind (no engine
   comparison).
2. `Layout`, the `.layout(..)` builder and target, the flat `Layoutable`
   methods, and animated inputs in `scenery_motiongfx`.
3. Structural steps with FLIP transitions, removal and timing.
4. Port `insertion_sort` (no `slot()`) and the sorting example's bars.
