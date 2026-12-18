# SVG: importing vector files as animatable objects

Status: proposed 2026-12-19; nothing is implemented. The `Svg` types and
the `load`, `parse`, `insert`, `id`, `path`, `group`, `paths` and `root`
calls below are the proposal. The handle properties and combinators they
are used with (`.end().to(..)`, `.fill().to(..)`, `.rotation()`,
`.opacity()`, `chain`, `all`, `flow`, `scene.add`, `scene.compile`) are
today's API.

An SVG file is parsed with `usvg` and inserted into the world as ordinary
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

## Why import, not draw the file whole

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

`usvg` does the hard parts of SVG: CSS and presentation attributes,
`<use>`, units, and turning basic shapes (`rect`, `circle`, `ellipse`,
`polygon`, ...) into paths. It parses but doesn't render, so it is the
only new dependency.

## The two layers

**`scenery_2d::svg`**, behind an `svg` feature, parses a file and inserts
its nodes:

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

## Decisions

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
| `fill-rule="evenodd"` | Fills are non-zero only | A fill rule on `Path` and `Paint`. Vello supports even-odd. Most icons with holes need it. |
| `stroke-dasharray` | Only `Line` dashes | Dashes on `Path`. |
| Gradient strokes | `StrokePaint` takes one colour | A gradient `Fill` for strokes. Gradient fills already work and carry their own transform. |
| `<text>` | — | Start with `usvg`'s `text` feature off. Later, convert text to paths with `fontdb`, or map it to `scenery_text`. |
| `<image>`, filters | No image item | Skipped and reported at first. Images are a separate feature. |
| Morphing one shape into another | `geometry` is an `Arc<BezPath>` | A separate design: it needs matched path elements. |

## Order

1. A fill rule on `Path`, and the `scenery_2d::svg` import. This covers
   most icons and logos.
2. The `canvas::Svg` component with lookup by `id`.
3. Dashes on `Path` and gradient strokes.

## Cost

Import is a one-time walk over the tree, inserting one node per element.
Sampling and painting cost what the same paths built by hand would. Large
static SVGs are what the plan's atlas copies of static vector content are
for ([scenery-plan.md](scenery-plan.md)).
