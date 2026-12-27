//! Scrollbars: a bar on each axis a person can scroll, floating over the
//! content at the container's padding edge, as zgui's (`zgui-paint`'s
//! `emit/scrollbar.rs`) but taking no room.
//!
//! What can be grabbed is wider than what is drawn: the thumb is a slim
//! capsule near the outer edge, and its track is clear unless styled. A
//! [`ScrollbarStyle`] can also give it an arrow at each end. None is
//! recorded: all are drawn over what is in the container as it is
//! painted, so scrolling records nothing again.

mod animation;
mod style;
pub(super) use animation::Bars;
use animation::Shown;
pub use style::{
    ScrollbarLook, ScrollbarSize, ScrollbarStyle, ScrollbarVisibility,
};

use kurbo::{PathEl, Point, Rect, RoundedRect, Vec2};
use peniko::Color;

use super::Ui;
use super::scroll::{LINES_PER_STEP, Step};
use crate::node::NodeId;
use crate::style::ScrollbarWidth;

/// The shortest a thumb is drawn, however much there is to scroll, as
/// zgui's.
const MIN_THUMB: f64 = 20.0;

/// Half how wide an arrow is, of the length of its button: a little over
/// half of that in all, so there is room around it.
const ARROW_HALF_WIDTH: f64 = 0.28;

/// How far from each corner an arrow starts to round, of half its width.
const ARROW_ROUNDING: f64 = 0.4;

/// The outline of an arrow: two for each corner, then its end.
type Arrow = [PathEl; 7];

/// An axis a bar scrolls along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Axis {
    Across,
    Down,
}

/// What a pointer is over, or presses, of `node`'s bar along `axis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Over {
    pub(super) node: NodeId,
    pub(super) axis: Axis,
    /// Which arrow, if one: the one at the end, or not.
    arrow: Option<bool>,
}

impl Over {
    pub(super) fn new(node: NodeId, axis: Axis, part: Part) -> Self {
        let arrow = match part {
            Part::Button { after } => Some(after),
            Part::Thumb(_) | Part::Track { .. } => None,
        };
        Self { node, axis, arrow }
    }
}

/// Something painted of a bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Painted<'a> {
    pub(super) shape: Shape<'a>,
    /// The area it may reach, in the container's space.
    pub(super) area: Rect,
    pub(super) color: Color,
}

/// What a [`Painted`] is, and its outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape<'a> {
    Track(Rect),
    Thumb(RoundedRect),
    /// What is behind an arrow.
    Button(Rect),
    Arrow(&'a Arrow),
}

/// What of a bar is where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bar {
    pub(super) axis: Axis,
    /// The strip it is in, in the container's space; it catches presses.
    track: Rect,
    /// How much of each end of that an arrow takes; zero for none.
    arrows: f64,
    /// Where the thumb can be grabbed: the track's breadth.
    thumb: Rect,
    /// How far the thumb's start travels, end to end.
    travel: f64,
    /// How far what is in the container scrolls along the axis.
    range: f64,
}

/// What is under a point on a bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// The thumb, this far along it.
    Thumb(f64),
    /// The track before the thumb, or after it.
    Track { after: bool },
    /// The arrow at the start, or at the end.
    Button { after: bool },
}

impl Bar {
    /// The part of the bar at `point`, in the container's space.
    pub(super) fn part(&self, point: Point) -> Option<Part> {
        if !self.track.contains(point) {
            return None;
        }
        let along = self.along(point);
        let (start, end) = self.thumb_span();
        let (first, last) = self.span();
        Some(if along < first + self.arrows {
            Part::Button { after: false }
        } else if along >= last - self.arrows {
            Part::Button { after: true }
        } else if along < start {
            Part::Track { after: false }
        } else if along >= end {
            Part::Track { after: true }
        } else {
            Part::Thumb(along - start)
        })
    }

    /// Where the thumb starts and ends along the axis.
    fn thumb_span(&self) -> (f64, f64) {
        match self.axis {
            Axis::Across => (self.thumb.x0, self.thumb.x1),
            Axis::Down => (self.thumb.y0, self.thumb.y1),
        }
    }

    /// Where the strip starts and ends along the axis.
    fn span(&self) -> (f64, f64) {
        match self.axis {
            Axis::Across => (self.track.x0, self.track.x1),
            Axis::Down => (self.track.y0, self.track.y1),
        }
    }

    /// Where the arrow at the start is, or at the end.
    fn button(&self, after: bool) -> Rect {
        let mut rect = self.track;
        match (self.axis, after) {
            (Axis::Across, false) => rect.x1 = rect.x0 + self.arrows,
            (Axis::Across, true) => rect.x0 = rect.x1 - self.arrows,
            (Axis::Down, false) => rect.y1 = rect.y0 + self.arrows,
            (Axis::Down, true) => rect.y0 = rect.y1 - self.arrows,
        }
        rect
    }

    /// The arrow drawn there: a triangle that points out of the bar, its
    /// corners rounded in its own outline, as a round stroke over it
    /// would show through where it is clear.
    fn arrow(&self, after: bool) -> Arrow {
        let center = self.button(after).center();
        let half = self.arrows * ARROW_HALF_WIDTH;
        let out = if after { half } else { -half };
        let (out, side) = match self.axis {
            Axis::Across => {
                (Vec2::new(out, 0.0), Vec2::new(0.0, half))
            }
            Axis::Down => (Vec2::new(0.0, out), Vec2::new(half, 0.0)),
        };
        // Half as deep as it is wide, about the middle.
        let base = center - out * 0.5;
        let corners = [base - side, center + out * 0.5, base + side];
        let mut path = [PathEl::ClosePath; 7];
        for (at, &corner) in corners.iter().enumerate() {
            let toward = |other: Point| {
                let way = other - corner;
                corner + way * (half * ARROW_ROUNDING / way.hypot())
            };
            let from = toward(corners[(at + 2) % 3]);
            let to = toward(corners[(at + 1) % 3]);
            path[2 * at] = if at == 0 {
                PathEl::MoveTo(from)
            } else {
                PathEl::LineTo(from)
            };
            path[2 * at + 1] = PathEl::QuadTo(corner, to);
        }
        path
    }

    /// How far along the axis `point` is.
    fn along(&self, point: Point) -> f64 {
        match self.axis {
            Axis::Across => point.x,
            Axis::Down => point.y,
        }
    }

    /// How far the container scrolls with the thumb's start at `start`
    /// along the axis.
    pub(super) fn offset_at(&self, start: f64) -> f64 {
        let from = self.span().0 + self.arrows;
        if self.travel <= 0.0 {
            return 0.0;
        }
        ((start - from) / self.travel).clamp(0.0, 1.0) * self.range
    }

    /// Where `point` puts the thumb's start, grabbed `grab` along it.
    pub(super) fn start_for(&self, point: Point, grab: f64) -> f64 {
        self.along(point) - grab
    }

    /// The outside edge stays where the margin puts it while the thumb
    /// grows toward the content. Fully grown, it is in the middle of the
    /// bar.
    fn drawn_thumb(&self, shown: &Shown) -> RoundedRect {
        let mut rect = self.thumb;
        let (gap, wide) = (shown.margin(), shown.thickness());
        match self.axis {
            Axis::Across => {
                rect.y1 -= gap;
                rect.y0 = rect.y1 - wide;
            }
            Axis::Down => {
                rect.x1 -= gap;
                rect.x0 = rect.x1 - wide;
            }
        }
        RoundedRect::from_rect(rect, shown.radius)
    }
}

/// The colour `part` of the way from `from` to `to`.
fn mix(from: Color, to: Color, part: f64) -> Color {
    if part <= 0.0 || from == to {
        from
    } else if part >= 1.0 {
        to
    } else {
        from.lerp_rect(to, part as f32)
    }
}

/// The strip along `axis` at the edge of `port`, `breadth` across.
fn strip(port: Rect, axis: Axis, breadth: f64) -> Rect {
    match axis {
        Axis::Across => Rect {
            y0: (port.y1 - breadth).max(port.y0),
            ..port
        },
        Axis::Down => Rect {
            x0: (port.x1 - breadth).max(port.x0),
            ..port
        },
    }
}

impl Ui {
    /// The bars `id` shows, in its space: across, then down. An axis has
    /// one if a person can scroll it there, there is something to
    /// scroll, and its style doesn't hide them.
    pub(super) fn scrollbars(&self, id: NodeId) -> [Option<Bar>; 2] {
        let [across, down] = self.scrolled_axes(id);
        if !(across || down) || !self.has_bars(id) {
            return [None, None];
        }
        let range = self.scroll_range(id);
        let across = across && range.x > 0.0;
        let down = down && range.y > 0.0;
        let port = self.scrollport(id);
        let offset = self.scroll_offset(id).unwrap_or_default();
        let stretch = self.drawn_stretch(id);
        let breadth =
            |axis| self.bars.breadth(id, axis).unwrap_or(0.0);
        let ScrollbarStyle { normal, hover, .. } =
            self.scrollbar_style;
        let has_arrows = normal.arrows || hover.arrows;
        let bar = |axis,
                   track: Rect,
                   shown: f64,
                   range: f64,
                   at: f64,
                   past: f64| {
            let (whole, wide) = match axis {
                Axis::Across => (track.width(), track.height()),
                Axis::Down => (track.height(), track.width()),
            };
            // Square, where they leave the thumb room.
            let arrows =
                if has_arrows && whole >= 2.0 * wide + MIN_THUMB {
                    wide
                } else {
                    0.0
                };
            let length = whole - 2.0 * arrows;
            let thumb = (length * shown / (shown + range))
                .clamp(MIN_THUMB.min(length), length);
            // Pulled past an end, it is squeezed against that end by
            // the share of the view with no content in it, as
            // macOS's are, down to about as long as it is wide.
            let left = 1.0 - past.abs() / shown.max(1.0);
            let thumb = (thumb * left).max(wide.min(thumb));
            let travel = length - thumb;
            let start =
                arrows + travel * (at / range).clamp(0.0, 1.0);
            let thumb = match axis {
                Axis::Across => Rect::new(
                    track.x0 + start,
                    track.y0,
                    track.x0 + start + thumb,
                    track.y1,
                ),
                Axis::Down => Rect::new(
                    track.x0,
                    track.y0 + start,
                    track.x1,
                    track.y0 + start + thumb,
                ),
            };
            Bar {
                axis,
                track,
                arrows,
                thumb,
                travel,
                range,
            }
        };
        [
            across.then(|| {
                let mut track =
                    strip(port, Axis::Across, breadth(Axis::Across));
                // The corner is the other's.
                if down {
                    track.x1 =
                        strip(port, Axis::Down, breadth(Axis::Down))
                            .x0;
                }
                bar(
                    Axis::Across,
                    track,
                    port.width(),
                    range.x,
                    offset.x,
                    stretch.x,
                )
            }),
            down.then(|| {
                let track =
                    strip(port, Axis::Down, breadth(Axis::Down));
                bar(
                    Axis::Down,
                    track,
                    port.height(),
                    range.y,
                    offset.y,
                    stretch.y,
                )
            }),
        ]
    }

    /// Whether the style of `id` lets a person scroll what is in it
    /// across, and down.
    fn scrolled_axes(&self, id: NodeId) -> [bool; 2] {
        let style = self.store.get(self.styles[id.slot()]);
        [
            style.overflow_x.user_scrolls(),
            style.overflow_y.user_scrolls(),
        ]
    }

    /// Whether the style of `id` lets a person scroll what is in it.
    pub(super) fn is_scrolled_by_people(&self, id: NodeId) -> bool {
        self.scrolled_axes(id).contains(&true)
    }

    /// Whether the style of `id` lets its bars show.
    fn has_bars(&self, id: NodeId) -> bool {
        self.shown_box(id.slot()).scrollbar_width
            != ScrollbarWidth::None
    }

    /// The colours of the thumb and the track of a bar of `id`. Under the
    /// pointer they are those CSS has for that, or else for all of the time.
    fn bar_colors(&self, id: NodeId, shown: &Shown) -> [Color; 2] {
        // `scrollbar-color` is inherited, and so kept with the text's style.
        let inherited = self.shown_text(id.slot());
        let ScrollbarStyle { normal, hover, .. } =
            &self.scrollbar_style;
        let [thumb, track] = shown.hover_colors;
        let part = |set: Option<Color>,
                    on_hover: Option<Color>,
                    from,
                    to| {
            mix(
                set.unwrap_or(from),
                on_hover.or(set).unwrap_or(to),
                shown.hover,
            )
        };
        [
            part(
                inherited.scrollbar_thumb_color,
                thumb,
                normal.thumb,
                hover.thumb,
            ),
            part(
                inherited.scrollbar_track_color,
                track,
                normal.track,
                hover.track,
            ),
        ]
    }

    /// Hands `draw` what `id`'s bars paint over what is in it, those
    /// below first: all of one bar, then of the other, as their strips
    /// are apart.
    pub(super) fn paint_bars(
        &self,
        id: NodeId,
        mut draw: impl FnMut(Painted<'_>),
    ) {
        // Most that scrolls shows none, as a text field.
        if !self.bars.any_visible(id) {
            return;
        }
        let mut draw = |shape: Shape<'_>, area, color: Color| {
            if color.components[3] > 0.0 {
                draw(Painted { shape, area, color });
            }
        };
        for bar in self.scrollbars(id).into_iter().flatten() {
            let Some(shown) =
                self.bars.shown(id, bar.axis).filter(|s| s.visible)
            else {
                continue;
            };
            let area = bar.track;
            let opacity = shown.opacity as f32;
            let [thumb, track] = self
                .bar_colors(id, shown)
                .map(|color| color.multiply_alpha(opacity));
            draw(Shape::Track(area), area, track);
            draw(Shape::Thumb(bar.drawn_thumb(shown)), area, thumb);
            if bar.arrows <= 0.0 {
                continue;
            }
            let ScrollbarStyle { normal, hover, .. } =
                &self.scrollbar_style;
            let [from, to] = [normal, hover]
                .map(|look| f64::from(u8::from(look.arrows)));
            let shows = from + (to - from) * shown.hover;
            let color = thumb.multiply_alpha(shows as f32);
            for after in [false, true] {
                let area = bar.button(after);
                let behind = shown.behind_arrows[usize::from(after)];
                let back = color.multiply_alpha(behind);
                draw(Shape::Button(area), area, back);
                draw(Shape::Arrow(&bar.arrow(after)), area, color);
            }
        }
    }

    /// Damages the strips `id`'s bars are in. One with nothing left to
    /// scroll is still there until its owner is refreshed.
    pub(super) fn damage_scrollbars(&mut self, id: NodeId) {
        let breadth = |axis| self.bars.breadth(id, axis);
        self.damage_strips(
            id,
            breadth(Axis::Across),
            breadth(Axis::Down),
        );
    }

    fn damage_bar_change(
        &mut self,
        id: NodeId,
        axis: Axis,
        old: Option<f64>,
        new: Option<f64>,
    ) {
        let width =
            old.unwrap_or_default().max(new.unwrap_or_default());
        match axis {
            Axis::Across => self.damage_strips(id, Some(width), None),
            Axis::Down => {
                // Only a change to the corner can move the other thumb.
                let bottom = self
                    .bars
                    .breadth(id, Axis::Across)
                    .filter(|_| old != new);
                self.damage_strips(id, bottom, Some(width));
            }
        }
    }

    /// Where `id`'s bar along `axis` draws, were it wholly there: only
    /// its thumb, unless something behind that has a colour.
    fn bar_area(&self, id: NodeId, axis: Axis) -> Option<Rect> {
        let bar = self.scrollbars(id)[axis as usize]?;
        let shown = self.bars.shown(id, axis)?;
        let thumb = bar.drawn_thumb(shown).rect();
        let [_, track] = self.bar_colors(id, shown);
        Some(if bar.arrows > 0.0 || track.components[3] > 0.0 {
            thumb.union(bar.track)
        } else {
            thumb
        })
    }

    /// Damages where `id`'s bar along `axis` draws now and where it did
    /// (`before`, unless that is the same), once how it looks changed,
    /// but not where it is. It was `breadth` thick then.
    fn damage_bar_look(
        &mut self,
        id: NodeId,
        axis: Axis,
        before: Option<Rect>,
        breadth: Option<f64>,
    ) {
        let now = self.bars.breadth(id, axis);
        if breadth != now {
            // The other bar makes room for this one.
            return self.damage_bar_change(id, axis, breadth, now);
        }
        let Some(after) = self.bar_area(id, axis) else {
            return self.damage_bar_change(id, axis, breadth, now);
        };
        let before = before.unwrap_or(after);
        let space = self.places[id.slot()].space;
        let port = self.scrollport(id);
        self.damage_in(space, before.union(after).intersect(port));
    }

    fn damage_strips(
        &mut self,
        id: NodeId,
        bottom: Option<f64>,
        right: Option<f64>,
    ) {
        let port = self.scrollport(id);
        let space = self.places[id.slot()].space;
        if let Some(width) = bottom {
            self.damage_in(space, strip(port, Axis::Across, width));
        }
        if let Some(width) = right {
            self.damage_in(space, strip(port, Axis::Down, width));
        }
    }

    /// The bar of a container `id` is in, or is, under `point` in
    /// `window`, and what of it.
    pub(super) fn bar_at(
        &self,
        under: Option<NodeId>,
        point: Point,
    ) -> Option<(NodeId, Bar, Part)> {
        let mut at = under;
        while let Some(id) = at {
            at = self.outer(id);
            let [across, down] = self.scrolled_axes(id);
            if !(across || down) {
                continue;
            }
            let place = &self.places[id.slot()];
            let inside = point - self.spaces.to_window(place.space);
            let port = self.scrollport(id);
            // Most moves are over content. Only build the thumb geometry
            // when the pointer is close enough to reach a grab strip.
            // What is hidden is passed through, as a hidden node is.
            let near = |axis, distance: f64| {
                self.bars.shown(id, axis).is_some_and(|s| {
                    s.visible && distance <= s.breadth()
                })
            };
            if !port.contains(inside)
                || !(down && near(Axis::Down, port.x1 - inside.x)
                    || across
                        && near(Axis::Across, port.y1 - inside.y))
            {
                continue;
            }
            for bar in self.scrollbars(id).into_iter().flatten() {
                let shows = self.bars.shown(id, bar.axis);
                if shows.is_some_and(|s| s.visible)
                    && let Some(part) = bar.part(inside)
                {
                    return Some((id, bar, part));
                }
            }
        }
        None
    }

    /// A press on `part` of `id`'s bar along `axis`: a page toward the
    /// press on the track, and an arrow key's step on an arrow. The thumb
    /// waits to be dragged.
    pub(super) fn press_bar(
        &mut self,
        id: NodeId,
        axis: Axis,
        part: Part,
    ) {
        let along = |after: bool| {
            let by = if after { 1.0 } else { -1.0 };
            match axis {
                Axis::Across => Vec2::new(by, 0.0),
                Axis::Down => Vec2::new(0.0, by),
            }
        };
        let step = match part {
            Part::Thumb(_) => return,
            Part::Track { after } => Step::Pages(along(after)),
            Part::Button { after } => {
                Step::Lines(along(after) * LINES_PER_STEP)
            }
        };
        self.scroll_alone(id, step);
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Size;
    use peniko::Color;
    use std::time::Duration;

    use super::*;
    use crate::harness::Harness;
    use crate::style::{Overflow, Position, Styled, pct, px};
    use crate::{ParentBuilder, div};

    /// A rounded rectangle painted of a bar.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Drawn {
        area: Rect,
        shape: RoundedRect,
        color: Color,
    }

    /// What is painted of the bars across and down, but for arrows.
    #[derive(Default)]
    struct Shapes {
        tracks: [Option<Drawn>; 2],
        thumbs: [Option<Drawn>; 2],
    }

    fn drawn(h: &Harness, id: NodeId) -> Shapes {
        let mut shapes = Shapes::default();
        h.ui().paint_bars(id, |Painted { shape, area, color }| {
            let (of, shape) = match shape {
                Shape::Track(shape) => {
                    (&mut shapes.tracks, shape.to_rounded_rect(0.0))
                }
                Shape::Thumb(shape) => (&mut shapes.thumbs, shape),
                Shape::Button(_) | Shape::Arrow(_) => return,
            };
            // The one across is wider than it is tall.
            let down = usize::from(area.height() > area.width());
            of[down] = Some(Drawn { area, shape, color });
        });
        shapes
    }

    /// Ten 20 px rows in a 40 by 50 box at (10, 30) that scrolls.
    fn list(h: &mut Harness) -> NodeId {
        let row = |_| div().height(px(20.0)).background(Color::BLACK);
        let list = h.mount(
            div()
                .position(Position::Absolute)
                .left(px(10.0))
                .top(px(30.0))
                .width(px(40.0))
                .height(px(50.0))
                .overflow(Overflow::Auto)
                .child((0..10).map(row)),
        );
        h.frame();
        list
    }

    mod css {
        crate::css!(
            ".large {
                --scrollbar-thumb-width: 16px;
                --scrollbar-thumb-width-hover: 16px;
                --scrollbar-margin: 5px;
            }
            .thick { --scrollbar-thumb-width: 13px; }
            .slim {
                --scrollbar-thumb-width: 3px;
                --scrollbar-thumb-width-hover: 9px;
                --scrollbar-radius: 1px;
                scrollbar-color: #ff0000 #000000;
            }"
        );
    }

    /// The default, but that bars always show.
    fn always() -> ScrollbarStyle {
        ScrollbarStyle {
            visibility: ScrollbarVisibility::Always,
            ..ScrollbarStyle::default()
        }
    }

    /// Bars with a white track and arrows under the pointer.
    fn with_arrows() -> ScrollbarStyle {
        let style = always();
        ScrollbarStyle {
            hover: ScrollbarLook {
                thumb: Color::BLACK,
                track: Color::WHITE,
                arrows: true,
            },
            ..style
        }
    }

    #[test]
    fn variables_follow_the_owner_and_hover_ends_on_leave() {
        mod vars {
            crate::css!(
                ".panel { --handle: 3px; }
                .large { --handle: 1em; }
                .big { font-size: 9px; }
                .small { font-size: 7px; }
                .list {
                    --scrollbar-thumb-width: var(--handle);
                    --scrollbar-thumb-width-hover: 10px;
                }"
            );
        }
        let mut h = Harness::new();
        let root = h.root();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        let width = |h: &Harness| {
            drawn(h, id).thumbs[1].unwrap().shape.rect().width()
        };
        for (class, wide) in [
            (vars::list, 6.0),
            (vars::panel, 3.0),
            (vars::big, 3.0),
            (vars::large, 9.0),
            (vars::small, 7.0),
        ] {
            let of = if class == vars::list { id } else { root };
            h.ui_mut().set_class(of, class, true);
            h.settle();
            assert_eq!(width(&h), wide, "{class:?}");
        }
        h.move_to((44.0, 35.0));
        h.settle();
        assert_eq!(width(&h), 10.0);
        h.move_to((-1.0, -1.0));
        h.settle();
        assert_eq!(width(&h), 7.0);
    }

    #[test]
    fn a_thumb_set_without_a_hover_width_grows_as_much() {
        mod vars {
            crate::css!(".wide { --scrollbar-thumb-width: 20px; }");
        }
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        let widths = |h: &mut Harness| {
            [(20.0, 35.0), (44.0, 35.0)].map(|at| {
                h.move_to(at);
                h.settle();
                drawn(h, id).thumbs[1].unwrap().shape.rect().width()
            })
        };
        let [still, hovered] = widths(&mut h);
        h.ui_mut().set_class(id, vars::wide, true);
        assert_eq!(widths(&mut h), [20.0, 20.0 + hovered - still]);
    }

    #[test]
    fn partial_redraw_matches_full_frames_during_reversals() {
        use crate::ui::scroll::tests::{SIZE, drawn, redraw};
        use scenery_render_vello_cpu::Renderer;

        let mut h = Harness::new();
        let window = h.window();
        let id = list(&mut h);
        let mut renderer = Renderer::new(SIZE.0, SIZE.1);
        let mut kept = drawn(h.ui(), window, &mut renderer);
        for frame in 0..160 {
            match frame {
                0 | 60 | 100 => {
                    h.ui_mut().scroll_to(
                        id,
                        Vec2::new(
                            0.0,
                            if frame == 60 { 0.0 } else { 10.0 },
                        ),
                    );
                }
                56 | 110 => {
                    h.move_to((44.0, 35.0));
                }
                62 | 122 => {
                    h.move_to((20.0, 35.0));
                }
                16 | 34 => {
                    h.ui_mut().set_class(id, css::large, frame == 16);
                }
                65 => {
                    h.ui_mut().set_class(id, css::slim, true);
                }
                75 => {
                    h.ui_mut().set_class(id, css::slim, false);
                }
                115 => {
                    h.ui_mut().set_scrollbar_style(with_arrows());
                }
                135 => {
                    h.ui_mut().set_scrollbar_style(
                        ScrollbarStyle::default(),
                    );
                }
                _ => {}
            }
            h.wait(Duration::from_millis(16));
            redraw(h.ui(), window, &mut renderer, &mut kept);
            let whole = drawn(h.ui(), window, &mut renderer);
            assert!(
                kept == whole,
                "partial redraw differs at frame {frame}"
            );
        }
    }

    #[test]
    fn scroll_during_hover_reveals_without_waiting() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.settle();
        h.move_to((44.0, 35.0));
        h.frame();
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 30.0));
        h.frame();
        h.wait(Duration::from_millis(16));
        assert!(
            drawn(&h, id).thumbs[1].is_some(),
            "scroll was delayed"
        );
    }

    #[test]
    fn hovering_the_window_edge_never_reveals_a_hidden_bar() {
        use ui_events::pointer::PointerEvent;
        let mut h = Harness::new();
        let id = list(&mut h);
        let ms = Duration::from_millis;
        h.move_to((20.0, 35.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        h.wait(ms(100));
        assert!(drawn(&h, id).thumbs[1].is_some());
        h.settle();
        let mouse = h.ui().input.pointers[0].info;
        for point in [(48.0, 35.0), (49.0, 75.0)] {
            h.move_to(point);
            h.frame();
            h.wait(ms(16));
            assert!(drawn(&h, id).thumbs[1].is_none());
            h.input(PointerEvent::Leave(mouse));
            h.frame();
            h.wait(ms(100));
            h.input(PointerEvent::Enter(mouse));
            h.move_to(point);
            h.frame();
            h.wait(ms(85));
            assert!(drawn(&h, id).thumbs[1].is_none());
            h.settle();
            assert!(drawn(&h, id).thumbs[1].is_none());
        }
    }

    #[test]
    fn a_thumb_grows_from_the_edge_to_the_middle_of_its_bar() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut()
            .mount(id, div().width(px(100.0)).height(px(20.0)))
            .unwrap();
        h.ui_mut().set_scrollbar_style(always());
        for class in [css::slim, css::thick] {
            h.ui_mut().set_class(id, class, true);
            // Over the one across, then the one down.
            for (at, down) in
                [((15.0, 76.0), false), ((46.0, 35.0), true)]
            {
                let shows = |h: &Harness| {
                    let bar = drawn(h, id).thumbs[usize::from(down)];
                    let Drawn { area, shape, .. } = bar.unwrap();
                    let thumb = shape.rect();
                    if down {
                        (thumb.x0, thumb.x1, area.center().x)
                    } else {
                        (thumb.y0, thumb.y1, area.center().y)
                    }
                };
                h.move_to((-1.0, -1.0));
                h.settle();
                let (still, edge, _) = shows(&h);
                h.move_to(at);
                h.frame();
                h.wait(Duration::from_millis(75));
                let (growing, now, _) = shows(&h);
                assert!(growing < still);
                assert_eq!(now, edge);
                h.settle();
                let (start, end, middle) = shows(&h);
                assert!(start < growing);
                assert_eq!(end, edge);
                assert_eq!((start + end) / 2.0, middle);
            }
        }
    }

    /// How much of `id`'s vertical thumb shows, of what shows of it at
    /// most.
    fn alpha(h: &Harness, id: NodeId) -> f32 {
        let thumb = drawn(h, id).thumbs[1];
        thumb.map_or(0.0, |s| s.color.components[3]) * 255.0 / 150.0
    }

    #[test]
    fn a_theme_sets_the_colours_under_the_pointer() {
        mod themes {
            crate::css!(
                ".dark { --ink: #ffffff; --back: #000000; }
                .light { --ink: #000000; --back: #ffffff; }
                .list {
                    scrollbar-color: #ff0000 transparent;
                    --scrollbar-thumb-color-hover: var(--ink);
                    --scrollbar-track-color-hover: var(--back);
                }"
            );
        }
        let mut h = Harness::new();
        let (root, window) = (h.root(), h.window());
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        h.ui_mut().set_class(root, themes::dark, true);
        h.settle();
        let colors = |h: &Harness| {
            let shapes = drawn(h, id);
            [shapes.thumbs, shapes.tracks]
                .map(|[_, down]| down.map(|part| part.color))
        };
        let red = Color::from_rgb8(255, 0, 0);
        h.move_to((44.0, 35.0));
        h.ui_mut().set_class(id, themes::list, true);
        h.settle();
        let (white, black) = (Some(Color::WHITE), Some(Color::BLACK));
        assert_eq!(colors(&h), [white, black]);
        // The theme changes while it is hovered, and is drawn again.
        h.ui_mut().set_class(root, themes::light, true);
        h.frame();
        assert_eq!(colors(&h), [black, white]);
        let strip = bars(&h, id)[1].unwrap().track;
        let damage = h.ui().damage(window).bounds().unwrap();
        assert_eq!(damage.intersect(strip), strip);
        h.move_to((20.0, 35.0));
        h.settle();
        assert_eq!(colors(&h), [Some(red), None]);
    }

    #[test]
    fn a_hidden_bar_lets_the_pointer_through() {
        let mut h = Harness::new();
        let id = list(&mut h);
        assert_eq!(h.ui().next_frame(), None);
        for point in [(44.0, 35.0), (44.0, 75.0)] {
            h.move_to(point);
            h.settle();
            assert_eq!(alpha(&h, id), 0.0);
            h.press();
            h.release();
            h.settle();
            assert_eq!(h.ui().scroll_offset(id), Some(Vec2::ZERO));
            assert_eq!(alpha(&h, id), 0.0);
        }
        assert_eq!(h.ui().next_frame(), None);
    }

    /// Its bar goes when all of it fits, and has to come back.
    #[test]
    fn a_box_resized_with_the_window_gets_its_bar_back() {
        for tall_first in [false, true] {
            let mut h = Harness::new();
            let id = h.mount(
                div()
                    .width(px(40.0))
                    .height(pct(100.0))
                    .overflow(Overflow::Auto)
                    .child(div().height(px(200.0))),
            );
            let mut resize = |height| {
                h.resize(Size::new(100.0, height));
                h.frame();
                h.ui_mut()
                    .scroll_to(id, Vec2::new(0.0, height / 5.0));
                h.settle();
                h.ui_mut().scroll_to(id, Vec2::ZERO);
                h.frame();
                h.wait(Duration::from_millis(100));
                alpha(&h, id)
            };
            if !tall_first {
                assert_eq!(resize(50.0), 1.0);
            }
            assert_eq!(resize(300.0), 0.0, "all of it fits");
            assert_eq!(resize(50.0), 1.0, "{tall_first}");
        }
    }

    #[test]
    fn a_box_pushed_as_its_content_outgrows_it_gets_a_bar() {
        let mut h = Harness::new();
        let above = h.mount(div().height(px(10.0)));
        let id = h.mount(
            div()
                .width(px(40.0))
                .height(px(50.0))
                .overflow(Overflow::Auto)
                .child(div().height(px(20.0))),
        );
        h.settle();
        assert!(h.ui().bars.is_empty());
        let inside = h.ui().children(id).next().unwrap();
        for (node, height) in [(above, 30.0), (inside, 200.0)] {
            h.ui_mut().set_style(node, |s| s.height(px(height)));
        }
        h.frame();
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        h.wait(Duration::from_millis(100));
        assert_eq!(alpha(&h, id), 1.0);
    }

    #[test]
    fn scrolling_reveals_the_bar_until_it_is_idle() {
        let mut h = Harness::new();
        let id = list(&mut h);
        let ms = Duration::from_millis;
        h.move_to((20.0, 35.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        h.wait(ms(50));
        let rising = alpha(&h, id);
        assert!(rising > 0.0 && rising < 1.0, "{rising}");
        h.wait(ms(50));
        assert_eq!(alpha(&h, id), 1.0);
        // It sleeps until it starts to fade.
        assert_eq!(h.ui().next_frame(), Some(h.now() + ms(700)));
        h.wait(ms(699));
        assert_eq!(alpha(&h, id), 1.0);
        h.wait(ms(1));
        h.wait(ms(100));
        let fading = alpha(&h, id);
        assert!(fading > 0.0 && fading < 1.0, "{fading}");
        h.wait(ms(150));
        assert_eq!(alpha(&h, id), 0.0);
        assert_eq!(h.ui().next_frame(), None);

        // As long as the variable says, here from further out.
        mod rules {
            crate::css!(".brief { --scrollbar-idle: 200ms; }");
        }
        let root = h.root();
        h.ui_mut().set_class(root, rules::brief, true);
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 20.0));
        h.frame();
        h.wait(ms(100));
        assert_eq!(h.ui().next_frame(), Some(h.now() + ms(100)));
    }

    #[test]
    fn hover_turns_a_fade_from_where_it_is() {
        let mut h = Harness::new();
        let id = list(&mut h);
        let ms = Duration::from_millis;
        h.move_to((20.0, 35.0));
        // Caught at any point of the fade, and left at any point of the
        // way back, it doesn't jump, and shows wholly before it goes.
        for caught in [16, 60, 125, 200, 240] {
            for left in [16, 50, 90, 200] {
                h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
                h.frame();
                h.wait(ms(100));
                h.ui_mut().scroll_to(id, Vec2::ZERO);
                h.frame();
                h.wait(ms(800));
                h.wait(ms(caught));
                let before = alpha(&h, id);
                assert!(before > 0.0 && before < 1.0, "{caught}");
                h.move_to((44.0, 35.0));
                h.frame();
                assert_eq!(alpha(&h, id), before);
                h.wait(ms(left));
                let back = alpha(&h, id);
                assert!(back > before, "{caught}, {left}");
                h.move_to((20.0, 35.0));
                h.frame();
                assert_eq!(alpha(&h, id), back);
                h.wait(ms(100));
                assert_eq!(alpha(&h, id), 1.0);
                h.settle();
                assert_eq!(alpha(&h, id), 0.0);
            }
        }
    }

    #[test]
    fn a_bar_stays_while_it_is_hovered_or_held() {
        let mut h = Harness::new();
        let id = list(&mut h);
        let ms = Duration::from_millis;
        // It appears under a still pointer, which then hovers it.
        h.move_to((44.0, 35.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 5.0));
        h.frame();
        h.settle();
        h.wait(ms(3000));
        assert_eq!(alpha(&h, id), 1.0);
        // Held off it, without moving.
        h.press();
        h.move_to((0.0, 35.0));
        h.settle();
        h.wait(ms(3000));
        assert_eq!(alpha(&h, id), 1.0);
        // Let go of, it waits as it does after scrolling.
        h.release();
        h.frame();
        h.wait(ms(799));
        assert_eq!(alpha(&h, id), 1.0);
        h.settle();
        assert_eq!(alpha(&h, id), 0.0);
        // And as the pointer leaves it.
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        h.move_to((44.0, 35.0));
        h.settle();
        h.wait(ms(3000));
        h.move_to((20.0, 35.0));
        h.frame();
        h.wait(ms(799));
        assert_eq!(alpha(&h, id), 1.0);
        h.settle();
        assert_eq!(alpha(&h, id), 0.0);
    }

    #[test]
    fn a_hidden_box_has_no_bar() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        h.settle();
        assert_eq!(alpha(&h, id), 1.0);
        h.ui_mut().set_style(id, |s| {
            s.visibility(crate::style::Visibility::Hidden)
        });
        h.settle();
        assert_eq!(alpha(&h, id), 0.0);
    }

    /// Each arrow's area, background and colour.
    fn arrows(h: &Harness, id: NodeId) -> Vec<(Rect, Color, Color)> {
        let mut back = Color::TRANSPARENT;
        let mut arrows = Vec::new();
        h.ui().paint_bars(id, |Painted { shape, area, color }| {
            match shape {
                Shape::Button(_) => back = color,
                Shape::Arrow(_) => {
                    let back = std::mem::replace(
                        &mut back,
                        Color::TRANSPARENT,
                    );
                    arrows.push((area, back, color));
                }
                _ => {}
            }
        });
        arrows
    }

    /// The list, 100 tall, with arrows.
    fn panel(h: &mut Harness) -> NodeId {
        let id = list(h);
        h.ui_mut().set_style(id, |s| s.height(px(100.0)));
        h.ui_mut().set_scrollbar_style(with_arrows());
        h.settle();
        id
    }

    #[test]
    fn hovering_the_bar_shows_its_track_and_arrows() {
        let mut h = Harness::new();
        let id = panel(&mut h);
        let track = |h: &Harness| drawn(h, id).tracks[1];
        assert_eq!((arrows(&h, id).len(), track(&h)), (0, None));
        // On the thumb, which is none of them.
        h.move_to((44.0, 50.0));
        h.frame();
        h.wait(Duration::from_millis(75));
        let [(top, ..), (bottom, ..)] = arrows(&h, id)[..] else {
            panic!("two arrows");
        };
        assert_eq!(top, Rect::new(36.0, 30.0, 50.0, 44.0));
        assert_eq!(bottom, Rect::new(36.0, 116.0, 50.0, 130.0));
        let part = arrows(&h, id)[0].2.components[3];
        assert!(part > 0.0 && part < 1.0, "it fades: {part}");
        h.settle();
        let Drawn { area, color, .. } = track(&h).unwrap();
        assert_eq!(area, Rect::new(36.0, 30.0, 50.0, 130.0));
        assert_eq!(color, Color::WHITE);

        // Only the arrow under the pointer has something behind it.
        h.move_to((44.0, 125.0));
        h.settle();
        let behind = |h: &Harness| {
            let [start, end] = arrows(h, id)[..] else {
                panic!("two arrows");
            };
            assert_eq!(
                (start.2, end.2),
                (Color::BLACK, Color::BLACK)
            );
            assert_eq!(start.1.components[3], 0.0);
            end.1.components[3]
        };
        let hovered = behind(&h);
        assert!(hovered > 0.0);
        h.press();
        h.frame();
        assert!(behind(&h) > hovered, "pressed");
        h.release();
        h.move_to((20.0, 35.0));
        h.settle();
        assert_eq!((arrows(&h, id).len(), track(&h)), (0, None));
    }

    #[test]
    fn a_thumb_moves_between_the_arrows() {
        let mut h = Harness::new();
        let id = panel(&mut h);
        // Half of the 72 between them.
        let span = |h: &Harness| bars(h, id)[1].unwrap().thumb_span();
        assert_eq!(span(&h), (44.0, 80.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 100.0));
        h.frame();
        assert_eq!(span(&h), (80.0, 116.0));
        h.move_to((44.0, 90.0));
        h.press();
        h.move_to((44.0, 72.0));
        h.frame();
        assert_eq!(
            h.ui().scroll_offset(id),
            Some(Vec2::new(0.0, 50.0))
        );
        h.release();
        // Too short for them, it does without.
        h.ui_mut().set_style(id, |s| s.height(px(40.0)));
        h.frame();
        assert_eq!(bars(&h, id)[1].unwrap().arrows, 0.0);
    }

    #[test]
    fn an_arrow_scrolls_a_step_and_again_while_held() {
        let mut h = Harness::new();
        let id = panel(&mut h);
        h.ui_mut().set_style(id, |s| {
            s.font_size(px(4.0)).height(px(100.0))
        });
        h.frame();
        let text = h.ui().text_style(id).unwrap();
        let step = text.font_size * text.line_height * LINES_PER_STEP;
        let at = |h: &Harness| h.ui().scroll_offset(id).unwrap().y;
        let ms = Duration::from_millis;
        h.move_to((44.0, 125.0));
        h.settle();
        h.press();
        h.frame();
        h.wait(ms(390));
        assert!((at(&h) - step).abs() < 1e-9, "{}", at(&h));
        assert_eq!(h.ui().next_frame(), Some(h.now() + ms(10)));
        h.wait(ms(10));
        h.wait(ms(100));
        // Off the arrow it waits.
        h.move_to((20.0, 35.0));
        h.settle();
        assert!((at(&h) - 3.0 * step).abs() < 1e-9, "{}", at(&h));
        h.release();
        h.settle();
        h.move_to((44.0, 32.0));
        h.settle();
        h.press();
        h.release();
        h.settle();
        assert!((at(&h) - 2.0 * step).abs() < 1e-9, "{}", at(&h));
        assert_eq!(h.ui().next_frame(), None);
    }

    #[test]
    fn an_arrow_taken_away_while_held_scrolls_no_more() {
        let mut h = Harness::new();
        let id = panel(&mut h);
        h.move_to((44.0, 125.0));
        h.settle();
        h.press();
        h.frame();
        h.wait(Duration::from_millis(300));
        let at = h.ui().scroll_offset(id);
        assert_ne!(at, Some(Vec2::ZERO), "the press scrolled");
        h.ui_mut().set_scrollbar_style(always());
        h.settle();
        h.wait(Duration::from_secs(1));
        assert_eq!(h.ui().scroll_offset(id), at);
    }

    #[test]
    fn an_arrow_touched_scrolls_until_the_finger_slides_off() {
        use ui_events::pointer::{
            PointerButtonEvent, PointerEvent, PointerId, PointerInfo,
            PointerState, PointerType, PointerUpdate,
        };
        let mut h = Harness::new();
        let id = panel(&mut h);
        h.ui_mut().set_style(id, |s| {
            s.font_size(px(4.0)).height(px(100.0))
        });
        h.frame();
        let pointer = PointerInfo {
            pointer_id: PointerId::new(1),
            persistent_device_id: None,
            pointer_type: PointerType::Touch,
        };
        let state = |x, y| {
            let mut state = PointerState::default();
            (state.position.x, state.position.y) = (x, y);
            state
        };
        let at = |h: &Harness| h.ui().scroll_offset(id).unwrap().y;
        h.input(PointerEvent::Down(PointerButtonEvent {
            button: None,
            pointer,
            state: state(44.0, 125.0),
        }));
        h.frame();
        h.wait(Duration::from_millis(390));
        let once = at(&h);
        h.wait(Duration::from_millis(10));
        // A glide counts from the first frame after it is asked for.
        h.frame();
        h.wait(Duration::from_millis(90));
        assert!(at(&h) > once, "held, it scrolls again");
        h.input(PointerEvent::Move(PointerUpdate {
            pointer,
            current: state(20.0, 35.0),
            coalesced: Vec::new(),
            predicted: Vec::new(),
        }));
        h.settle();
        let off = at(&h);
        h.wait(Duration::from_secs(1));
        assert_eq!(at(&h), off);
    }

    #[test]
    fn a_hovered_bar_widens_alone_and_goes_with_its_box() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut()
            .mount(id, div().width(px(100.0)).height(px(20.0)))
            .unwrap();
        h.ui_mut().set_scrollbar_style(always());
        h.ui_mut().set_class(id, css::slim, true);
        h.settle();
        let widths = |h: &Harness| {
            let [across, down] = drawn(h, id).thumbs;
            (
                across.unwrap().shape.rect().height(),
                down.unwrap().shape.rect().width(),
            )
        };
        assert_eq!(widths(&h), (3.0, 3.0));
        h.move_to((44.0, 35.0));
        h.frame();
        h.wait(Duration::from_millis(75));
        let (across, down) = widths(&h);
        assert_eq!(across, 3.0);
        assert!(down > 3.0 && down < 9.0, "{down}");
        #[cfg(feature = "devtools")]
        {
            h.ui_mut().report_frames(true);
            h.frame();
            let did =
                h.ui().frame_report().expect("it was asked for");
            assert!(did.did_nothing_again());
        }
        h.settle();
        assert_eq!(widths(&h), (3.0, 9.0));
        h.ui_mut().remove(id).unwrap();
        h.frame();
        assert!(h.ui().bars.is_empty());
        assert_eq!(h.ui().next_frame(), None);
    }

    #[test]
    fn reduced_motion_changes_bars_at_once() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_reduced_motion(true);
        h.frame();
        assert_eq!(h.ui().next_frame(), None);
        h.move_to((44.0, 35.0));
        h.frame();
        assert_eq!(h.ui().next_frame(), None);
        assert!(drawn(&h, id).thumbs[1].is_none());
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        assert_eq!(
            drawn(&h, id).thumbs[1].unwrap().shape.rect().width(),
            8.0
        );
        h.move_to((20.0, 35.0));
        h.settle();
        assert!(drawn(&h, id).thumbs[1].is_none());
    }

    #[test]
    fn a_skip_holds_for_a_bar_for_one_frame() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        h.settle();
        let width = |h: &Harness| {
            drawn(h, id).thumbs[1].unwrap().shape.rect().width()
        };
        let still = width(&h);
        h.move_to((44.0, 35.0));
        h.frame();
        assert_eq!(width(&h), still, "it starts from there");
        // Back while that is on its way, all at once.
        h.wait(Duration::from_millis(75));
        assert!(width(&h) > still);
        h.move_to((20.0, 35.0));
        h.ui_mut().skip_transitions();
        h.frame();
        assert_eq!(width(&h), still);
        assert_eq!(h.ui().next_frame(), None);
        // For that frame only.
        h.move_to((44.0, 35.0));
        h.frame();
        assert_eq!(width(&h), still);
    }

    fn bars(h: &Harness, id: NodeId) -> [Option<Bar>; 2] {
        h.ui().scrollbars(id)
    }

    #[test]
    fn a_bar_shows_how_much_is_in_view_and_where() {
        let mut h = Harness::new();
        let id = list(&mut h);
        let [across, down] = bars(&h, id);
        assert_eq!(across, None, "nothing to scroll across");
        let down = down.unwrap();
        assert_eq!(down.track, Rect::new(36.0, 30.0, 50.0, 80.0));
        // A quarter shows, but a thumb is never shorter than 20.
        assert_eq!(down.thumb, Rect::new(36.0, 30.0, 50.0, 50.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 150.0));
        h.frame();
        let down = bars(&h, id)[1].unwrap();
        assert_eq!(down.thumb, Rect::new(36.0, 60.0, 50.0, 80.0));

        // Half shows: the thumb is half the track.
        h.ui_mut().set_style(id, |s| s.height(px(100.0)));
        h.frame();
        let down = bars(&h, id)[1].unwrap();
        assert_eq!(down.thumb, Rect::new(36.0, 80.0, 50.0, 130.0));
    }

    #[test]
    fn a_thumb_is_squeezed_against_the_end_pulled_past() {
        let mut h = Harness::new();
        let id = list(&mut h);
        // Half shows: the thumb is 50 of the track's 100, from 30.
        h.ui_mut().set_style(id, |s| s.height(px(100.0)));
        h.frame();
        let span = |h: &Harness| bars(h, id)[1].unwrap().thumb_span();
        for (end, past, thumb) in [
            (0.0, -20.0, (30.0, 70.0)),
            (100.0, 20.0, (90.0, 130.0)),
            // Never shorter than its strip is wide.
            (100.0, 95.0, (116.0, 130.0)),
            (100.0, 0.0, (80.0, 130.0)),
        ] {
            h.ui_mut().scroll_to(id, Vec2::new(0.0, end));
            h.ui_mut().set_stretch(id, Vec2::new(0.0, past));
            h.frame();
            let (from, to) = span(&h);
            assert!(
                (from - thumb.0).abs() < 1e-9
                    && (to - thumb.1).abs() < 1e-9,
                "{past} past {end}: {from} to {to}"
            );
        }
    }

    #[test]
    fn two_bars_leave_the_corner_to_the_one_down() {
        let mut h = Harness::new();
        let id = list(&mut h);
        let wide = div().width(px(80.0)).height(px(20.0));
        h.ui_mut().mount(id, wide).unwrap();
        h.frame();
        let [across, down] = bars(&h, id);
        assert_eq!(
            across.unwrap().track,
            Rect::new(10.0, 66.0, 36.0, 80.0)
        );
        assert_eq!(
            down.unwrap().track,
            Rect::new(36.0, 30.0, 50.0, 80.0)
        );
    }

    #[test]
    fn a_thumb_dragged_scrolls_as_far_as_it_moves() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        h.settle();
        h.move_to((44.0, 35.0));
        h.press();
        // 30 px of travel for 150 of content.
        h.move_to((44.0, 50.0));
        h.frame();
        assert_eq!(
            h.ui().scroll_offset(id),
            Some(Vec2::new(0.0, 75.0))
        );
        h.move_to((0.0, 500.0));
        h.frame();
        assert_eq!(
            h.ui().scroll_offset(id),
            Some(Vec2::new(0.0, 150.0))
        );
        h.release();
        h.move_to((44.0, 35.0));
        h.frame();
        assert_eq!(
            h.ui().scroll_offset(id),
            Some(Vec2::new(0.0, 150.0))
        );
    }

    #[test]
    fn a_press_on_the_track_pages_toward_it() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_scrollbar_style(always());
        h.settle();
        let text = h.ui().text_style(id).unwrap();
        let page = 50.0 - text.font_size * text.line_height;
        h.move_to((44.0, 75.0));
        h.press();
        h.release();
        h.settle();
        let offset = h.ui().scroll_offset(id).unwrap();
        assert!((offset.y - page).abs() < 1e-9, "{offset:?}");
        // The press wasn't the content's.
        assert_eq!(h.ui().focused(h.window()), None);
    }

    #[test]
    fn bars_can_be_hidden_and_coloured() {
        let mut h = Harness::new();
        let id = list(&mut h);
        h.ui_mut().set_style(id, |s| {
            s.scrollbar_width(ScrollbarWidth::None)
        });
        h.frame();
        assert_eq!(bars(&h, id), [None, None]);
        // Pressed where the bar was, the content is pressed.
        h.move_to((44.0, 75.0));
        h.press();
        h.release();
        h.frame();
        assert_eq!(h.ui().scroll_offset(id), Some(Vec2::ZERO));

        let red = Color::from_rgb8(255, 0, 0);
        let root = h.root();
        h.ui_mut().set_style(root, |s| {
            s.scrollbar_color(red, Color::BLACK)
        });
        h.ui_mut().set_style(id, |s| {
            s.scrollbar_width(ScrollbarWidth::Thin)
        });
        h.frame();
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 10.0));
        h.frame();
        h.wait(Duration::from_millis(100));
        let mut colors = Vec::new();
        h.ui().paint_bars(id, |part| colors.push(part.color));
        assert_eq!(colors, [Color::BLACK, red], "inherited");
        let thin = bars(&h, id)[1].unwrap().track.width();
        h.ui_mut().set_style(id, |s| {
            s.scrollbar_width(ScrollbarWidth::Auto)
        });
        h.frame();
        assert!(thin < bars(&h, id)[1].unwrap().track.width());
    }
}
