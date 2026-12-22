//! Scrollbars: a bar on each axis a person can scroll, floating over the
//! content at the container's padding edge, as zgui's (`zgui-paint`'s
//! `emit/scrollbar.rs`) but taking no room.
//!
//! What can be grabbed is wider than what is drawn: the thumb is a slim
//! capsule in the middle of its strip, and the track is clear unless
//! styled. Neither is recorded: they are drawn over what is in the
//! container as it is painted, so scrolling records nothing again.

use kurbo::{Point, Rect, RoundedRect, RoundedRectRadii, Vec2};
use peniko::Color;

use super::Ui;
use super::scroll::Step;
use crate::node::NodeId;
use crate::style::ScrollbarWidth;

/// The shortest a thumb is drawn, however much there is to scroll, as
/// zgui's.
const MIN_THUMB: f64 = 20.0;

/// The widest a bar's strip is, of any width.
const WIDEST: f64 = 12.0;

/// An axis a bar scrolls along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Axis {
    Across,
    Down,
}

/// What of a bar is where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bar {
    pub(super) axis: Axis,
    /// The strip it is in, in the container's space; it catches presses.
    track: Rect,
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
}

/// How a container's bars are drawn: built in, with what CSS sets of
/// them on top. Transitions (step 7) animate the thickness and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    /// How wide the strip that can be grabbed is.
    grab: f64,
    /// How thick the thumb is drawn, in the middle of the strip.
    thickness: f64,
    /// How thick it is while dragged.
    engaged: f64,
    thumb: Color,
    track: Color,
    /// How much of the bar shows, from 0 to 1.
    opacity: f32,
}

impl Look {
    /// The look of bars of `width`, if they show, with `thumb` and
    /// `track` colours where CSS gives them.
    fn of(
        width: ScrollbarWidth,
        thumb: Option<Color>,
        track: Option<Color>,
    ) -> Option<Self> {
        let (grab, thickness, engaged) = match width {
            ScrollbarWidth::Auto => (WIDEST, 6.0, 8.0),
            ScrollbarWidth::Thin => (8.0, 4.0, 6.0),
            ScrollbarWidth::None => return None,
        };
        Some(Self {
            grab,
            thickness,
            engaged,
            // Grey, half seen, shows on a light background and a dark.
            thumb: thumb
                .unwrap_or(Color::from_rgba8(128, 128, 128, 150)),
            track: track.unwrap_or(Color::TRANSPARENT),
            opacity: 1.0,
        })
    }
}

impl Bar {
    /// The part of the bar at `point`, in the container's space.
    pub(super) fn part(&self, point: Point) -> Option<Part> {
        if !self.track.contains(point) {
            return None;
        }
        let along = self.along(point);
        let (start, end) = self.thumb_span();
        Some(if along < start {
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
        let from = match self.axis {
            Axis::Across => self.track.x0,
            Axis::Down => self.track.y0,
        };
        if self.travel <= 0.0 {
            return 0.0;
        }
        ((start - from) / self.travel).clamp(0.0, 1.0) * self.range
    }

    /// Where `point` puts the thumb's start, grabbed `grab` along it.
    pub(super) fn start_for(&self, point: Point, grab: f64) -> f64 {
        self.along(point) - grab
    }

    /// The thumb as drawn, `thickness` thick in the middle of its strip.
    fn drawn_thumb(&self, thickness: f64) -> RoundedRect {
        let slim = |from: f64, to: f64| {
            let inset = ((to - from) - thickness).max(0.0) / 2.0;
            (from + inset, to - inset)
        };
        let rect = match self.axis {
            Axis::Across => {
                let (y0, y1) = slim(self.thumb.y0, self.thumb.y1);
                Rect::new(self.thumb.x0, y0, self.thumb.x1, y1)
            }
            Axis::Down => {
                let (x0, x1) = slim(self.thumb.x0, self.thumb.x1);
                Rect::new(x0, self.thumb.y0, x1, self.thumb.y1)
            }
        };
        // A capsule: its ends are half circles however slim it is.
        let radius = rect.width().min(rect.height()) / 2.0;
        RoundedRect::from_rect(
            rect,
            RoundedRectRadii::from_single_radius(radius),
        )
    }
}

impl Ui {
    /// The bars `id` shows, in its space: across, then down. An axis has
    /// one if a person can scroll it there, there is something to
    /// scroll, and its style doesn't hide them.
    pub(super) fn scrollbars(&self, id: NodeId) -> [Option<Bar>; 2] {
        let style = self.store.get(self.styles[id.slot()]);
        let axes = (
            style.overflow_x.user_scrolls(),
            style.overflow_y.user_scrolls(),
        );
        if axes == (false, false) {
            return [None, None];
        }
        let Some(look) = self.look(id) else {
            return [None, None];
        };
        let range = self.scroll_range(id);
        let across = axes.0 && range.x > 0.0;
        let down = axes.1 && range.y > 0.0;
        let port = self.scrollport(id);
        let offset = self.scroll_offset(id).unwrap_or_default();
        let stretch = self.drawn_stretch(id);
        // Where both are, the one across stops short of the corner.
        let corner = |both: bool| if both { look.grab } else { 0.0 };
        let bar = |axis,
                   track: Rect,
                   shown: f64,
                   range: f64,
                   at: f64,
                   past: f64| {
            let length = match axis {
                Axis::Across => track.width(),
                Axis::Down => track.height(),
            };
            let thumb = (length * shown / (shown + range))
                .clamp(MIN_THUMB.min(length), length);
            // Pulled past an end, it is squeezed against that end by
            // the share of the view with no content in it, as
            // macOS's are, down to about as long as it is wide.
            let left = 1.0 - past.abs() / shown.max(1.0);
            let thumb = (thumb * left).max(look.grab.min(thumb));
            let travel = length - thumb;
            let start = travel * (at / range).clamp(0.0, 1.0);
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
                thumb,
                travel,
                range,
            }
        };
        [
            across.then(|| {
                let track = Rect::new(
                    port.x0,
                    port.y1 - look.grab,
                    port.x1 - corner(down),
                    port.y1,
                );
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
                let track = Rect::new(
                    port.x1 - look.grab,
                    port.y0,
                    port.x1,
                    port.y1,
                );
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

    /// How `id`'s bars look, if it shows any.
    fn look(&self, id: NodeId) -> Option<Look> {
        let style = self.store.get(self.styles[id.slot()]);
        let text = &self.inherited[id.slot()].text;
        Look::of(
            style.scrollbar_width,
            text.scrollbar_thumb_color,
            text.scrollbar_track_color,
        )
    }

    /// What `id`'s bars draw over what is in it, in its space: for each,
    /// the area it may reach, the shape and its colour. Tracks come
    /// before thumbs, which go over them.
    pub(super) fn scrollbar_shapes(
        &self,
        id: NodeId,
    ) -> [Option<(Rect, RoundedRect, Color)>; 4] {
        let mut shapes = [None; 4];
        let bars = self.scrollbars(id);
        if bars == [None, None] {
            return shapes;
        }
        let Some(look) = self.look(id) else {
            return shapes;
        };
        let fade = |color: Color| color.multiply_alpha(look.opacity);
        for (at, bar) in bars.into_iter().enumerate() {
            let Some(bar) = bar else {
                continue;
            };
            let track = fade(look.track);
            if track.components[3] > 0.0 {
                let shape = RoundedRect::from_rect(bar.track, 0.0);
                shapes[at] = Some((bar.track, shape, track));
            }
            let thickness = if self.dragging_bar(id, bar.axis) {
                look.engaged
            } else {
                look.thickness
            };
            let thumb = bar.drawn_thumb(thickness);
            shapes[2 + at] =
                Some((bar.track, thumb, fade(look.thumb)));
        }
        shapes
    }

    /// Damages where `id`'s bars are or may have been: the strips at
    /// the ends of each axis a person can scroll, whether there is
    /// anything to scroll there now or not.
    pub(super) fn damage_scrollbars(&mut self, id: NodeId) {
        let style = self.store.get(self.styles[id.slot()]);
        let axes = (
            style.overflow_x.user_scrolls(),
            style.overflow_y.user_scrolls(),
        );
        if axes == (false, false) {
            return;
        }
        let port = self.scrollport(id);
        let grab = WIDEST;
        let space = self.places[id.slot()].space;
        if axes.0 {
            let strip =
                Rect::new(port.x0, port.y1 - grab, port.x1, port.y1);
            self.damage_in(space, strip);
        }
        if axes.1 {
            let strip =
                Rect::new(port.x1 - grab, port.y0, port.x1, port.y1);
            self.damage_in(space, strip);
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
            at = self.parent(id);
            let bars = self.scrollbars(id);
            if bars == [None, None] {
                continue;
            }
            let place = &self.places[id.slot()];
            let inside = point - self.spaces.to_window(place.space);
            for bar in bars.into_iter().flatten() {
                if let Some(part) = bar.part(inside) {
                    return Some((id, bar, part));
                }
            }
        }
        None
    }

    /// A press on `part` of `bar`, of `id`: a page toward the press on
    /// the track. Returns how far along the thumb it was grabbed, if it
    /// was.
    pub(super) fn press_bar(
        &mut self,
        id: NodeId,
        bar: &Bar,
        part: Part,
    ) -> Option<f64> {
        match part {
            Part::Thumb(grab) => Some(grab),
            Part::Track { after } => {
                let pages = if after { 1.0 } else { -1.0 };
                let pages = match bar.axis {
                    Axis::Across => Vec2::new(pages, 0.0),
                    Axis::Down => Vec2::new(0.0, pages),
                };
                self.scroll_alone(id, Step::Pages(pages));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use peniko::Color;

    use super::*;
    use crate::div;
    use crate::harness::Harness;
    use crate::style::{Overflow, Position, Styled, px};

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
                .children((0..10).map(row)),
        );
        h.frame();
        list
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
        assert_eq!(down.track, Rect::new(38.0, 30.0, 50.0, 80.0));
        // A quarter shows, but a thumb is never shorter than 20.
        assert_eq!(down.thumb, Rect::new(38.0, 30.0, 50.0, 50.0));
        h.ui_mut().scroll_to(id, Vec2::new(0.0, 150.0));
        h.frame();
        let down = bars(&h, id)[1].unwrap();
        assert_eq!(down.thumb, Rect::new(38.0, 60.0, 50.0, 80.0));

        // Half shows: the thumb is half the track.
        h.ui_mut().set_style(id, |s| s.height(px(100.0)));
        h.frame();
        let down = bars(&h, id)[1].unwrap();
        assert_eq!(down.thumb, Rect::new(38.0, 80.0, 50.0, 130.0));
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
            (100.0, 95.0, (118.0, 130.0)),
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
            Rect::new(10.0, 68.0, 38.0, 80.0)
        );
        assert_eq!(
            down.unwrap().track,
            Rect::new(38.0, 30.0, 50.0, 80.0)
        );
    }

    #[test]
    fn a_thumb_dragged_scrolls_as_far_as_it_moves() {
        let mut h = Harness::new();
        let id = list(&mut h);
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
        let shapes = h.ui().scrollbar_shapes(id);
        let colors: Vec<_> = shapes
            .iter()
            .flatten()
            .map(|&(_, _, color)| color)
            .collect();
        assert_eq!(colors, [Color::BLACK, red], "inherited");
        assert_eq!(bars(&h, id)[1].unwrap().track.width(), 8.0);
    }
}
