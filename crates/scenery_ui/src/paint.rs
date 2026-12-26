//! Where nodes are in their window (compose), what each draws (its
//! recording), what changed (damage), and the frame made from them
//! (assembly).
//!
//! Each node records what it draws once, in its own space, and keeps the
//! recording until its paint or size changes; moving it changes only
//! where the recording is replayed. A frame is assembled by replaying
//! recordings in paint order. Damage is the union of the old and new
//! areas of everything that moved, changed or went.

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Point, Rect, RoundedRectRadii, Shape, Size,
    Stroke, Vec2,
};
use peniko::Color;
use scenery_render::{
    ClipShape, DisplayList, Fill, Paint, PlacedGradient, RoundedBox,
    Shadow, Sink, StrokePaint, Transformed,
};

use crate::node::NodeId;
use crate::style::{
    BackgroundClip, BoxGradient, BoxShadow, BoxStyle, Display, Edges,
};
use crate::ui::EMPTY;

/// What a node's style says about finding it, and what is in it, under
/// the pointer: copied from the style so bounds are worked out again only
/// when it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reach {
    /// It isn't there at all: `display: none`, or placed by an anchor
    /// that can't be seen.
    pub(crate) hidden: bool,
    /// What is in it shows only inside it.
    pub(crate) clips: bool,
}

impl Reach {
    pub(crate) fn of(style: &BoxStyle) -> Self {
        Self {
            hidden: style.display == Display::None,
            clips: style.clips(),
        }
    }

    /// Whether what is in it can't be found outside it.
    pub(crate) fn bounds_itself(self) -> bool {
        self.hidden || self.clips
    }
}

/// Where a node is, and what it last drew.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    /// Its border box's top-left in its [space](crate::space) before
    /// snapping, in logical pixels: what its children are placed from.
    pub(crate) origin: Point,
    /// Its border box in its space, edges snapped to device pixels.
    pub(crate) rect: Rect,
    /// The area of what it draws that may reach past its box (its text,
    /// shadows and outline), in its own space, from its last recording;
    /// zero if it has none.
    pub(crate) ink: Rect,
    /// What covers everywhere it, or anything in it, can be under the
    /// pointer, in its space: its box and theirs.
    pub(crate) hit: Rect,
    /// What covers everywhere it, or anything in it, draws, in its space.
    /// It may be larger: it grows at once, and shrinks only when the
    /// node is placed again.
    pub(crate) drawn: Rect,
    pub(crate) reach: Reach,
    /// Whether it draws anything: changes to a node that doesn't damage
    /// nothing.
    pub(crate) draws: bool,
    /// Whether what it draws depends on its size in whole pixels, as a
    /// background's does. Text goes by its own width instead.
    pub(crate) sized: bool,
    /// Whether what is in it has a space of its own.
    pub(crate) scrolls: bool,
    /// Whether it is in the top layer, and so in its window's own space
    /// and no part of what it is in here.
    pub(crate) top: bool,
    /// The space it is in, by index.
    pub(crate) space: u32,
    /// The frame it was last composed in, so a subtree is composed once
    /// a frame however many of its nodes moved; zero until it is placed.
    pub(crate) composed: u32,
    /// The frame it was last recorded in, so it records once a frame.
    pub(crate) recorded: u32,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            origin: Point::ZERO,
            rect: Rect::ZERO,
            ink: Rect::ZERO,
            hit: EMPTY,
            drawn: EMPTY,
            reach: Reach::default(),
            draws: false,
            sized: false,
            scrolls: false,
            top: false,
            space: 0,
            composed: 0,
            recorded: 0,
        }
    }
}

impl Place {
    /// What its box alone adds to its hit bounds. Content drawn past the
    /// box isn't found there, as in CSS.
    pub(crate) fn own_hit(&self) -> Rect {
        if self.reach.hidden || self.rect.is_zero_area() {
            EMPTY
        } else {
            self.rect
        }
    }

    /// What it alone adds to where its parent may draw.
    pub(crate) fn own_drawn(&self) -> Rect {
        if self.reach.hidden {
            EMPTY
        } else {
            self.area()
        }
    }

    /// Whether its box is seen: by what it draws, or by where it cuts off
    /// what is in it.
    pub(crate) fn shows(&self) -> bool {
        self.draws || self.reach.clips
    }

    /// The area it draws in its space, from its box and its ink.
    pub(crate) fn area(&self) -> Rect {
        if self.ink.is_zero_area() {
            return self.rect;
        }
        let ink = self.ink + self.rect.origin().to_vec2();
        union(self.rect, ink)
    }
}

/// Snaps `value`, in logical pixels, to the device pixel grid at
/// `scale`.
pub(crate) fn snap(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale
}

/// A box with edges at `origin` and `size` snapped at `scale`: each edge
/// is rounded on its own, so boxes that touch keep touching.
pub(crate) fn snapped_rect(
    origin: Point,
    size: Size,
    scale: f64,
) -> Rect {
    Rect::new(
        snap(origin.x, scale),
        snap(origin.y, scale),
        snap(origin.x + size.width, scale),
        snap(origin.y + size.height, scale),
    )
}

/// The union of `a` and `b`, ignoring either if it covers no area.
pub(crate) fn union(a: Rect, b: Rect) -> Rect {
    match (a.is_zero_area(), b.is_zero_area()) {
        (true, _) => b,
        (_, true) => a,
        _ => a.union(b),
    }
}

/// The parts of a window that changed since the last frame, in logical
/// pixels: what a presenter must draw again. Kept as a few rectangles,
/// merged as they overlap, so two small changes far apart don't redraw
/// everything between them.
#[derive(Clone, Debug, Default)]
pub struct Damage {
    rects: Vec<Rect>,
}

impl Damage {
    /// Beyond this many rectangles they merge into their bounds: a
    /// presenter gains little from more.
    const MOST: usize = 8;

    /// The changed areas, none overlapping another.
    #[must_use]
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The smallest rectangle around every changed area.
    #[must_use]
    pub fn bounds(&self) -> Option<Rect> {
        self.rects.iter().copied().reduce(|a, b| a.union(b))
    }

    /// Adds `rect`, merging it with any it overlaps.
    pub(crate) fn add(&mut self, rect: Rect) {
        if rect.is_zero_area() || !rect.is_finite() {
            return;
        }
        let mut rect = rect;
        // Merging can make a rectangle overlap others it didn't; repeat
        // until it overlaps none.
        while let Some(at) = self
            .rects
            .iter()
            .position(|r| !r.intersect(rect).is_zero_area())
        {
            rect = rect.union(self.rects.swap_remove(at));
        }
        self.rects.push(rect);
        if self.rects.len() > Self::MOST {
            let bounds = self.bounds().expect("not empty");
            self.rects.clear();
            self.rects.push(bounds);
        }
    }

    /// Keeps only what is inside `area`.
    pub(crate) fn clip(&mut self, area: Rect) {
        self.rects.retain_mut(|rect| {
            *rect = rect.intersect(area);
            !rect.is_zero_area()
        });
    }

    pub(crate) fn clear(&mut self) {
        self.rects.clear();
    }
}

/// Where a surface node is, for the host to paint it:
/// see [`Ui::paint`](crate::Ui::paint).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSlot {
    /// The surface node.
    pub node: NodeId,
    /// Its box in the window, in logical pixels.
    pub rect: Rect,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
}

impl SurfaceSlot {
    /// The drawing area's size, in logical pixels: a
    /// [`View`](scenery_render::View)'s `viewport`.
    #[must_use]
    pub fn viewport(&self) -> Size {
        self.rect.size()
    }

    /// From content painted as if the box were the whole target to the
    /// box's place in it: wrap the sink in a
    /// [`Transformed`] with this.
    #[must_use]
    pub fn transform(&self) -> Affine {
        Affine::translate(
            self.rect.origin().to_vec2() * self.scale_factor,
        )
    }
}

/// Records a box's shadows, background and border, in its own space
/// (`size`, at the origin). Returns the area of what is outside the box:
/// its shadows, and its outline, which isn't drawn here but
/// [over its siblings](paint_outline).
pub(crate) fn record_box(
    style: &BoxStyle,
    size: Size,
    list: &mut DisplayList,
) -> Rect {
    let outer = RoundedBox::new(size.to_rect(), style.border_radius);
    let mut ink = Rect::ZERO;
    // The first is on top, so it is drawn last.
    let shadows = style.box_shadow.as_deref().unwrap_or_default();
    for shadow in shadows.iter().rev().filter(|s| !s.inset) {
        let shadow = render_shadow(shadow);
        ink = union(ink, shadow.cast(outer).bounds());
        list.box_shadow(Affine::IDENTITY, outer, shadow);
    }
    let color = visible(style.background_color);
    let filled = match style.background_clip {
        BackgroundClip::BorderBox => outer,
        BackgroundClip::PaddingBox => clip_box(style, size),
    };
    if let Some(gradients) = &style.background_image {
        let area = clip_box(style, size).rect();
        fill_with_gradients(filled, area, gradients, color, list);
    } else if let Some(color) = color {
        fill(filled, color, list);
    }
    for shadow in shadows.iter().rev().filter(|s| s.inset) {
        list.box_shadow(
            Affine::IDENTITY,
            clip_box(style, size),
            render_shadow(shadow),
        );
    }
    if style.has_border() {
        record_border(style, outer, list);
    }
    match outline(style, size) {
        Some((shape, width)) => {
            union(ink, shape.grown(width / 2.0).rect())
        }
        None => ink,
    }
}

fn visible(color: Option<Color>) -> Option<Color> {
    color.filter(|color| color.components[3] > 0.0)
}

fn render_shadow(shadow: &BoxShadow) -> Shadow {
    let BoxShadow {
        x,
        y,
        blur,
        spread,
        color,
        inset,
    } = *shadow;
    Shadow {
        offset: Vec2::new(x, y),
        blur,
        spread,
        color,
        inset,
    }
}

fn fill(shape: RoundedBox, color: Color, list: &mut DisplayList) {
    let paint = Paint {
        fill: Some(color.into()),
        stroke: None,
    };
    list.rect(Affine::IDENTITY, shape, paint);
}

/// Fills `shape` with `gradients`, placed in `area`, over `color`, the
/// first on top.
///
/// As in CSS, `area` is a box's padding box, and `shape` goes under its
/// border too unless clipped. There, CSS starts each again, as its
/// backgrounds repeat; here its ends go on.
#[cold]
fn fill_with_gradients(
    shape: RoundedBox,
    area: Rect,
    gradients: &[BoxGradient],
    color: Option<Color>,
    list: &mut DisplayList,
) {
    let placed = gradients.iter().map(|gradient| {
        let (gradient, transform) = gradient.place(area);
        PlacedGradient::new(gradient, transform)
    });
    let mut placed: Vec<_> = placed.collect();
    if let Some(color) = color {
        PlacedGradient::lay_over(&mut placed, color);
    }
    let fill = match &*placed {
        [
            PlacedGradient {
                gradient,
                transform,
                ..
            },
        ] => Fill::Gradient {
            gradient,
            transform: *transform,
        },
        several => Fill::Gradients(several),
    };
    let paint = Paint {
        fill: Some(fill),
        stroke: None,
    };
    list.rect(Affine::IDENTITY, shape, paint);
}

/// Strokes `shape`'s edge, `width` wide, half on each side of it.
fn stroke(
    transform: Affine,
    shape: RoundedBox,
    width: f64,
    color: Color,
    sink: &mut impl Sink,
) {
    let style = Stroke::new(width);
    let stroke = StrokePaint {
        style: &style,
        color,
    };
    let paint = Paint {
        fill: None,
        stroke: Some(stroke),
    };
    sink.rect(transform, shape, paint);
}

/// How far apart a curved border's lines and its curve may be.
const TOLERANCE: f64 = 0.05;

fn record_border(
    style: &BoxStyle,
    outer: RoundedBox,
    list: &mut DisplayList,
) {
    let widths = style.border_width.sides();
    let colors = style.border_color.sides();
    let mut shown = widths
        .into_iter()
        .zip(colors)
        .filter(|(width, _)| *width > 0.0)
        .map(|(_, color)| color);
    let Some(first) = shown.next() else { return };
    if !shown.all(|color| color == first) {
        record_colored_sides(style, outer, list);
    } else if let Some(color) = visible(first) {
        record_plain_border(style, outer, color, list);
    }
}

/// Records a border whose sides aren't all one colour. Two sides meet
/// along the line from the box's corner through its padding's, as
/// browsers draw them.
fn record_colored_sides(
    style: &BoxStyle,
    outer: RoundedBox,
    list: &mut DisplayList,
) {
    // Clockwise from the top, each from one corner to the next.
    let widths = style.border_width.sides();
    let colors = style.border_color.sides().map(visible);
    let rect = outer.rect();
    let corners = [
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x1, rect.y0),
        Point::new(rect.x1, rect.y1),
        Point::new(rect.x0, rect.y1),
    ];
    let along = [
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 1.0),
        Vec2::new(-1.0, 0.0),
        Vec2::new(0.0, -1.0),
    ];
    let lengths = [rect.width(), rect.height()];
    let sharp = outer.is_sharp();
    let add_side = |at: usize, path: &mut BezPath| {
        let (before, after) =
            (widths[(at + 3) % 4], widths[(at + 1) % 4]);
        // How far in it goes, in its own widths. A corner's curve may go
        // further than one, so there it goes on until it meets the
        // others.
        let depth = if sharp {
            1.0
        } else {
            let opposite = widths[(at + 2) % 4];
            let across =
                lengths[(at + 1) % 2] / (widths[at] + opposite);
            across.min(lengths[at % 2] / (before + after))
        };
        let (start, end) = (corners[at], corners[(at + 1) % 4]);
        let inward = along[(at + 1) % 4] * widths[at];
        path.move_to(start);
        path.line_to(end);
        path.line_to(end + (inward - along[at] * after) * depth);
        path.line_to(start + (inward + along[at] * before) * depth);
        path.close_path();
    };
    let ring = (!sharp).then(|| ring(style, outer));
    for (first, color) in colors.into_iter().enumerate() {
        let same =
            |at: &usize| widths[*at] > 0.0 && colors[*at] == color;
        let Some(color) = color else { continue };
        if (0..4).find(same) != Some(first) {
            continue;
        }
        // Sides of one colour are one path, so no seam shows where they
        // meet.
        let mut part = BezPath::new();
        (0..4).filter(same).for_each(|at| add_side(at, &mut part));
        let paint = Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        if let Some(ring) = &ring {
            let shape = Arc::new(part);
            list.push_clip(Affine::IDENTITY, ClipShape::Path(&shape));
            list.outline(Affine::IDENTITY, ring.elements(), paint);
            list.pop_clip();
        } else {
            list.outline(Affine::IDENTITY, part.elements(), paint);
        }
    }
}

/// What is between a border's outer edge and its inner one.
fn ring(style: &BoxStyle, outer: RoundedBox) -> BezPath {
    let inner = clip_box(style, outer.rect().size());
    let mut ring = outer.to_path(TOLERANCE);
    // Wound the other way, to be left empty.
    ring.extend(inner.to_path(TOLERANCE).reverse_subpaths());
    ring
}

fn record_plain_border(
    style: &BoxStyle,
    outer: RoundedBox,
    color: Color,
    list: &mut DisplayList,
) {
    let Edges {
        top,
        right,
        bottom,
        left,
    } = style.border_width;
    if top == right && top == bottom && top == left {
        if top > 0.0 {
            // One stroke, along the middle of the border.
            let middle = outer.grown(-top / 2.0);
            stroke(Affine::IDENTITY, middle, top, color, list);
        }
        return;
    }
    let rect = outer.rect();
    let inner = clip_box(style, rect.size());
    if outer.is_sharp() {
        let Rect { x0, y0, x1, y1 } = rect;
        let hole = inner.rect();
        for side in [
            Rect::new(x0, y0, x1, hole.y0),
            Rect::new(hole.x1, hole.y0, x1, hole.y1),
            Rect::new(x0, hole.y1, x1, y1),
            Rect::new(x0, hole.y0, hole.x0, hole.y1),
        ] {
            if !side.is_zero_area() {
                fill(RoundedBox::sharp(side), color, list);
            }
        }
        return;
    }
    let ring = ring(style, outer);
    let paint = Paint {
        fill: Some(color.into()),
        stroke: None,
    };
    list.outline(Affine::IDENTITY, ring.elements(), paint);
}

/// The middle of the line an outline draws around a box of `size`, in
/// the box's space, and its width.
fn outline(
    style: &BoxStyle,
    size: Size,
) -> Option<(RoundedBox, f64)> {
    if !style.has_outline() {
        return None;
    }
    let width = style.outline_width;
    let border = RoundedBox::new(size.to_rect(), style.border_radius);
    let middle = border.grown(style.outline_offset + width / 2.0);
    Some((middle, width))
}

/// Draws the outline of a box at `rect` in a window drawn at `scale`.
pub(crate) fn paint_outline(
    style: &BoxStyle,
    rect: Rect,
    scale: f64,
    sink: &mut impl Sink,
) {
    let Some((shape, width)) = outline(style, rect.size()) else {
        return;
    };
    let Some(color) = visible(style.outline_color) else {
        return;
    };
    let transform = Affine::scale(scale)
        * Affine::translate(rect.origin().to_vec2());
    stroke(transform, shape, width, color, sink);
}

/// The area `overflow` keeps, in the box's own space: its
/// padding box, with corners following the border's inner edge.
pub(crate) fn clip_box(style: &BoxStyle, size: Size) -> RoundedBox {
    let Edges {
        top,
        right,
        bottom,
        left,
    } = style.border_width;
    let inner = Rect::new(
        left,
        top,
        size.width - right,
        size.height - bottom,
    );
    // The outer radii fitted first, as CSS does, then reduced by the
    // border.
    let fitted = RoundedBox::new(
        Rect::from_origin_size(Point::ZERO, size),
        style.border_radius,
    )
    .radii();
    let radii = RoundedRectRadii {
        top_left: (fitted.top_left - left.max(top)).max(0.0),
        top_right: (fitted.top_right - right.max(top)).max(0.0),
        bottom_right: (fitted.bottom_right - right.max(bottom))
            .max(0.0),
        bottom_left: (fitted.bottom_left - left.max(bottom)).max(0.0),
    };
    RoundedBox::new(inner.abs(), radii)
}

/// Replays `recording`, made in a node's own space, at `rect` in a
/// window drawn at `scale`.
pub(crate) fn replay_at(
    recording: &DisplayList,
    rect: Rect,
    scale: f64,
    sink: &mut impl Sink,
) {
    let transform = Affine::scale(scale)
        * Affine::translate(rect.origin().to_vec2());
    recording.replay(&mut Transformed::new(sink, transform));
}

/// Pushes the clip `overflow` makes for a box at `rect`.
pub(crate) fn push_clip(
    style: &BoxStyle,
    rect: Rect,
    scale: f64,
    sink: &mut impl Sink,
) {
    let transform = Affine::scale(scale)
        * Affine::translate(rect.origin().to_vec2());
    let shape = clip_box(style, rect.size());
    sink.push_clip(transform, ClipShape::RoundedBox(shape));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_merges_what_overlaps_and_keeps_what_doesnt() {
        let mut damage = Damage::default();
        damage.add(Rect::new(0.0, 0.0, 10.0, 10.0));
        damage.add(Rect::new(100.0, 0.0, 110.0, 10.0));
        assert_eq!(damage.rects().len(), 2);
        // Joins the first, and the union then reaches the second.
        damage.add(Rect::new(5.0, 0.0, 101.0, 5.0));
        assert_eq!(
            damage.rects(),
            [Rect::new(0.0, 0.0, 110.0, 10.0)]
        );
        damage.add(Rect::ZERO);
        assert_eq!(damage.rects().len(), 1);
    }

    #[test]
    fn many_far_apart_changes_become_their_bounds() {
        let mut damage = Damage::default();
        for i in 0..=Damage::MOST {
            let x = i as f64 * 20.0;
            damage.add(Rect::new(x, 0.0, x + 1.0, 1.0));
        }
        let last = Damage::MOST as f64 * 20.0 + 1.0;
        assert_eq!(damage.rects(), [Rect::new(0.0, 0.0, last, 1.0)]);
    }

    #[test]
    fn snapping_keeps_touching_edges_touching() {
        let scale = 1.5;
        let a = snapped_rect(
            Point::new(0.3, 0.0),
            Size::new(10.2, 4.0),
            scale,
        );
        let b = snapped_rect(
            Point::new(10.5, 0.0),
            Size::new(3.0, 4.0),
            scale,
        );
        assert_eq!(a.x1, b.x0);
        for edge in [a.x0, a.x1, b.x1] {
            assert_eq!((edge * scale).fract(), 0.0);
        }
    }

    #[test]
    fn a_background_clipped_to_the_padding_box_stops_at_the_border() {
        let mut style = BoxStyle {
            background_color: Some(Color::WHITE),
            border_width: Edges::all(4.0),
            border_radius: RoundedRectRadii::from_single_radius(8.0),
            ..BoxStyle::INITIAL
        };
        let size = Size::new(16.0, 16.0);
        let recorded = |style: &BoxStyle| {
            let mut list = DisplayList::default();
            record_box(style, size, &mut list);
            format!("{list:?}")
        };
        let filled = |shape| {
            let mut list = DisplayList::default();
            fill(shape, Color::WHITE, &mut list);
            format!("{list:?}")
        };
        let whole = RoundedBox::new(size.to_rect(), 8.0);
        assert_eq!(recorded(&style), filled(whole));
        style.background_clip = BackgroundClip::PaddingBox;
        let inside = Rect::new(4.0, 4.0, 12.0, 12.0);
        let dot = RoundedBox::new(inside, 4.0);
        assert_eq!(recorded(&style), filled(dot));
    }

    #[test]
    fn a_clip_follows_the_borders_inner_corners() {
        let style = BoxStyle {
            border_width: Edges::all(2.0),
            border_radius: RoundedRectRadii::from_single_radius(6.0),
            ..BoxStyle::INITIAL
        };
        let clip = clip_box(&style, Size::new(40.0, 20.0));
        assert_eq!(clip.rect(), Rect::new(2.0, 2.0, 38.0, 18.0));
        assert_eq!(clip.radii().top_left, 4.0);
        // Fitted to the outer box first, as CSS fits them: 6 px corners
        // on a box 10 px tall are 5 px.
        let clip = clip_box(&style, Size::new(40.0, 10.0));
        assert_eq!(clip.radii().top_left, 3.0);
    }
}
