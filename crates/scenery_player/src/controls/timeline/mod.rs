//! The timeline: a ruler over a lane, with a playhead to drag, zoomed from
//! all of the movie down to a few hundredths of a second.
//!
//! - `viewport.rs`: the stretch of time in view, and what moves it.
//! - `ruler.rs`: how far apart its ticks are, and what they say.
//! - `marks.rs`: draws what stays while the movie plays.
//! - `playhead.rs`: draws what moves, and hears the pointer.
//! - Here, what they share: the signals, where things are, and what each
//!   frame does.

mod marks;
mod playhead;
mod ruler;
mod viewport;

use std::time::Duration;

use kurbo::{Affine, Rect, Size};
use peniko::Color;
use scenery_render::{DisplayList, Paint, RoundedBox, Sink};
use scenery_ui::accesskit::{Action, ActionData};
use scenery_ui::style::{Styled, px};
use scenery_ui::ui_events::keyboard::{Code, KeyboardEvent};
use scenery_ui::{
    AccessEvent, Div, NodeBuilder, NodeRef, ParentBuilder, Role,
    RwSignal, Ui, custom, div,
};

use super::seconds;
use crate::Playback;
use marks::Marks;
use playhead::Playhead;
use viewport::Viewport;

mod css {
    scenery_ui::include_css!("timeline.css");
}

/// How tall the timeline is, in logical pixels.
pub(super) const HEIGHT: f64 = 60.0;

/// The ruler's height; ticks stand on its bottom edge.
const RULER: f64 = 26.0;

/// Where the lane starts below the top, and ends above the bottom.
const LANE_TOP: f64 = 30.0;
const LANE_BOTTOM: f64 = 12.0;

/// How round the lane's corners are.
const LANE_RADIUS: f64 = 4.0;

/// The navigator, the bar under the lane that shows which part of the movie
/// is in view: its top above the bottom, and its height.
const NAVIGATOR_RAISE: f64 = 8.0;
const NAVIGATOR_HEIGHT: f64 = 4.0;

/// The least the navigator's thumb is across, to be held by.
const THUMB_LEAST: f64 = 16.0;

/// How much `=` and `-` zoom at each press.
const ZOOM_STEP: f64 = 1.5;

/// How much of the movie assistive technology steps by: to it, a frame is
/// nothing.
const ASKED_STEP: f64 = 0.01;

/// The timeline's state. [`frame`](Self::frame) has its nodes follow it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timeline {
    clock: RwSignal<Playback>,
    /// Whether the playhead is being dragged, for nothing else to play.
    held: RwSignal<bool>,
    view: RwSignal<Viewport>,
    marks: NodeRef,
    playhead: NodeRef,
}

impl Timeline {
    /// All of `clock`'s movie. It is made in a component, as its signals
    /// belong to one.
    pub(super) fn new(
        clock: RwSignal<Playback>,
        held: RwSignal<bool>,
    ) -> Self {
        let duration = clock.with_untracked(Playback::state).duration;
        Self {
            clock,
            held,
            view: RwSignal::new(Viewport::whole(duration)),
            marks: NodeRef::new(),
            playhead: NodeRef::new(),
        }
    }

    /// How far it is zoomed in, for nodes to follow: 1 when all of the
    /// movie is in view.
    pub(super) fn zoom(self) -> f64 {
        self.view.with(|view| view.zoom())
    }

    /// Follows the clock, whose movie is now `duration` long.
    pub(super) fn set_duration(self, duration: Duration) {
        self.show(self.view.get_untracked().lasting(duration));
    }

    /// Its nodes. `say` has the one that is a slider, to assistive
    /// technology, tell the time.
    pub(super) fn node(
        self,
        say: impl FnOnce(scenery_ui::Custom) -> scenery_ui::Custom,
    ) -> Div {
        let end = move || self.view.with(|view| view.duration());
        let playhead = custom(Playhead::new(self))
            .class(css::playhead)
            // For what hangs over the ends.
            .left(px(-playhead::OVERHANG))
            .right(px(-playhead::OVERHANG))
            .node_ref(self.playhead)
            .focusable(true)
            .role(Role::Slider)
            .aria_value_min(0.0)
            .aria_value_max(end)
            .on_access(move |_, asked| self.asked(asked));
        let marks = custom(Marks::new(self.view))
            .class(css::marks)
            .node_ref(self.marks);
        div().class(css::timeline).height(px(HEIGHT)).child(
            div().class(css::area).child(marks).child(say(playhead)),
        )
    }

    /// Does what assistive technology asks of the time.
    fn asked(self, asked: &AccessEvent) {
        let state = self.clock.with_untracked(Playback::state);
        let now = state.time.as_secs_f64();
        let step = state.duration.as_secs_f64() * ASKED_STEP;
        let to = match (asked.action, &asked.data) {
            (Action::Increment, _) => now + step,
            (Action::Decrement, _) => now - step,
            (
                Action::SetValue,
                Some(ActionData::NumericValue(to)),
            ) => *to,
            _ => return,
        };
        self.seek(to);
    }

    /// Pauses `to` seconds from the start, or at the end it is past.
    fn seek(self, to: f64) {
        self.clock.update(|clock| clock.seek(seconds(to)));
    }

    /// Shows `view`, if that is another.
    fn show(self, view: Viewport) {
        if self.view.get_untracked() != view {
            self.view.set(view);
        }
    }

    /// Zooms for `event`, the press of a key, if it is one that does.
    pub(super) fn key(self, event: &KeyboardEvent) {
        let time = self.clock.with_untracked(Playback::state).time;
        let time = time.as_secs_f64();
        let view = self.view.get_untracked();
        self.show(match event.code {
            Code::Equal | Code::NumpadAdd => {
                view.zoomed_around(ZOOM_STEP, time)
            }
            Code::Minus | Code::NumpadSubtract => {
                view.zoomed_around(ZOOM_STEP.recip(), time)
            }
            Code::Backslash => view.fitted(),
            _ => return,
        });
    }

    /// Readies it for a frame, `elapsed` after the last: scrolls while the
    /// playhead is dragged past an end, turns the page once playback leaves
    /// it, and has what changed drawn again. Returns whether it goes on
    /// scrolling.
    ///
    /// Call it once the clock is advanced, and before anything else is told
    /// the time, which scrolling changes.
    pub(crate) fn frame(
        self,
        ui: &mut Ui,
        elapsed: Duration,
    ) -> bool {
        let (Some(marks), Some(playhead)) = (
            self.marks.get_untracked(),
            self.playhead.get_untracked(),
        ) else {
            return false;
        };
        let mut scrolls = false;
        ui.update_widget(
            playhead,
            |playhead: &mut Playhead, size| {
                scrolls = playhead.scroll(elapsed, size);
                playhead.turn_page();
                playhead.redraw(size)
            },
        );
        ui.update_widget(marks, Marks::redraw);
        scrolls
    }
}

/// The lane, in a timeline of `size`.
fn lane(size: Size) -> Rect {
    Rect::new(0.0, LANE_TOP, size.width, size.height - LANE_BOTTOM)
}

/// The navigator, in a timeline of `size`.
fn navigator(size: Size) -> Rect {
    let top = size.height - NAVIGATOR_RAISE;
    Rect::new(0.0, top, size.width, top + NAVIGATOR_HEIGHT)
}

/// The part of the navigator, `bar`, that stands for what is in `view`.
fn thumb(view: Viewport, bar: Rect) -> Rect {
    let width = bar.width();
    let along = |time| time / view.duration() * width;
    let length = along(view.length());
    let wide = length.max(THUMB_LEAST).min(width);
    // As far over either end of what it is for.
    let x0 = along(view.start()) - (wide - length) / 2.0;
    let x0 = x0.clamp(0.0, width - wide);
    Rect {
        x0,
        x1: x0 + wide,
        ..bar
    }
}

/// Fills `shape` with `color`.
fn fill(list: &mut DisplayList, shape: RoundedBox, color: Color) {
    let paint = Paint {
        fill: Some(color.into()),
        stroke: None,
    };
    list.rect(Affine::IDENTITY, shape, paint);
}
