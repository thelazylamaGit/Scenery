//! Where nodes are in their window (compose), what each draws (its
//! recording), what changed (damage), and the frame made from them
//! (assembly).
//!
//! Each node records what it draws once, in its own space, and keeps the
//! recording until its paint or size changes; moving it changes only
//! where the recording is replayed. A frame is assembled by replaying
//! recordings in paint order. Damage is the union of the old and new
//! areas of everything that moved, changed or went.

use kurbo::{Affine, Point, Rect, RoundedRectRadii, Size, Stroke};
use scenery_render::{
    ClipShape, DisplayList, Paint, RoundedBox, Sink, StrokePaint,
    Transformed,
};

use crate::node::NodeId;
use crate::style::{
    BoxStyle, Display, Edges, Overflow, PointerEvents,
};
use crate::ui::EMPTY;

/// What a node's style says about finding it, and what is in it, under
/// the pointer: copied from the style so bounds are worked out again only
/// when it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reach {
    /// It isn't there at all: `display: none`.
    pub(crate) hidden: bool,
    /// What is in it shows only inside it.
    pub(crate) clips: bool,
    pub(crate) pointer_events: Option<PointerEvents>,
}

impl Reach {
    pub(crate) fn of(style: &BoxStyle) -> Self {
        Self {
            hidden: style.display == Display::None,
            clips: style.overflow == Overflow::Hidden,
            pointer_events: style.pointer_events,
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
    /// Its border box's top-left in its window before snapping, in
    /// logical pixels: what its children are placed from.
    pub(crate) origin: Point,
    /// Its border box in its window, edges snapped to device pixels.
    pub(crate) rect: Rect,
    /// Its content's area, which may reach past its box, in its own
    /// space, from its last recording; zero if it has none.
    pub(crate) ink: Rect,
    /// What covers everywhere it, or anything in it, can be under the
    /// pointer: its box and theirs.
    pub(crate) hit: Rect,
    pub(crate) reach: Reach,
    /// Whether it draws anything: changes to a node that doesn't damage
    /// nothing.
    pub(crate) draws: bool,
    /// The window it is in, by index.
    pub(crate) window: u32,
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
            reach: Reach::default(),
            draws: false,
            window: 0,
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

    /// The area it draws in its window, from its box and its ink.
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
fn union(a: Rect, b: Rect) -> Rect {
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

/// The box a movie node shows its movie in, for the host to paint it:
/// see [`Ui::paint`](crate::Ui::paint).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovieSlot {
    /// The movie node.
    pub node: NodeId,
    /// Its box in the window, in logical pixels.
    pub rect: Rect,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
}

impl MovieSlot {
    /// The drawing area's size, in logical pixels: a
    /// [`View`](scenery_render::View)'s `viewport`.
    #[must_use]
    pub fn viewport(&self) -> Size {
        self.rect.size()
    }

    /// From a movie painted as if its box were the whole target to the
    /// box's place in it: wrap the sink in a
    /// [`Transformed`] with this.
    #[must_use]
    pub fn transform(&self) -> Affine {
        Affine::translate(
            self.rect.origin().to_vec2() * self.scale_factor,
        )
    }
}

/// Records a box's background and border, in its own space (`size`, at
/// the origin).
pub(crate) fn record_box(
    style: &BoxStyle,
    size: Size,
    list: &mut DisplayList,
) {
    if !style.paints() {
        return;
    }
    let outer = Rect::from_origin_size(Point::ZERO, size);
    let fitted = RoundedBox::new(outer, style.border_radius);
    if let Some(background) = style.background {
        list.rect(
            Affine::IDENTITY,
            fitted,
            Paint {
                fill: Some(background.into()),
                stroke: None,
            },
        );
    }
    let Edges {
        top,
        right,
        bottom,
        left,
    } = style.border_width;
    let width = top.max(right).max(bottom).max(left);
    let Some(color) =
        style.border_color.filter(|c| c.components[3] > 0.0)
    else {
        return;
    };
    if width <= 0.0 {
        return;
    }
    // One stroke along the middle of the border. Borders of different
    // widths per side, which CSS draws, wait for the style system.
    let stroke = Stroke::new(width);
    let middle = outer.inset(-width / 2.0);
    let radii = shrink(fitted.radii(), width / 2.0);
    list.rect(
        Affine::IDENTITY,
        RoundedBox::new(middle, radii),
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &stroke,
                color,
            }),
        },
    );
}

/// Corner radii `by` smaller, as an inner edge's are.
fn shrink(radii: RoundedRectRadii, by: f64) -> RoundedRectRadii {
    let less = |r: f64| (r - by).max(0.0);
    RoundedRectRadii {
        top_left: less(radii.top_left),
        top_right: less(radii.top_right),
        bottom_right: less(radii.bottom_right),
        bottom_left: less(radii.bottom_left),
    }
}

/// The area `overflow: hidden` keeps, in the box's own space: its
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

/// Pushes the clip `overflow: hidden` makes for a box at `rect`.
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
