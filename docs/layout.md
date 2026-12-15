# Canvas layout and layout animation

Status: **proposed, phase 14, not started.** This is the design record for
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

## Engine: cephal, gated by M7

cephal and Taffy both lay out a host-owned tree through traits, so neither
needs a mirrored tree. cephal fits the design better:

- Its scheduler recomputes dirty nodes deepest first and stops climbing when
  an answer doesn't change; Taffy clears caches up to the root.
- `Tree::changed()` lists the nodes that moved.
- `zgui_editor` lays out with it too.
- It passes Taffy's 6,504 Chrome fixtures and tests incremental layout
  against cold layout bit for bit.

Risks: version 0.2 and one maintainer. Its README's speed-ups over Taffy
(2–5× cold, 18–116× for one edit in 100k nodes) are the author's figures
on UI-shaped trees; canvas layouts are small subtrees. **M7** (see
[scenery-2d.md](scenery-2d.md)) compares both engines on canvas-shaped
trees under callgrind before any adapter is written; if they're close,
Taffy's maturity decides.

The current tree fits cephal's traits without reshaping storage:

| cephal needs | `scenery_2d` today | Work |
| --- | --- | --- |
| Stable node IDs | Generational slots (rows move, slots don't) | None: slots are `NodeId`s |
| Parent, children | Parent per row; children linked by slot, in order | None |
| `child_count`, `child_at(i)` | O(n) walks of the list | A count in `Links`, or a children array per laid-out parent rebuilt when the tree is stale |
| Style, cache, flags per node | Nothing | A sparse set for laid-out nodes, as box shadows have |
| Insert at an index | `append` and `raise` only | An `insert_before` on the list |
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

## Costs

Paid only by laid-out nodes: cephal's style, cache and flags (sparse set),
layout passes for containers whose inputs changed, text measurement for text
items, and the second pass during a layout transition (see below). A frame
that animates only transforms and paint runs no layout.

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
// `Fillable` and `Shadowed` give fill and shadows), writing into the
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
  structural change (insert, remove, reorder) blends each affected node's
  box from its old layout to its new one, as Framer and Flip do. This is
  the only way to animate discrete changes (direction, wrapping,
  justification), and smoother for large changes: with animated inputs,
  items jump between wrapped lines mid-way.

The rule: a single number interpolates; a whole layout or a change of
structure blends boxes.

### Box blending instead of compile-time FLIP

The plan originally baked FLIP into clips while compiling: lay out before
and after the change, then emit an ordinary tween of `layout_offset` from
the old position to the new. Playback would then cost the same as any move.
That breaks in two ways:

- **Concurrent changes make the clips wrong.** If `gap` animates, a sibling
  grows, or another item is inserted while a reorder plays, the baked end
  positions no longer match the real layout; nodes arrive in the wrong place
  and jump when the clip ends.
- **The "before" layout depends on everything earlier.** Compiling would
  have to replay every previous step to know it.

Instead, a transition is sampled. While it runs, the container is laid out
twice with the **current** inputs, once in the old structure and once in the
new, and each node's `layout_offset` and laid-out size are blended by the
transition's eased progress. It ends exactly on the true layout, stays a
pure function of time (so seeks work), needs no layout while compiling, and
costs a second pass of that one container only while the transition runs.
When nothing else changes, it is identical to FLIP.

On the timeline this is two existing kinds of change: the structural
change is a **discrete** field applied at the step's start (core already
replays these on seeks, as with `set_active`), and a per-container
**progress** field tweens from 0 to 1 with the step's timing. Timing,
springs, `.interrupt()` and `.back()` then come from core unchanged.

Shapes are redrawn at their real blended size rather than scaled like a
snapshot, so neither Flip's `nested` option nor Framer's scale correction
is needed; children follow their parent's blended offset through the
hierarchy.

### Steps

```rust
steps.push(group.insert(1, extra));       // activate, then blend siblings apart
steps.push(group.move_child(extra, 3));   // reorder
steps.push(group.layout().to(column));   // a new layout, as one blend
steps.push(extra.remove());               // see "Removal"
```

The layout target uses `Animate`'s existing verbs, which behave as they do
for every other value:

| Call | Effect |
| --- | --- |
| `group.layout().to(column)` | Blend to `column` |
| `group.layout().to_with(\|l\| l.flex_col())` | Blend to a layout computed from the one at the step's start: changes only what the closure changes |
| `group.layout().set(column)` | Switch instantly |
| `group.layout().from(row)` | Hold `row` until this step, then blend to the current layout (an entrance) |
| `group.layout().gap().to(56.0)` | Animate one input (see above) |
| `Group::new().layout(&signal)` | Follow a signal, as any property can |

`Layout`'s implementation of the sealed `Build` trait is what turns a
change of the whole value into a discrete switch plus box blending.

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
        group.layout().to(column),  // direction, gap, alignment: one blend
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
| The box blend of a transition | The step's own `.over()`/`.ease()`/`.spring()` (Framer's `transition.layout`) |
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

Each laid-out node in a transition has its own progress, from its old box
(0) to its new one (1); the container's two layout passes are shared. A
node whose move hasn't started yet stays in its old box, so staggering
needs nothing beyond `flow`.

Separate timing for position and size inside one blend is possible here
(both are blended values, not a scale transform) but no web library offers
it; leave it out until an example needs it.

### Removal

`extra.remove()` follows `AnimatePresence`'s `popLayout` by default:

1. At the step's start the node leaves the flow; its siblings start closing
   the gap.
2. It stays at its last box, out of flow, like `position: absolute` in its
   container: still the container's child, so it follows the container.
3. Its exit plays (a fade by default), then it is deactivated with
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
enter animation while its siblings blend apart.

**Between containers** (Framer's `layoutId`): `other.insert(0, extra)`
while `extra` is in `group` reparents it. Its box starts at its old world
position, converted into the new parent's space, and blends to its new
slot. This is the only place layout uses world space; `local` is still
untouched.

### Interruptions

`.interrupt()` already starts the new animation from the value reached,
which is Framer's and Flip's rule. For a blend, the new "before" is the
blend reached at the cut, still evaluated with current inputs (the earlier
pair with its progress frozen at the cut), so it stays seekable. Two
overlapping transitions on one container without `.interrupt()` are a
compile error, as for any property. Core carries the value across a cut but
not the speed; Framer carries velocity for springs. Springs that keep their
speed when cut are designed for core in the fork's
[interruption.md](https://github.com/thelazylamaGit/motiongfx/blob/main/docs/interruption.md).

## Open questions

To settle in step 2, since they shape `scenery_2d` (recommendations
given):

- **Where a laid-out size goes.** Recommended: a `layout_size` beside the
  node's layout data, which the painter draws with in place of the
  authored size. The authored field (`width()`, a circle's `radius()`) is
  never overwritten, so it stays the preferred-size input and animating
  it stays a pure function of time. Each kind maps its box to its
  geometry: a rectangle takes the size; a circle the largest radius that
  fits; a text the width as its wrap width; paths and lines keep their
  shape and are placed by their bounds, never stretched.
- **Where a root container sits.** Recommended: as a shape does, its
  `position` places its box's anchor (centre by default). Its available
  space is its own size when set, otherwise its content's (max-content).
- **Text items** are measured through `scenery_text`; a constrained width
  becomes the wrap width, and shaping is cached as today.
- **Which kinds take part.** Recommended: `Group` and `Rectangle` as
  containers (`Layoutable` on both); every kind as an item.

Later steps:

- Chained interrupts: each frozen pair costs a layout pass while it lasts;
  drop pairs whose weight reaches zero.
- Drawing order follows sibling order, so a reorder changes which item is
  drawn on top at the step's start. Framer has the same; decide whether
  moving items should draw on top during a transition.
- The name `.children(..)` (after Framer's `staggerChildren` and
  `delayChildren`), and what calling it on a step that isn't a layout
  change does (likely a `#[track_caller]` panic, as `.over()` on a wait
  is).
- `Layout`'s size (it is copied into styles and values); check it as
  AGENTS.md asks, since only laid-out nodes store one.
- `BindingPlan` gains layout as a node in its order, so a `computed` that
  reads a laid-out size runs after layout.

## Order of work

1. M7: both engines on canvas-shaped trees, under callgrind.
2. `scenery_2d`'s `layout` feature with static layout; tests that
   incremental equals cold layout and that seeks agree.
3. `Layout`, the `.layout(..)` builder and target, and animated inputs in `scenery_motiongfx`.
4. Structural steps with box blending, removal and timing.
5. Port `insertion_sort` (no `slot()`) and the sorting example's bars.
