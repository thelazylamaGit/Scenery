# SVG

Status: proposed 2026-12-19, and extended to the UI 2026-12-27. The UI's
[`Icon`](#icon) is built; nothing else is. One small crate reads a file into shapes, and three things
use them:

| Crate | An SVG is |
| --- | --- |
| `scenery_ui` | [one node](#in-the-ui), or a node for each shape |
| `scenery_2d` | [`Group` and `Path` nodes](#in-the-engine-animatable-objects) |
| `scenery_motiongfx` | those, animated by `id` |

## Reading a file

`usvg` does the hard parts of SVG: CSS and presentation attributes,
`<use>`, units, and turning basic shapes (`rect`, `circle`, `ellipse`,
`polygon`, ...) into paths. It parses but doesn't render. The shared crate
turns its tree into shapes in paint order: outline, fill, stroke, clip,
transform and `id`. It has no renderer in it, and is the only one that
depends on `usvg`.

`vello_svg` and `anyrender_svg` read with `usvg` too, but draw straight to
Vello's scene and to AnyRender's own trait. Neither is our `Sink`, so
neither would draw on every backend, and both give back a picture rather
than shapes.

`usvg` replaces `currentColor` with a fixed colour as it parses. To tell
which paints it was, parse twice with two different colours and see which
paints differ, as zgui does.

## In the UI

Two things (agreed 2026-12-27): `Icon`, our own, for one shape in one
colour, and `svg(..)`, the web's, for all else an SVG can hold.

### `Icon`

```rust
const PLAY: Icon = Icon::new("M8 5v14l11-7z");
const CHECK: Icon = Icon::new("M4 12l5 5L20 6").stroke(2.0);

PLAY.class(css::icon)
Button::new(PLAY).aria_label("Play")
```

It is a component, so a type, and a constant one can be used any number of
times. It has an outline, the square that was drawn in (24 by 24, unless
`.view_box(..)` says otherwise) and whether it is filled or stroked, which
a string alone wouldn't say. It is always the text's colour. `kurbo` reads
the outline, so a program with only icons does without `usvg`.

Built 2026-12-27, in `scenery_ui_primitives`. It is as large as the
letters beside it unless a class gives a size, and assistive technology
isn't told of it unless it has an `aria_label`. A string that isn't a path
panics when the icon is put in the tree. Holes are by the non-zero rule
only, until [fill rules](#gaps-to-close) are there.

### `svg(..)`

An `svg` element. All of this is proposed.

**A whole picture is one node.** For logos, illustrations and icons of
several colours:

```rust
// Of a file, or written in place: both are text.
svg(include_str!("logo.svg")).class(css::logo)
svg(r#"<svg viewBox="0 0 16 16"><path d="M4 2v12l10-6z"/></svg>"#)

// One that may not be right, such as a file a person opened.
let picture = SvgFile::parse(&text)?;
svg(picture)
```

Text that isn't an SVG panics with the line `svg(..)` is on: it was
compiled in, so it is the program's mistake. What was read is kept by its
text, so a picture shown a hundred times is read once.

```css
.logo { width: 120px; color: var(--foreground); }
.logo:hover { color: var(--primary); }
```

- The node has classes, states and handlers as any other; what is in the
  picture has none.
- `currentColor` is the node's text colour. Other colours stay as drawn.
- `viewBox` and `preserveAspectRatio` fit it to the node's box.
- Its shapes are shared by every node that shows it, and its drawing is
  kept until its size or colour changes.

**Shapes that do something are children,** each a node, for a map, a
diagram or a chart:

```rust
Svg::with_view_box(0.0, 0.0, 200.0, 100.0)
    .child(
        path("M10 10h80v60z")
            .class(css::country)
            .on_click(move |_| chosen.set(Some(country))),
    )

// Over a picture.
svg(include_str!("map.svg"))
    .child(path(REGION).class(css::region).on_click(select))

// Those of a file, instead of the picture.
Svg::with_view_box(..)
    .child(map.paths().map(|path| path.class(css::country)))
```

```css
.country { fill: #ddd; stroke: white; }
.country:hover { fill: var(--primary); }
```

This is a later step, and changes nothing about a whole picture. It needs
CSS's `fill`, `stroke` and `stroke-width`, and a pointer to hit a shape's
outline rather than its box. A node for each shape costs more than one for the picture,
so use it for shapes that have a class, a state or a handler.

### What drawing one costs

- **Nothing changed:** no frame is drawn.
- **Something else changed:** the node's drawing is kept.
  `scenery_render_wgpu` compares each stretch of neighbouring paths with
  the last frame's and uses what it prepared for it if they are equal
  (`PathRuns`). The GPU still draws it, as it redraws the whole window;
  the CPU backend redraws only what changed.
- **One path changed:** its whole stretch is prepared again.

An image is a copy of pixels, so it is cheaper on the GPU than paths are,
but blurs when scaled. Two later steps give an SVG that speed without
changing how it is used:

- Icons drawn once for each size into the atlas, and copied from there. An
  `Icon` is kept without its colour, and tinted, so that a hover draws
  nothing new.
- A large picture that moves or fades gets a layer of its own, as
  [scenery-ui.md](scenery-ui.md#layers-planned-2026-12-23) plans, drawn
  again when scaled up.

## In the engine: animatable objects

The `Svg` types and the `load`, `parse`, `insert`, `id`, `path`, `group`, `paths` and `root`
calls below are the proposal. The handle properties and combinators they
are used with (`.end().to(..)`, `.fill().to(..)`, `.rotation()`,
`.opacity()`, `chain`, `all`, `flow`, `scene.add`, `scene.compile`) are
today's API.

An SVG file is inserted into the world as ordinary
`Group` and `Path` nodes, one per element. Each element can then be
animated like a path built by hand.

```rust
let logo = scene.add(
    Svg::load(include_str!("logo.svg"))
        .position((0.0, 120.0))
        .scale(2.0),
);
let wing: Handle<Path> = logo.path("wing");
let body: Handle<Group> = logo.group("body");

let compiled = scene.compile([chain([
    flow(ms(80), logo.paths().map(|p| p.end().to(1.0).over(ms(600)))),
    all([
        wing.fill().to(Color::from_rgb8(255, 180, 0)).over(s(1)),
        body.rotation().to(0.3).over(s(1)),
        logo.root().opacity().to(0.5).over(s(1)),
    ]),
])]);
```

### Why import, not draw the file whole

`vello_svg` turns an `usvg` tree into a `vello::Scene`. Drawing a whole
SVG that way would:

- serve only the Vello GPU recorder. `vello_cpu` and `vello_gpu` draw
  through `scenery_render_vello_common`'s `Context` trait, and wgpu would
  need a new display-list item, so each backend would need its own
  conversion;
- add a Vello dependency to `scenery_2d`, which the engine's independence
  from renderers rules out;
- leave the SVG as one opaque item, which can only be moved or faded as a
  whole.

Every backend already draws `Path` items: the Vello backends directly, and
`scenery_render_wgpu` by handing them to Vello. Importing into `Group` and
`Path` nodes needs no change to the sink, the display list or any backend,
and every element gets its fill, stroke colour and width, `start` and
`end` trim, position, rotation, scale and opacity.

### The two layers

**`scenery_2d::svg`**, behind an `svg` feature, reads a file with the
shared crate and inserts its nodes:

```rust
let tree = scenery_2d::svg::Svg::parse(include_str!("logo.svg"))?;
let logo = tree.insert(&mut world, parent);
let wing: Option<NodeId> = logo.id("wing");
```

`parse` returns a `Result`: a file that isn't valid SVG is an error the
caller handles. `insert` returns the root `Group` and the nodes by SVG
`id`.

**`scenery_motiongfx::canvas::Svg`** is a `Component` whose root is a
`Group`, so `position`, `scale`, `rotation` and `opacity` work as on any
component. Adding it returns handles:

- `path(id)` and `group(id)` return a `Handle<Path>` or `Handle<Group>`.
  A missing `id`, or one naming the other kind, is misuse visible while
  building, so they are `#[track_caller]` panics.
- `paths()` iterates every path in document order, with or without an
  `id`, for animating them all together.
- `root()` is the root group.

`Svg::load` panics with the caller's line if the file doesn't parse: it
is meant for files compiled in with `include_str!`. Files read at run
time go through `scenery_2d::svg::Svg::parse` and handle the error.

### Decisions

- **Draw-on measures length.** Imported paths use `Trim::Length`
  ([path-trim.md](path-trim.md)). An SVG's segments vary widely in length,
  and equal shares per segment would make the drawn end jump. Import
  leaves `end` at 1; an option such as `.drawn(0.0)` sets every path's
  `end` to start hidden.
- **Transforms that fit a node stay on the node.** Where an SVG transform
  splits into a translation, a rotation and a uniform scale, it stays on
  the group so it can be animated. Skew and non-uniform scale are baked
  into the children's geometry.
- **The y-flip is baked in.** SVG's y points down and the canvas's up.
  The flip goes into the geometry at import, so animated positions and
  rotations read in canvas terms (y up, counterclockwise).
- **Group opacity is multiplied, not a layer.** Our opacity is multiplied
  down the tree; SVG fades a group as one layer, so overlapping children
  look different when faded. If that matters, the existing mask push
  (`PushMask`) could serve as the layer.

## Gaps to close

| SVG feature | Today | Work |
| --- | --- | --- |
| `fill-rule="evenodd"`, `clip-rule` | Fills and clips are non-zero only | A fill rule in `Paint` and for clips, and on `Path`. Vello supports even-odd. Many icons with holes need it. |
| `currentColor` | A widget's `PaintCx::color()` is its node's text colour, and has it painted again when that changes | Telling which of a file's paints it was. |
| `stroke-dasharray` | Only `Line` dashes | Dashes on `Path`. |
| Gradient strokes | `StrokePaint` takes one colour | A gradient `Fill` for strokes. Gradient fills already work and carry their own transform. |
| `<text>` | — | Start with `usvg`'s `text` feature off. Later, convert text to paths with `fontdb`, or map it to `scenery_text`. |
| `<image>`, filters, patterns, luminance masks | — | Skipped and reported at first. |
| Morphing one shape into another | `geometry` is an `Arc<BezPath>` | A separate design: it needs matched path elements. |

## Order

1. Fill rules and gradient strokes in the renderer, the shared crate, and
   the UI's `Svg` as one node. This covers most icons and logos.
2. The `scenery_2d::svg` import, and the `canvas::Svg` component with
   lookup by `id`.
3. Dashes on `Path`.
4. The UI's shapes as nodes.
5. Icons in the atlas, once measured.

## Cost

Import is a one-time walk over the tree, inserting one node per element.
Sampling and painting cost what the same paths built by hand would. Large
static SVGs are what the plan's atlas copies of static vector content are
for ([scenery-plan.md](scenery-plan.md)).
