//! What moves while the movie plays, the playhead and how far it has come,
//! and what the pointer does anywhere on the timeline: drag the playhead or
//! the navigator, and scroll and zoom with the wheel.

use std::time::Duration;

use kurbo::{Affine, Rect, Shape, Size, Vec2};
use scenery_render::{DisplayList, Paint, RoundedBox, Sink};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::Modifiers;
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerEvent, PointerId,
};
use scenery_ui::{EventCx, PaintCx, Widget};

use super::viewport::Viewport;
use super::{
    LANE_BOTTOM, LANE_RADIUS, Timeline, fill, lane, navigator, thumb,
};
use crate::Playback;

/// How far the widget is past the timeline's ends, for the playhead not to
/// be cut off there.
pub(super) const OVERHANG: f64 = 8.0;

/// How wide the line is, and the knob on it, how round that is, and where
/// they start below the top.
const LINE: f64 = 2.0;
const KNOB: f64 = 12.0;
const KNOB_RADIUS: f64 = 3.0;
const HEAD_TOP: f64 = 12.0;

/// How strongly the part that was played shows the text's colour.
const PLAYED_ALPHA: f32 = 0.16;

/// How far one notch of a wheel scrolls, in logical pixels.
const NOTCH: f64 = 40.0;

/// How much each of those pixels zooms, as an exponent, so that as far back
/// is the same view again.
const WHEEL_ZOOM: f64 = 0.004;

/// How fast it scrolls while the playhead is dragged past an end, in logical
/// pixels a second: this, and as much more for each pixel past it, up to a
/// limit.
const EDGE_SPEED: f64 = 150.0;
const EDGE_GAIN: f64 = 12.0;
const EDGE_FASTEST: f64 = 2400.0;

/// The longest a frame scrolls for, for one that took long not to jump.
const EDGE_LONGEST: Duration = Duration::from_millis(50);

/// What a press on the timeline drags.
#[derive(Clone, Copy, Debug)]
enum Held {
    /// The playhead, with the pointer this many logical pixels past the end
    /// of what is in view: less than none is before its start.
    Playhead { past: f64 },
    /// The navigator's thumb, by the place that is this many seconds after
    /// its start.
    Navigator { grab: f64 },
}

/// A drag under way.
#[derive(Clone, Copy, Debug)]
struct Drag {
    pointer: Option<PointerId>,
    held: Held,
}

/// What it draws.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    /// In seconds.
    time: f64,
    view: Viewport,
}

/// Draws the playhead, and drags it. Its box is [`OVERHANG`] longer at each
/// end than the timeline.
pub(super) struct Playhead {
    timeline: Timeline,
    drag: Option<Drag>,
    /// What it last drew, or is about to.
    drawn: Shown,
    /// The scale factor it was last drawn at, which a touchpad's scrolling
    /// is told in.
    scale_factor: f64,
}

impl Playhead {
    pub(super) fn new(timeline: Timeline) -> Self {
        Self {
            timeline,
            drag: None,
            drawn: Self::now(timeline),
            scale_factor: 1.0,
        }
    }

    fn now(timeline: Timeline) -> Shown {
        let state = timeline.clock.with_untracked(Playback::state);
        Shown {
            time: state.time.as_secs_f64(),
            view: timeline.view.get_untracked(),
        }
    }

    /// The timeline's size, in a box of `size`.
    fn inner(size: Size) -> Size {
        Size::new((size.width - 2.0 * OVERHANG).max(0.0), size.height)
    }

    /// Follows the time and the view. Returns what of a box of `size` is to
    /// be drawn again.
    pub(super) fn redraw(
        &mut self,
        size: Size,
    ) -> impl Iterator<Item = Rect> + use<> {
        let is = Self::now(self.timeline);
        let was = std::mem::replace(&mut self.drawn, is);
        let areas = if was == is {
            [None, None]
        } else if was.view != is.view {
            [Some(size.to_rect()), None]
        } else {
            // One area for where it was and is, as what was played grows by
            // all between.
            let inner = Self::inner(size);
            let shift = Vec2::new(OVERHANG, 0.0);
            let moved = was.head(inner).union(is.head(inner));
            let mark = was.mark(inner).zip(is.mark(inner));
            [
                Some(moved + shift),
                mark.map(|(was, is)| was.union(is) + shift),
            ]
        };
        areas.into_iter().flatten()
    }

    /// Turns the page if playback, a key or a button took the time out of
    /// view. Scrolled away from while nothing moves, it stays there; and a
    /// drag says itself what is in view.
    pub(super) fn turn_page(&self) {
        let is = Self::now(self.timeline);
        if self.drag.is_none() && is.time != self.drawn.time {
            self.timeline.show(is.view.following(is.time));
        }
    }

    /// Scrolls for `elapsed` if the playhead is held past an end of what is
    /// in view, in a box of `size`, and keeps it there. Returns whether there
    /// is more to scroll.
    pub(super) fn scroll(
        &mut self,
        elapsed: Duration,
        size: Size,
    ) -> bool {
        let Some(Drag {
            held: Held::Playhead { past },
            ..
        }) = self.drag
        else {
            return false;
        };
        // The controls let go of it, as the window lost the keyboard.
        if !self.timeline.held.get_untracked() {
            self.drag = None;
            return false;
        }
        let width = Self::inner(size).width;
        if past == 0.0 || width == 0.0 {
            return false;
        }
        let speed = EDGE_SPEED + past.abs() * EDGE_GAIN;
        let speed = speed.min(EDGE_FASTEST).copysign(past);
        let pixels = speed * elapsed.min(EDGE_LONGEST).as_secs_f64();
        let view = self.timeline.view.get_untracked();
        let view = view.panned(pixels / width * view.length());
        self.timeline.show(view);
        let edge = if past > 0.0 { view.end() } else { view.start() };
        self.timeline.seek(edge);
        view.panned(view.length().copysign(past)) != view
    }

    /// Takes hold of what is under the pointer, `x` along a timeline of
    /// `size` and `y` down it.
    fn take(&self, x: f64, y: f64, size: Size) -> Held {
        let view = self.timeline.view.get_untracked();
        if !view.is_zoomed() || y < size.height - LANE_BOTTOM {
            return Held::Playhead { past: 0.0 };
        }
        // By where it is pressed; beside the thumb, by the thumb's middle.
        let at = x / size.width * view.duration();
        let grab = at - view.start();
        let thumb = thumb(view, navigator(size));
        let on_thumb = (thumb.x0..=thumb.x1).contains(&x);
        Held::Navigator {
            grab: if on_thumb { grab } else { view.length() / 2.0 },
        }
    }

    /// Brings what is `held` to `x` along a timeline `width` wide.
    fn drag_to(&self, held: Held, x: f64, width: f64) -> Held {
        let view = self.timeline.view.get_untracked();
        match held {
            Held::Playhead { .. } => {
                let within = x.clamp(0.0, width);
                self.timeline.seek(view.time_at(within / width));
                Held::Playhead {
                    // There is nothing more to scroll to.
                    past: if view.is_zoomed() {
                        x - within
                    } else {
                        0.0
                    },
                }
            }
            Held::Navigator { grab } => {
                let at = x / width * view.duration();
                self.timeline.show(view.starting_at(at - grab));
                held
            }
        }
    }

    fn let_go(&mut self) {
        self.drag = None;
        self.timeline.held.set(false);
    }

    /// Scrolls by the wheel's `delta`, whichever way it turns, or zooms
    /// around `x` along a timeline `width` wide.
    fn wheel(
        &self,
        delta: &ScrollDelta,
        held: Modifiers,
        x: f64,
        width: f64,
    ) {
        // Right and down are less than none.
        let by = match *delta {
            ScrollDelta::LineDelta(x, y) => {
                Vec2::new(x.into(), y.into()) * NOTCH
            }
            ScrollDelta::PageDelta(x, y) => {
                Vec2::new(x.into(), y.into()) * width
            }
            ScrollDelta::PixelDelta(by) => {
                Vec2::new(by.x, by.y) / self.scale_factor
            }
        };
        let view = self.timeline.view.get_untracked();
        let zooms =
            Modifiers::CONTROL | Modifiers::META | Modifiers::ALT;
        self.timeline.show(if held.intersects(zooms) {
            let anchor = (x / width).clamp(0.0, 1.0);
            view.zoomed((by.y * WHEEL_ZOOM).exp(), anchor)
        } else {
            view.panned(-(by.x + by.y) / width * view.length())
        });
    }
}

impl Shown {
    /// Where the playhead is across a timeline `width` wide, which may be
    /// past its ends.
    fn x(self, width: f64) -> f64 {
        self.view.fraction_of(self.time) * width
    }

    /// The playhead's box, line and knob, in a timeline of `size`. Out of
    /// view, it is just past the end.
    fn head(self, size: Size) -> Rect {
        let half = KNOB / 2.0;
        let x = self.x(size.width).clamp(-half, size.width + half);
        Rect::new(x - half, HEAD_TOP, x + half, lane(size).y1)
    }

    /// The playhead's place on the navigator of a timeline of `size`, while
    /// there is one.
    fn mark(self, size: Size) -> Option<Rect> {
        let x = self.time / self.view.duration() * size.width;
        let bar = navigator(size);
        self.view.is_zoomed().then(|| {
            Rect {
                x0: x,
                x1: x,
                ..bar
            }
            .inflate(1.0, 1.0)
        })
    }
}

impl Widget for Playhead {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        self.scale_factor = cx.scale_factor();
        let color = cx.color();
        let size = Self::inner(cx.size());
        let shift = Vec2::new(OVERHANG, 0.0);
        let x = self.drawn.x(size.width);
        let lane = lane(size);
        if x > 0.0 {
            let x1 = x.min(size.width);
            let played = Rect { x1, ..lane } + shift;
            fill(
                list,
                RoundedBox::new(played, LANE_RADIUS),
                color.multiply_alpha(PLAYED_ALPHA),
            );
        }
        let half = KNOB / 2.0;
        if (-half..=size.width + half).contains(&x) {
            let head = self.drawn.head(size) + shift;
            let knob = Rect {
                y1: head.y0 + KNOB,
                ..head
            };
            let line = head.inset((-(KNOB - LINE) / 2.0, 0.0));
            // One path, as two would show where they meet once faded.
            let mut path =
                knob.to_rounded_rect(KNOB_RADIUS).to_path(0.1);
            path.extend(line.path_elements(0.1));
            let paint = Paint {
                fill: Some(color.into()),
                stroke: None,
            };
            list.outline(Affine::IDENTITY, path.elements(), paint);
        }
        if let Some(mark) = self.drawn.mark(size) {
            fill(list, RoundedBox::sharp(mark + shift), color);
        }
    }

    fn pointer(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        let size = Self::inner(cx.size());
        // Gone for good, wherever it is.
        if let PointerEvent::Cancel(pointer) = event
            && let Some(drag) = self.drag
            && drag.pointer == pointer.pointer_id
        {
            self.let_go();
            return;
        }
        let Some(point) = cx.point().filter(|_| size.width > 0.0)
        else {
            return;
        };
        let x = point.x - OVERHANG;
        match event {
            PointerEvent::Down(press)
                if press.button == Some(PointerButton::Primary)
                    && self.drag.is_none() =>
            {
                cx.capture_pointer();
                let held = self.take(x, point.y, size);
                if let Held::Playhead { .. } = held {
                    self.timeline.held.set(true);
                }
                self.drag = Some(Drag {
                    pointer: press.pointer.pointer_id,
                    held: self.drag_to(held, x, size.width),
                });
            }
            PointerEvent::Move(update) => {
                if let Some(drag) = &self.drag
                    && drag.pointer == update.pointer.pointer_id
                {
                    let held = self.drag_to(drag.held, x, size.width);
                    self.drag = Some(Drag { held, ..*drag });
                }
            }
            PointerEvent::Up(release)
                if release.button == Some(PointerButton::Primary)
                    && self.drag.is_some_and(|drag| {
                        drag.pointer == release.pointer.pointer_id
                    }) =>
            {
                self.let_go();
            }
            PointerEvent::Scroll(scroll) => {
                self.wheel(
                    &scroll.delta,
                    cx.modifiers(),
                    x,
                    size.width,
                );
                // Else the window would zoom.
                cx.prevent_default();
            }
            _ => {}
        }
    }
}
