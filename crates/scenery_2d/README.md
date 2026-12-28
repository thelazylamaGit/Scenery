# scenery_2d

A standalone 2D world and painter, with no MotionGfx dependency. Objects live
in typed tables under a node hierarchy. `Id<K>` is a Copy, generational ID;
removing an object invalidates its ID. `set_active(id, false)` takes an object
and its subtree out of the scene, and `true` puts them back, keeping IDs, data and hierarchy, for
timeline lifetimes; inactive objects are neither painted nor updated.

Stroked kinds store colour in `stroke_color` and width in `stroke_width`.
Use `.stroke(color, width)` to set both while constructing a kind.

```rust
use kurbo::Size;
use scenery_2d::{Circle, Painter, Text, Transform, World};
use scenery_render::{DisplayList, View};
use scenery_text::TextRange;

let mut world = World::new();
let dot = world.add(Circle::new(12.0));
*world.transform_mut(dot).unwrap() = Transform::at((100.0, 0.0));
let title = world.add(Text::new("Make words move.").font_size(72.0));
let words = world[title].select(
    TextRange::find("Make words move.", "words", 0).unwrap(),
);
world[title].selection_mut(words).opacity = 0.5;
world.update();

let size = Size::new(800.0, 600.0);
let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
let mut frame = DisplayList::new();
Painter::default().paint(&world, view, &mut frame);
```

Kinds are Rectangle, Circle, Triangle, Chevron, Path, Line, Group and Text.
Line tips are styles of their line. Shared node properties are transform,
opacity and visibility; kind fields are plain data lent through `get_mut` or
indexing. Writes mark change bits. Call `update` before painting to refresh
hierarchy, inherited transforms/opacity and text layout. Use `is_changed` and
`clear_changes` to track whether consumers need another frame.

Text keeps its shaped layout in its row; the world creates its font system
only when needed, from the application's fonts (`scenery_text::fonts`).
`fonts_mut()` registers fonts for one world and sets the font of texts that
name none. Layout changes reshape;
fill, stroke and selection paint changes reuse the layout. A selection's
`fill` is an optional override. Assign `Some(color)` to set it or `None`
to resume inheritance. Overlaps multiply opacity, nest shorter selections
inside longer ones and use the last registered selection with an explicit
colour. `Text::selection_fill` returns a single colour for the whole range.
The outline is painted behind the fill.

Keep a Painter per view to reuse geometry caches. It borrows the World and
paints into any `scenery_render::Sink`. Display lists can be replayed into
the Vello, Vello CPU or wgpu backends. Scenery owns no animation clock or
timeline; the MotionGfx integration is planned separately.

The existing MotionGfx examples remain the usage reference for authoring
until they migrate. The standalone simulation example is still pending.
See [storage and text decisions](../../docs/scenery-2d.md) for measurements
and current limitations.

## Display equations

The optional `math` feature adds `math::Equation` to text storage.
Keep `Text::content` set to the initial LaTeX for selections and read
`Equation::source()` for the current edit destination. Set the equation
before registering selections. The node origin is the centre of the
typeset box. Font size scales the entire expression and fill supplies
the default colour. Ordinary paragraph settings and strokes do not apply.
Each animated edit can reference a slot in `Text::math_edits` through
`Equation::with_presentation`. Its `Presentation` supplies reflow, travel
and the two groups? transforms and opacities. Instant changes can use
`Equation::set_latex` without a presentation slot.
The painter emits glyphs, rectangles and paths through the regular sink.
See the [canvas API](../scenery_motiongfx/README.md#display-equations).
