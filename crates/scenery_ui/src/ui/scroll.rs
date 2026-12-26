//! Scrolling: moving what is in a node together, by the shift of the
//! space it is placed in; and what asks for it, from the wheel and the
//! keys to a node brought into view.

use std::time::Duration;

use kurbo::{Rect, Vec2};
use ui_events::ScrollDelta;

use super::Ui;
use super::input::Delivery;
use super::motion::{Moves, Segment};
use crate::event::{Handlers, Payload, ScrollEvent, ScrollPhase};
use crate::flags::Flags;
use crate::node::NodeId;
use crate::paint::snap;

/// How many lines a wheel's notch, or an arrow key, scrolls.
pub(super) const LINES_PER_STEP: f64 = 3.0;

/// A gap between a gesture's scrolls longer than this says nothing of
/// its speed, and a gesture that long without one is over (zgui's).
const STALE: Duration = Duration::from_millis(100);

/// A gap shorter than this is too short to measure a speed over: two
/// scrolls the system sent together.
const COALESCED: Duration = Duration::from_millis(1);

/// How stiff the rubber band past an end is: how many pixels the fingers
/// pull for the content to move one. AppKit's, measured from its own
/// functions and an `NSScrollView`.
const STIFFNESS: f64 = 20.0;

/// A touchpad's gesture, from the fingers coming down to their lifting.
///
/// Its first movement latches it to the container that takes it, which
/// alone it moves after, as browsers and AppKit do: a list that reaches
/// its end partway doesn't pass the rest on to the page. A first
/// movement clearly along one axis keeps it to that axis, as AppKit's
/// and Windows' touchpads do.
#[derive(Debug, Default)]
pub(super) struct Gesture {
    latched: Option<NodeId>,
    /// How far the fingers moved in all, until it is past [`RAILED`].
    travel: Vec2,
    /// The axes it moves, as its first movement chose them.
    rail: Option<Rail>,
    /// Whether the fingers lifted, leaving the system's momentum.
    lifted: bool,
    /// Whether what is left of the system's momentum is dropped: it met
    /// an end, or the fingers let go of a stretched edge (AppKit's).
    spent: bool,
    /// In logical pixels a second, once measured.
    speed: Option<Vec2>,
    /// When its last scroll was, by the events' clock.
    last: Option<Duration>,
}

impl Gesture {
    /// The part of `step` the gesture moves, choosing its axes from the
    /// first that moves at all.
    fn along(&mut self, step: Step) -> Step {
        let Step::Pixels(by) = step else {
            return step;
        };
        if by == Vec2::ZERO {
            return step;
        }
        let rail = match self.rail {
            Some(rail) if self.travel.hypot() >= RAILED => rail,
            // Too short to tell yet: a stray pixel across as the fingers
            // land would lose the rest of a flick down.
            _ => {
                self.travel += by;
                *self.rail.insert(Rail::first(self.travel))
            }
        };
        Step::Pixels(rail.along(by))
    }

    /// Takes in that the fingers moved `by` at `at`.
    fn measure(&mut self, by: Vec2, at: Duration) {
        let Some(last) = self.last.replace(at) else {
            return;
        };
        let gap = at.saturating_sub(last);
        if gap < COALESCED {
            self.last = Some(last);
            return;
        }
        let now = by / gap.as_secs_f64();
        // Each after the first averaged with what was measured.
        self.speed =
            Some(self.speed.map_or(now, |speed| (speed + now) / 2.0));
    }
}

/// A container whose content shows past its ends, by its `stretch`.
///
/// The stretch is kept apart from the scroll offset, which stays within
/// what the content allows, as zgui's is: the scrollbar and the offset a
/// program reads describe content that exists, and the stretch is only
/// shown on top. An edge the fingers don't hold always goes back, so
/// none is left stretched.
#[derive(Clone, Copy, Debug)]
pub(super) struct Edge {
    node: NodeId,
    stretch: Vec2,
}

/// How much more one axis of a gesture's first movement must move than
/// the other for the gesture to keep to it (zgui's).
const RAIL: f64 = 2.0;

/// How far a gesture's first movement goes, in logical pixels, before
/// the axes it chose are kept.
const RAILED: f64 = 10.0;

/// Which axes a gesture moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rail {
    /// Both.
    Free,
    /// Across alone.
    Across,
    /// Down alone.
    Down,
}

impl Rail {
    /// The axes a gesture whose first movement is `by` moves.
    fn first(by: Vec2) -> Self {
        let (x, y) = (by.x.abs(), by.y.abs());
        if y >= x * RAIL {
            Self::Down
        } else if x >= y * RAIL {
            Self::Across
        } else {
            Self::Free
        }
    }

    /// The part of `by` along these axes.
    fn along(self, by: Vec2) -> Vec2 {
        match self {
            Self::Free => by,
            Self::Across => Vec2::new(by.x, 0.0),
            Self::Down => Vec2::new(0.0, by.y),
        }
    }
}

/// How far to scroll, before it is known what scrolls.
#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    /// Lines of the container's own text.
    Lines(Vec2),
    /// The container's visible size less a line, as zgui's.
    Pages(Vec2),
    /// Logical pixels.
    Pixels(Vec2),
}

impl Step {
    /// How far a wheel asks to scroll, with Shift held or not, in a
    /// window of `scale`, which its pixels are measured in.
    pub(super) fn of_wheel(
        delta: &ScrollDelta,
        shift: bool,
        scale: f64,
    ) -> Self {
        // As winit gives them, and so the hosts: positive moves the
        // content right and down, which scrolls left and up.
        let step = match *delta {
            ScrollDelta::LineDelta(x, y) => Self::Lines(
                -Vec2::new(f64::from(x), f64::from(y))
                    * LINES_PER_STEP,
            ),
            ScrollDelta::PageDelta(x, y) => {
                Self::Pages(-Vec2::new(f64::from(x), f64::from(y)))
            }
            ScrollDelta::PixelDelta(by) => {
                Self::Pixels(-Vec2::new(by.x, by.y) / scale)
            }
        };
        if shift { step.across() } else { step }
    }

    /// A step down a step to the right, as Shift makes a wheel's.
    fn across(self) -> Self {
        let turn = |v: Vec2| {
            if v.x == 0.0 { Vec2::new(v.y, 0.0) } else { v }
        };
        match self {
            Self::Lines(v) => Self::Lines(turn(v)),
            Self::Pages(v) => Self::Pages(turn(v)),
            Self::Pixels(v) => Self::Pixels(turn(v)),
        }
    }

    /// The step `key` takes, with Shift held or not: arrows by lines,
    /// pages by pages, and Home and End to the ends.
    pub(super) fn of_key(
        key: &ui_events::keyboard::Key,
        shift: bool,
    ) -> Option<Self> {
        use ui_events::keyboard::{Key, NamedKey};

        let lines = |x, y| {
            Some(Self::Lines(Vec2::new(x, y) * LINES_PER_STEP))
        };
        let pages = |y| Some(Self::Pages(Vec2::new(0.0, y)));
        match key {
            Key::Named(NamedKey::ArrowDown) => lines(0.0, 1.0),
            Key::Named(NamedKey::ArrowUp) => lines(0.0, -1.0),
            Key::Named(NamedKey::ArrowRight) => lines(1.0, 0.0),
            Key::Named(NamedKey::ArrowLeft) => lines(-1.0, 0.0),
            Key::Named(NamedKey::PageDown) => pages(1.0),
            Key::Named(NamedKey::PageUp) => pages(-1.0),
            Key::Character(c) if c == " " => {
                pages(if shift { -1.0 } else { 1.0 })
            }
            Key::Named(NamedKey::Home) => {
                Some(Self::Pixels(Vec2::new(0.0, f64::NEG_INFINITY)))
            }
            Key::Named(NamedKey::End) => {
                Some(Self::Pixels(Vec2::new(0.0, f64::INFINITY)))
            }
            _ => None,
        }
    }
}

impl Ui {
    /// Scrolls what is in `id` to `to` logical pixels from where layout
    /// put it, from the next frame on. Returns whether `id` is live.
    ///
    /// Only an axis whose overflow is [`Hidden`], [`Scroll`] or [`Auto`]
    /// scrolls, and only as far as its content reaches: `to` is clamped
    /// once it is laid out, and again whenever its content changes so
    /// that it no longer reaches that far.
    ///
    /// It goes there at once, stopping a glide or anything else moving
    /// what is in `id`.
    ///
    /// [`Hidden`]: crate::style::Overflow::Hidden
    /// [`Scroll`]: crate::style::Overflow::Scroll
    /// [`Auto`]: crate::style::Overflow::Auto
    pub fn scroll_to(&mut self, id: NodeId, to: Vec2) -> bool {
        if !self.contains(id) {
            return false;
        }
        for x in [true, false] {
            self.motions.stop(id, Moves::scroll(x));
        }
        self.set_scroll(id, to);
        true
    }

    /// Scrolls what is in live `id` to `to`, leaving what moves it.
    pub(super) fn set_scroll(&mut self, id: NodeId, to: Vec2) {
        let Some(space) = self.scroll_space(id, to != Vec2::ZERO)
        else {
            return;
        };
        if self.spaces.scrolled(space) != to {
            self.bars.moved(id, to - self.spaces.scrolled(space));
            self.note_scroll(id);
            self.spaces.scroll(space, to);
            self.mark(id, Flags::SCROLL);
        }
    }

    /// Shows what is in live `id` past its ends by `stretch`, leaving
    /// what moves it.
    pub(super) fn set_stretch(&mut self, id: NodeId, stretch: Vec2) {
        let at = self.edges.iter().position(|edge| edge.node == id);
        let previous =
            at.map_or(Vec2::ZERO, |i| self.edges[i].stretch);
        match at {
            Some(i) if stretch == Vec2::ZERO => {
                self.edges.swap_remove(i);
            }
            Some(i) if self.edges[i].stretch == stretch => return,
            Some(i) => self.edges[i].stretch = stretch,
            None if stretch == Vec2::ZERO => return,
            None => self.edges.push(Edge { node: id, stretch }),
        }
        self.bars.moved(id, stretch - previous);
        if self.scroll_space(id, true).is_some() {
            self.mark(id, Flags::SCROLL);
        }
    }

    /// Notes where what is in live `id` is scrolled, about to change, for
    /// what listens on it to be told in this frame.
    pub(super) fn note_scroll(&mut self, id: NodeId) {
        let hears = self.handlers[id.slot()]
            .as_deref()
            .is_some_and(Handlers::hears_scrolls);
        if hears && self.scrolled.iter().all(|(node, _)| *node != id)
        {
            let offset = self.scroll_offset(id).unwrap_or_default();
            self.scrolled.push((id, offset));
        }
    }

    /// Tells what was scrolled since it was last told.
    pub(super) fn send_scrolls(&mut self) {
        // What a listener scrolls is told in the next frame.
        for (id, before) in std::mem::take(&mut self.scrolled) {
            let Some(offset) = self.scroll_offset(id) else {
                continue;
            };
            if offset == before {
                continue;
            }
            let end = self.scroll_range(id);
            self.dispatch_alone(&Delivery {
                target: id,
                payload: Payload::Scroll(ScrollEvent { offset, end }),
                pointer: None,
                point: None,
                captured: None,
            });
        }
    }

    /// The space what is in live `id` is scrolled in, made for it if it
    /// is `needed`; `None` if it has none and isn't.
    pub(super) fn scroll_space(
        &mut self,
        id: NodeId,
        needed: bool,
    ) -> Option<u32> {
        let place = &mut self.places[id.slot()];
        if !place.scrolls {
            if !needed {
                return None;
            }
            // What is in it is placed in a space of its own from the
            // first time, so scrolling costs the same however much that
            // is.
            place.scrolls = true;
            self.spaces.add_within(id);
            // What is in it is placed again, in the new space.
            self.mark(id, Flags::TRANSFORM);
        }
        Some(self.spaces.within(id))
    }

    /// How far what is in `id` is scrolled, in logical pixels: zero
    /// unless something scrolled it. `None` if `id` isn't live.
    ///
    /// Until the next frame, this is what [`scroll_to`](Self::scroll_to)
    /// was last asked for. It never includes how far a touchpad pulls
    /// the content past its ends, which only shows.
    #[must_use]
    pub fn scroll_offset(&self, id: NodeId) -> Option<Vec2> {
        if !self.contains(id) {
            return None;
        }
        Some(if self.places[id.slot()].scrolls {
            self.spaces.scrolled(self.spaces.within(id))
        } else {
            Vec2::ZERO
        })
    }

    /// How far what is in `id` shows scrolled: its offset and stretch
    /// together. `None` if `id` isn't live.
    #[cfg(test)]
    fn shown_offset(&self, id: NodeId) -> Option<Vec2> {
        Some(self.scroll_offset(id)? + self.stretch(id))
    }

    /// Scrolls each container `id` is in by as little as shows it all, or
    /// its top left if it is larger, as the last frame placed them.
    /// Returns whether `id` is live.
    ///
    /// Moving keyboard focus does this to the node it moves to.
    pub fn scroll_into_view(&mut self, id: NodeId) -> bool {
        if !self.contains(id) {
            return false;
        }
        // Every space is its window's, moved only by scrolling, so a
        // box's place in its own is where it is with nothing scrolled.
        self.show_in_containers(id, self.places[id.slot()].rect);
        true
    }

    /// Scrolls each container live `id` is in by as little as brings
    /// `shown` into view, a part of `id` in the space that is in.
    pub(super) fn show_in_containers(
        &mut self,
        id: NodeId,
        mut shown: Rect,
    ) {
        let mut at = self.outer(id);
        while let Some(container) = at {
            at = self.outer(container);
            if !self
                .store
                .get(self.styles[container.slot()])
                .scrolls()
            {
                continue;
            }
            let offset =
                self.scroll_offset(container).unwrap_or_default();
            let port = self.scrollport(container);
            let to = Vec2::new(
                nearest(
                    offset.x, shown.x0, shown.x1, port.x0, port.x1,
                ),
                nearest(
                    offset.y, shown.y0, shown.y1, port.y0, port.y1,
                ),
            );
            let to = clamp(to, self.scroll_range(container));
            self.scroll_to(container, to);
            // What of it shows, in the space the container is in.
            shown = (shown - to).intersect(port);
        }
    }

    /// Scrolls the containers `from` is in that a person can scroll, the
    /// innermost first, each by what it has room for of `step` and
    /// passing what is left outward, each axis on its own; gliding there
    /// if `glide`, else at once. Returns the innermost that moved.
    pub(super) fn scroll_chain(
        &mut self,
        from: NodeId,
        step: Step,
        glide: bool,
    ) -> Option<NodeId> {
        let mut left = None;
        let mut moved = None;
        let mut at = Some(from);
        while let Some(id) = at {
            at = self.outer(id);
            let style = self.store.get(self.styles[id.slot()]);
            let axes = (
                style.overflow_x.user_scrolls(),
                style.overflow_y.user_scrolls(),
            );
            if axes == (false, false) {
                continue;
            }
            // Measured by the container it is aimed at, as zgui does.
            let by: &mut Vec2 =
                left.get_or_insert_with(|| self.step_in(id, step));
            let taken = self.scroll_by(id, *by, axes, glide);
            *by -= taken;
            if taken != Vec2::ZERO {
                moved.get_or_insert(id);
            }
            // What is left of a fraction of a pixel moves nothing.
            if by.x.abs() < 0.01 && by.y.abs() < 0.01 {
                break;
            }
        }
        moved
    }

    /// Scrolls by a wheel's or touchpad's `step` over `from`, in `phase`
    /// of a gesture, at `at` by the events' clock: a notch glides along
    /// the chain; a gesture moves the container its first movement
    /// latched to, at once, and coasts on when the fingers lift.
    pub(super) fn scroll_by_wheel(
        &mut self,
        from: NodeId,
        step: Step,
        phase: ScrollPhase,
        at: Duration,
    ) {
        if self
            .input
            .gesture
            .last
            .is_some_and(|last| at.saturating_sub(last) > STALE)
        {
            // Over without an end: what it held goes back.
            let gesture = std::mem::take(&mut self.input.gesture);
            self.end_gesture(gesture, false);
        }
        match phase {
            ScrollPhase::Discrete => {
                let gesture = std::mem::take(&mut self.input.gesture);
                self.end_gesture(gesture, false);
                self.scroll_chain(from, step, self.wheel_glides);
            }
            ScrollPhase::Started => {
                let gesture = std::mem::take(&mut self.input.gesture);
                self.end_gesture(gesture, false);
                self.stop_coasting(from);
                // Fingers grip each edge still going back where it is,
                // and the innermost is what they move.
                let mut at_node = Some(from);
                while let Some(id) = at_node {
                    at_node = self.outer(id);
                    if self.stretch(id) != Vec2::ZERO {
                        for x in [true, false] {
                            self.motions.stop(id, Moves::stretch(x));
                        }
                        self.input.gesture.latched.get_or_insert(id);
                    }
                }
                self.input.gesture.last = Some(at);
                // The first event moves too.
                self.follow_fingers(from, step, at);
            }
            ScrollPhase::Moved if self.input.gesture.lifted => {
                // Lifted, the fingers hold nothing: as the momentum.
                self.follow_momentum(from, step, at);
            }
            ScrollPhase::Moved => {
                self.follow_fingers(from, step, at);
            }
            ScrollPhase::Momentum => {
                self.follow_momentum(from, step, at)
            }
            ScrollPhase::Ended => {
                if self.input.gesture.lifted || self.coasts {
                    // The momentum's end, or ours to make.
                    let gesture =
                        std::mem::take(&mut self.input.gesture);
                    self.end_gesture(gesture, self.coasts);
                } else {
                    // The system's momentum may follow: the gesture
                    // stays, for it to move what the fingers did.
                    self.lift();
                }
            }
        }
    }

    /// Follows the fingers' `step` at `at` over `from`, in what the
    /// gesture's first movement latched to.
    fn follow_fingers(
        &mut self,
        from: NodeId,
        step: Step,
        at: Duration,
    ) {
        let step = self.input.gesture.along(step);
        let latched = self
            .input
            .gesture
            .latched
            .filter(|&id| self.contains(id));
        let by = match latched {
            Some(id) => {
                let by = self.step_in(id, step);
                if self.overscrolls {
                    let axes = self.stretch_axes(id);
                    self.pull(id, by, axes);
                } else {
                    let axes = self.user_axes(id);
                    self.scroll_by(id, by, axes, false);
                }
                by
            }
            None => {
                let mut moved = self.scroll_chain(from, step, false);
                // Nothing had room: the outermost that scrolls
                // that way stretches, as a page does.
                if moved.is_none() && self.overscrolls {
                    moved = self.outermost(from, step);
                    if let Some(id) = moved {
                        let by = self.step_in(id, step);
                        let axes = self.stretch_axes(id);
                        self.pull(id, by, axes);
                    }
                }
                self.input.gesture.latched = moved;
                moved.map_or(Vec2::ZERO, |id| self.step_in(id, step))
            }
        };
        self.input.gesture.measure(by, at);
    }

    /// The fingers lift: every edge goes back, and if the one they moved
    /// was stretched, the momentum that follows is dropped (AppKit's),
    /// unless they were moving back from there.
    fn lift(&mut self) {
        let gesture = &mut self.input.gesture;
        if gesture.lifted {
            return;
        }
        gesture.lifted = true;
        let speed = gesture.speed.unwrap_or_default();
        gesture.spent = self.edges.iter().any(|edge| {
            gesture.latched == Some(edge.node)
                && edge.stretch.dot(speed) >= 0.0
        });
        let thrown = gesture.latched.zip(gesture.speed);
        self.release_edges(thrown);
    }

    /// Springs back each edge that isn't going back already; one the
    /// fingers `thrown` were moving, from their speed.
    fn release_edges(&mut self, thrown: Option<(NodeId, Vec2)>) {
        let mut i = 0;
        while i < self.edges.len() {
            let Edge { node, stretch } = self.edges[i];
            if !self.contains(node) {
                self.edges.swap_remove(i);
                continue;
            }
            i += 1;
            let speed = thrown
                .filter(|&(id, _)| id == node)
                .map_or(Vec2::ZERO, |(_, speed)| speed);
            for (x, value, speed) in [
                (true, stretch.x, speed.x),
                (false, stretch.y, speed.y),
            ] {
                let what = Moves::stretch(x);
                if self.motions.segment(node, what).is_none()
                    && let Some(segment) =
                        Segment::let_go(value, speed)
                {
                    self.motions.start(node, what, segment, None);
                }
            }
        }
    }

    /// Follows the system's momentum, `step` at `at`, in what the
    /// gesture moved, as AppKit does: up to an end, where the edge is
    /// thrown on past it and the rest dropped.
    fn follow_momentum(
        &mut self,
        from: NodeId,
        step: Step,
        at: Duration,
    ) {
        // Momentum with the fingers down means they lifted unseen.
        self.lift();
        if self.input.gesture.spent {
            // Dropped, but not over: forgotten, the rest of it would
            // start a gesture of its own.
            self.input.gesture.last = Some(at);
            return;
        }
        let step = self.input.gesture.along(step);
        let latched = self
            .input
            .gesture
            .latched
            .filter(|&id| self.contains(id));
        let Some(id) = latched else {
            // Momentum with no gesture before it latches as fingers do.
            let moved = self.scroll_chain(from, step, false);
            self.input.gesture.latched = moved;
            if let Some(id) = moved {
                let by = self.step_in(id, step);
                self.input.gesture.measure(by, at);
            }
            return;
        };
        let by = self.step_in(id, step);
        let axes = self.user_axes(id);
        let taken = self.scroll_by(id, by, axes, false);
        self.input.gesture.measure(by, at);
        let past = |moves: bool, by: f64, taken: f64| {
            moves && (by - taken).abs() > 1e-6
        };
        // Only an end the edge can go past spends it.
        let ends = self.stretch_axes(id);
        let past = (
            past(ends.0, by.x, taken.x),
            past(ends.1, by.y, taken.y),
        );
        if !(past.0 || past.1) {
            return;
        }
        self.input.gesture.spent = true;
        if !self.overscrolls {
            return;
        }
        let speed = self.input.gesture.speed.unwrap_or_default();
        for (x, past, speed) in
            [(true, past.0, speed.x), (false, past.1, speed.y)]
        {
            if past && let Some(segment) = Segment::thrown(speed) {
                self.motions.start(
                    id,
                    Moves::stretch(x),
                    segment,
                    None,
                );
            }
        }
    }

    /// Lets go of what `gesture` held, and every edge goes back; if
    /// `coast`, what the fingers moved coasts on from their speed, unless
    /// they let go of it stretched or had lifted already.
    fn end_gesture(&mut self, gesture: Gesture, coast: bool) {
        if coast
            && !gesture.lifted
            && let Some(id) =
                gesture.latched.filter(|&id| self.contains(id))
            && self.stretch(id) == Vec2::ZERO
            && let Some(speed) = gesture.speed
        {
            self.coast(id, speed);
        }
        self.release_edges(None);
    }

    /// Moves `id` by the fingers' `by` along `axes`, past an end by
    /// AppKit's rubber band. Back from past an end, it moves as far as
    /// the fingers do, as WebKit's does: unwinding the band first would
    /// swallow a flick the other way.
    fn pull(&mut self, id: NodeId, by: Vec2, axes: (bool, bool)) {
        let range = self.scroll_range(id);
        let offset = self.scroll_offset(id).unwrap_or_default();
        let stretch = self.stretch(id);
        let (mut to, mut past) = (offset, stretch);
        for (x, moves) in [(true, axes.0), (false, axes.1)] {
            if !moves {
                continue;
            }
            let (offset, stretch, by, range) = if x {
                (offset.x, stretch.x, by.x, range.x)
            } else {
                (offset.y, stretch.y, by.y, range.y)
            };
            let back = if stretch * by < 0.0 {
                by.clamp(-stretch.abs(), stretch.abs())
            } else {
                0.0
            };
            let (stretch, by) = (stretch + back, by - back);
            let fingers = offset + stretch * STIFFNESS + by;
            let end = fingers.clamp(0.0, range);
            let shown = (fingers - end) / STIFFNESS;
            for what in [Moves::scroll(x), Moves::stretch(x)] {
                self.motions.stop(id, what);
            }
            if x {
                (to.x, past.x) = (end, shown);
            } else {
                (to.y, past.y) = (end, shown);
            }
        }
        if past != stretch {
            self.set_stretch(id, past);
        }
        if to != offset {
            self.set_scroll(id, to);
        }
    }

    /// How far what is in `id` shows past its ends.
    pub(super) fn stretch(&self, id: NodeId) -> Vec2 {
        self.edges
            .iter()
            .find(|edge| edge.node == id)
            .map_or(Vec2::ZERO, |edge| edge.stretch)
    }

    /// How far what is in `id` is drawn past its ends: its stretch in
    /// the whole physical pixels it moves by, so that what follows it
    /// changes only when the content does, and is drawn again with it.
    pub(super) fn drawn_stretch(&self, id: NodeId) -> Vec2 {
        let stretch = self.stretch(id);
        if stretch == Vec2::ZERO {
            return stretch;
        }
        let window = self.spaces.window(self.places[id.slot()].space);
        let scale = self.windows[window].scale;
        let offset = self.scroll_offset(id).unwrap_or_default();
        let past = |offset: f64, stretch: f64| {
            // Negated, as the content is moved.
            snap(-offset, scale) - snap(-(offset + stretch), scale)
        };
        Vec2::new(
            past(offset.x, stretch.x),
            past(offset.y, stretch.y),
        )
    }

    /// The outermost container `from` is in that a person can scroll the
    /// way `step` goes.
    fn outermost(&self, from: NodeId, step: Step) -> Option<NodeId> {
        let mut found = None;
        let mut at = Some(from);
        while let Some(id) = at {
            at = self.outer(id);
            let axes = self.stretch_axes(id);
            let by = self.step_in(id, step);
            if (axes.0 && by.x != 0.0) || (axes.1 && by.y != 0.0) {
                found = Some(id);
            }
        }
        found
    }

    /// Sets whether a touchpad's gesture pulls the content past its ends,
    /// springing back when let go; off by default. Hosts turn it on where
    /// the platform does it, as macOS does. A wheel's notch never does.
    pub fn set_overscroll(&mut self, overscrolls: bool) {
        self.overscrolls = overscrolls;
    }

    /// Sets whether letting go of a touchpad's gesture coasts on, slowing
    /// as it goes; on by default. Hosts turn it off where the system
    /// moves the content on itself, as macOS does, sending its momentum
    /// as scrolls ([`ScrollPhase::Momentum`]).
    pub fn set_coasting(&mut self, coasts: bool) {
        self.coasts = coasts;
    }

    /// Sets whether a wheel's notch glides to where it scrolls, as
    /// browsers do, or jumps there at once, as terminals and code editors
    /// do; on by default. Keys and the scrollbar glide either way.
    pub fn set_wheel_glides(&mut self, glides: bool) {
        self.wheel_glides = glides;
    }

    /// Lets what is in `id` coast on from `speed`, on each axis a person
    /// can scroll, until it stops or reaches an end.
    fn coast(&mut self, id: NodeId, speed: Vec2) {
        let range = self.scroll_range(id);
        let offset = self.scroll_offset(id).unwrap_or_default();
        let axes = self.user_axes(id);
        let ends = self.stretch_axes(id);
        for (x, moves, stretches) in
            [(true, axes.0, ends.0), (false, axes.1, ends.1)]
        {
            let (value, speed, range) = if x {
                (offset.x, speed.x, range.x)
            } else {
                (offset.y, speed.y, range.y)
            };
            if let Some(segment) = moves
                .then(|| {
                    Segment::coast(
                        value,
                        speed,
                        (0.0, range),
                        self.overscrolls && stretches,
                    )
                })
                .flatten()
            {
                // A spring is the edge's, thrown from the end it is at.
                let what =
                    if matches!(segment, Segment::Spring { .. }) {
                        Moves::stretch(x)
                    } else {
                        Moves::scroll(x)
                    };
                self.motions.start(id, what, segment, None);
            }
        }
    }

    /// Stops what coasts in the containers `from` is in, as fingers or a
    /// press coming down catch it.
    pub(super) fn stop_coasting(&mut self, from: NodeId) {
        let mut at = Some(from);
        while let Some(id) = at {
            at = self.outer(id);
            for x in [true, false] {
                let what = Moves::scroll(x);
                if self
                    .motions
                    .segment(id, what)
                    .is_some_and(|segment| !segment.is_glide())
                {
                    self.motions.stop(id, what);
                }
            }
        }
    }

    /// Along which axes what is in `id` stretches past its ends: down
    /// whenever a person can scroll it that way, as macOS's lists do even
    /// when short; across only when there is something to scroll, as
    /// AppKit's are. CSS makes a box that scrolls down scroll across too.
    pub(super) fn stretch_axes(&self, id: NodeId) -> (bool, bool) {
        let (x, y) = self.user_axes(id);
        (x && self.scroll_range(id).x > 0.0, y)
    }

    /// Along which axes a person can scroll `id`.
    fn user_axes(&self, id: NodeId) -> (bool, bool) {
        let style = self.store.get(self.styles[id.slot()]);
        (
            style.overflow_x.user_scrolls(),
            style.overflow_y.user_scrolls(),
        )
    }

    /// Glides `id` alone by `step`, as far as it goes.
    pub(super) fn scroll_alone(&mut self, id: NodeId, step: Step) {
        let by = self.step_in(id, step);
        self.scroll_by(id, by, (true, true), true);
    }

    /// Scrolls `id` by what it has room for of `by`, along the `axes`
    /// that may move: gliding if `glide`, from where a glide already
    /// goes, else at once, stopping one. Returns how far it goes.
    fn scroll_by(
        &mut self,
        id: NodeId,
        by: Vec2,
        axes: (bool, bool),
        glide: bool,
    ) -> Vec2 {
        let range = self.scroll_range(id);
        let offset = self.scroll_offset(id).unwrap_or_default();
        let mut taken = Vec2::ZERO;
        let mut at = offset;
        for (x, moves) in [(true, axes.0), (false, axes.1)] {
            if !moves {
                continue;
            }
            let what = Moves::scroll(x);
            let (shown, by, range) = if x {
                (offset.x, by.x, range.x)
            } else {
                (offset.y, by.y, range.y)
            };
            let segment = self.motions.segment(id, what);
            let from = match segment {
                Some(segment) if glide && segment.is_glide() => {
                    segment.end()
                }
                _ => shown,
            };
            let to = (from + by).clamp(0.0, range);
            if to == from {
                continue;
            }
            if glide {
                // Taking over from a glide, from where it was at the last
                // frame, without a frame's pause.
                let now = self.clock.motion();
                let sampled = self.motions.sample(id, what, now);
                let (value, speed) = sampled.unwrap_or((shown, 0.0));
                let start = sampled.map(|_| now);
                let segment = Segment::glide(value, speed, to);
                self.motions.start(id, what, segment, start);
            } else {
                self.motions.stop(id, what);
                if x { at.x = to } else { at.y = to }
            }
            if x {
                taken.x = to - from
            } else {
                taken.y = to - from
            }
        }
        if at != offset {
            self.set_scroll(id, at);
        }
        taken
    }

    /// `step` in logical pixels, in `id`.
    fn step_in(&self, id: NodeId, step: Step) -> Vec2 {
        let text = &self.inherited[id.slot()].text;
        let line = text.font_size * text.line_height;
        match step {
            Step::Lines(by) => by * line,
            Step::Pages(by) => {
                let port = self.scrollport(id).size();
                let page = |size: f64| (size - line).max(line);
                Vec2::new(
                    by.x * page(port.width),
                    by.y * page(port.height),
                )
            }
            Step::Pixels(by) => by,
        }
    }

    /// The padding box of `id` in its space: where what scrolls in it
    /// shows.
    pub(super) fn scrollport(&self, id: NodeId) -> Rect {
        let rect = self.places[id.slot()].rect;
        let border = self.layout.get(id.slot()).border;
        Rect::new(
            rect.x0 + f64::from(border.left),
            rect.y0 + f64::from(border.top),
            rect.x1 - f64::from(border.right),
            rect.y1 - f64::from(border.bottom),
        )
    }

    /// How far what is in `id` can scroll on each axis, as it was laid
    /// out: how far its content reaches past its padding box, along an
    /// axis that scrolls.
    pub(super) fn scroll_range(&self, id: NodeId) -> Vec2 {
        #[cfg(feature = "text-input")]
        if let Some(field) = self.field(id) {
            return self.field_range(id, field);
        }
        let style = self.store.get(self.styles[id.slot()]);
        let layout = self.layout.get(id.slot());
        // From the padding box's corner, with the container's end
        // padding, as CSS has it.
        let reach = layout.scrollable_overflow_rect;
        let (border, bar) = (layout.border, layout.scrollbar_size);
        let width = layout.size.width - border.left - border.right;
        let height = layout.size.height - border.top - border.bottom;
        let past = |reach: f32, port: f32, scrolls: bool| {
            if scrolls {
                f64::from((reach - port).max(0.0))
            } else {
                0.0
            }
        };
        Vec2::new(
            past(
                reach.right,
                width - bar.width,
                style.overflow_x.scrolls(),
            ),
            past(
                reach.bottom,
                height - bar.height,
                style.overflow_y.scrolls(),
            ),
        )
    }

    /// The space the children of `id` are placed in.
    pub(super) fn space_in(&self, id: NodeId) -> u32 {
        let place = &self.places[id.slot()];
        if place.scrolls {
            self.spaces.within(id)
        } else {
            place.space
        }
    }

    /// From a place in the space of what is in `id`, which has one, to
    /// the same in the space `id` is in.
    pub(super) fn shift_within(&self, id: NodeId) -> Vec2 {
        self.spaces
            .outer(self.spaces.within(id))
            .map_or(Vec2::ZERO, |(_, _, shift)| shift)
    }

    /// Damages `area` of `space`, where it shows in its window.
    pub(super) fn damage_in(&mut self, space: u32, area: Rect) {
        let (mut at, mut area) = (space, area);
        while let Some((node, outer, shift)) = self.spaces.outer(at) {
            area = area + shift;
            let place = &self.places[node.slot()];
            if place.reach.clips {
                area = area.intersect(place.rect);
            }
            at = outer;
        }
        self.windows[self.spaces.window(at)].damage.add(area);
    }

    /// Settles the space of what is in `id`, just placed or scrolled, and
    /// damages where that shows if it moved. `clips_again` says that `id`
    /// started or stopped clipping it.
    pub(super) fn scroll_settled(
        &mut self,
        id: NodeId,
        clips_again: bool,
    ) {
        let place = &self.places[id.slot()];
        let (outer, clips) = (place.space, place.reach.clips);
        let area = place.rect;
        let window = self.spaces.window(outer);
        let scale = self.windows[window].scale;
        let space = self.spaces.within(id);
        // Its content may no longer reach as far, or it was asked to go
        // past it: the offset stays within, and the stretch shows on top.
        let asked = self.spaces.scrolled(space);
        let to = clamp(asked, self.scroll_range(id));
        if to != asked {
            self.note_scroll(id);
            #[cfg(feature = "reactive")]
            if !self.bindings.lists.is_empty() {
                self.lists.cut.push((id, asked.y - to.y));
            }
            self.spaces.scroll(space, to);
        }
        let stretch = self.stretch(id);
        let before = self.spaces.window(space);
        let moved =
            self.spaces.settle(space, outer, clips, scale, stretch);
        if clips_again || (moved && !clips) {
            // Unclipped, it shows, or showed, anywhere.
            for window in [before, window] {
                let window = &mut self.windows[window];
                window.damage.add(window.size.to_rect());
            }
        } else if moved {
            self.damage_in(outer, area);
        } else {
            // By less than a pixel, which its thumbs may still show.
            self.damage_scrollbars(id);
        }
        if moved && self.access_changes.wanted {
            // What is in it is moved by its transform.
            self.access_changes.marked.push(id);
        }
    }
}

/// Where an offset puts a box from `start` to `end` in a view from
/// `from` to `to` with as little change as shows it: its start, if it is
/// before the view or larger than it; its end if it is after.
pub(super) fn nearest(
    offset: f64,
    start: f64,
    end: f64,
    from: f64,
    to: f64,
) -> f64 {
    if start - offset < from || end - start > to - from {
        start - from
    } else if end - offset > to {
        end - to
    } else {
        offset
    }
}

/// `offset` within zero and `range`.
pub(super) fn clamp(offset: Vec2, range: Vec2) -> Vec2 {
    Vec2::new(
        offset.x.clamp(0.0, range.x),
        offset.y.clamp(0.0, range.y),
    )
}

#[cfg(test)]
pub(super) mod tests {
    use dpi::PhysicalPosition;
    use std::time::Duration;

    use kurbo::{Point, Size};
    use peniko::Color;
    use scenery_render_vello_cpu::{Area, Renderer};
    use scenery_text::{FIRA_SANS, FontSystem};
    use ui_events::keyboard::{Key, Modifiers, NamedKey};

    use super::*;
    use crate::event::ScrollPhase;
    use crate::harness::Harness;
    use crate::style::{
        Display, Overflow, Position, Shadow, Styled, px,
    };
    use crate::{
        Div, NodeBuilder, ParentBuilder, WindowId, div, text,
    };

    pub(in crate::ui) const SIZE: (u16, u16) = (120, 90);

    pub(in crate::ui) fn random(
        seed: u64,
    ) -> impl FnMut(usize) -> usize {
        let mut state = seed;
        move |n| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        }
    }

    /// A box that may draw anything the UI does, of a few pixels.
    fn random_div(next: &mut impl FnMut(usize) -> usize) -> Div {
        let color = Color::from_rgb8(
            next(256) as u8,
            next(256) as u8,
            next(256) as u8,
        );
        let size = |n: usize| px(n as f64 / 2.0);
        let mut node =
            div().width(size(next(120))).min_height(size(20));
        if next(3) > 0 {
            node = node.background(color);
        }
        let node = match next(12) {
            0 | 1 => node.overflow(Overflow::Hidden).height(size(80)),
            2 => node.box_shadow([Shadow::new(px(3.0), px(4.0))
                .blur(px(5.0))
                .color(color)]),
            3 => node.outline_width(px(2.5)).outline_color(color),
            4 => node.opacity(0.5),
            5 => {
                node.position(Position::Relative).left(size(next(30)))
            }
            6 => {
                node.position(Position::Absolute).top(size(next(90)))
            }
            7 => node.border_width(px(1.5)).border_color(color),
            8 => node.border_radius(px(7.0)).overflow(Overflow::Clip),
            9 => node.display(Display::Flex),
            10 => node.overflow(Overflow::Auto).height(size(60)),
            _ => node,
        };
        match next(4) {
            0 => node.child(text("Rafting")),
            _ => node,
        }
    }

    /// The whole window drawn from nothing, with nothing left out.
    pub(in crate::ui) fn drawn(
        ui: &Ui,
        window: WindowId,
        renderer: &mut Renderer,
    ) -> Vec<[u8; 4]> {
        renderer.reset();
        let all = Rect::ZERO.inflate(1e6, 1e6);
        ui.paint_within(window, all, &[all], renderer, |_, _| {});
        let pixels = usize::from(SIZE.0) * usize::from(SIZE.1);
        let mut rgba = vec![[0; 4]; pixels];
        renderer.render(Color::WHITE, rgba.as_flattened_mut());
        rgba
    }

    /// Draws the last frame's damage alone into `kept`, which holds the
    /// frame before.
    pub(in crate::ui) fn redraw(
        ui: &Ui,
        window: WindowId,
        renderer: &mut Renderer,
        kept: &mut [[u8; 4]],
    ) {
        let (_, scale) = ui.viewport(window);
        let (w, h) = (f64::from(SIZE.0), f64::from(SIZE.1));
        let all = Rect::new(0.0, 0.0, w, h);
        let areas: Vec<_> = ui
            .damage(window)
            .rects()
            .iter()
            .map(|r| r.scale_from_origin(scale).expand())
            .map(|r| r.intersect(all))
            .collect();
        renderer.reset();
        ui.paint_areas(window, &areas, renderer, |_, _| {});
        for area in areas {
            let (x, y) = (area.x0 as u16, area.y0 as u16);
            let (width, height) =
                (area.width() as u16, area.height() as u16);
            let area = Area {
                x,
                y,
                width,
                height,
            };
            let row = usize::from(width);
            let mut rgba = vec![[0; 4]; row * usize::from(height)];
            renderer.render_area(
                Color::WHITE,
                area,
                rgba.as_flattened_mut(),
            );
            for (at, from) in rgba.chunks_exact(row).enumerate() {
                let start = (usize::from(y) + at)
                    * usize::from(SIZE.0)
                    + usize::from(x);
                kept[start..start + row].copy_from_slice(from);
            }
        }
    }

    /// Whether two colours look the same: a blurred shadow fades out a
    /// little past its bounds, by one or so of 255.
    fn same(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 2)
    }

    /// Changes something, at random, in `root`'s tree.
    fn change(
        ui: &mut Ui,
        root: NodeId,
        next: &mut impl FnMut(usize) -> usize,
    ) {
        let nodes: Vec<_> = ui.descendants(root).collect();
        let a = nodes[next(nodes.len())];
        let b = nodes[next(nodes.len())];
        match next(10) {
            0..=2 => drop(ui.mount(a, random_div(next))),
            3 => drop(ui.append(a, b)),
            4 if nodes.len() > 30 => drop(ui.remove(a)),
            5 => {
                let wide = next(70) as f64;
                ui.set_style(a, |s| s.width(px(wide)));
            }
            6 => {
                let overflow = match next(2) {
                    0 => Overflow::Hidden,
                    _ => Overflow::Visible,
                };
                ui.set_style(a, |s| s.overflow(overflow));
            }
            _ => {
                let mut by = || next(120) as f64 / 3.0 - 10.0;
                let to = Vec2::new(by(), by());
                ui.scroll_to(a, to);
            }
        }
    }

    /// Painting and drawing only what each frame damages leaves the
    /// window as doing all of it does, whatever scrolls, moves or goes.
    #[test]
    fn redrawing_the_damage_is_redrawing_everything() {
        for scale in [1.0, 1.5] {
            let mut next = random(0x9E37_79B9_7F4A_7C15);
            let mut ui =
                Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
            let window = ui.add_window();
            let (w, h) = (f64::from(SIZE.0), f64::from(SIZE.1));
            ui.set_viewport(window, Size::new(w, h) / scale, scale);
            let root = ui.content(window);
            let mut renderer = Renderer::new(SIZE.0, SIZE.1);
            let mut kept = drawn(&ui, window, &mut renderer);
            for frame in 0..1_500 {
                for _ in 0..=next(2) {
                    change(&mut ui, root, &mut next);
                }
                ui.frame(std::time::Duration::ZERO);
                let now = drawn(&ui, window, &mut renderer);
                redraw(&ui, window, &mut renderer, &mut kept);
                if let Some(at) = (0..now.len())
                    .find(|&at| !same(kept[at], now[at]))
                {
                    let stride = usize::from(SIZE.0);
                    let (x, y) = (at % stride, at / stride);
                    panic!(
                        "frame {frame} at {scale}: {x}, {y} is {:?}, \
                         not {:?}; damage {:?}",
                        kept[at],
                        now[at],
                        ui.damage(window)
                    );
                }
            }
        }
    }

    /// So does it while an edge springs back, which squeezes the thumb
    /// even as the content comes to rest within a pixel.
    #[test]
    fn a_springing_edge_is_redrawn_with_its_thumb() {
        let mut h = Harness::new();
        let window = h.window();
        let (w, end) = (f64::from(SIZE.0), 120.0);
        let size = Size::new(w, f64::from(SIZE.1));
        h.ui_mut().set_viewport(window, size, 1.0);
        let list = stretching_list(&mut h);
        h.ui_mut()
            .set_style(list, |s| s.height(px(80.0)).top(px(5.0)));
        h.ui_mut().scroll_to(list, Vec2::new(0.0, end));
        h.frame();
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, 60.0, ScrollPhase::Moved);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        let mut renderer = Renderer::new(SIZE.0, SIZE.1);
        let mut kept = drawn(h.ui(), window, &mut renderer);
        let mut frames = 0;
        while h.ui().next_frame().is_some() {
            redraw(h.ui(), window, &mut renderer, &mut kept);
            let now = drawn(h.ui(), window, &mut renderer);
            assert!(
                kept.iter().zip(&now).all(|(&a, &b)| same(a, b)),
                "frame {frames}, {} past",
                h.ui().stretch(list).y
            );
            h.wait(Duration::from_millis(8));
            frames += 1;
        }
        assert!(frames > 20, "it sprang back over {frames} frames");
    }

    mod bar_css {
        crate::css!(
            ".backed::scrollbar:hover { background: #ff000080; }"
        );
    }

    /// A bar that shows, widens under the pointer and fades away draws
    /// again no more than its thumb, or all of it while it has a track,
    /// and as one comes and goes.
    #[test]
    fn a_bar_that_changes_draws_again_only_what_it_draws() {
        let size = Size::new(f64::from(SIZE.0), f64::from(SIZE.1));
        #[derive(Clone, Copy, PartialEq)]
        enum Track {
            None,
            Always,
            Hovered,
        }
        for track in [Track::None, Track::Always, Track::Hovered] {
            let mut h = Harness::new();
            let window = h.window();
            h.ui_mut().set_viewport(window, size, 1.0);
            let (list, _) = scrolling_list(&mut h);
            match track {
                Track::None => {}
                Track::Always => {
                    h.ui_mut().set_style(list, |s| {
                        s.scrollbar_color(Color::BLACK, Color::BLACK)
                    });
                }
                Track::Hovered => {
                    let class = bar_css::backed;
                    h.ui_mut().set_class(list, class, true);
                }
            }
            h.ui_mut().scroll_to(list, Vec2::new(0.0, 20.0));
            h.frame();
            let mut renderer = Renderer::new(SIZE.0, SIZE.1);
            let mut kept = drawn(h.ui(), window, &mut renderer);
            let port = h.rect(list);
            let (mut frames, mut whole) = (0, 0);
            let mut watch = |h: &mut Harness| {
                while h.ui().next_frame().is_some() {
                    h.wait(Duration::from_millis(16));
                    redraw(h.ui(), window, &mut renderer, &mut kept);
                    let now = drawn(h.ui(), window, &mut renderer);
                    assert!(
                        kept.iter()
                            .zip(&now)
                            .all(|(&a, &b)| same(a, b)),
                        "frame {frames}"
                    );
                    if let Some(area) = h.ui().damage(window).bounds()
                    {
                        let all = area.height() == port.height();
                        let widest = if all { 12.0 } else { 8.0 };
                        assert!(area.width() <= widest, "{area:?}");
                        whole += usize::from(all);
                        frames += 1;
                    }
                }
            };
            h.move_to((port.x1 - 5.0, port.y0 + 24.0));
            watch(&mut h);
            h.move_to((port.x0 + 2.0, port.y0 + 2.0));
            watch(&mut h);
            assert!(frames > 20, "it changed over {frames} frames");
            match track {
                Track::None => assert_eq!(whole, 0),
                Track::Always => assert_eq!(whole, frames),
                Track::Hovered => {
                    assert!(whole > 10 && whole < frames, "{whole}");
                }
            }
        }
    }

    /// A list of ten 20 px rows in a 50 px box at (10, 30).
    fn list(h: &mut Harness) -> (NodeId, Vec<NodeId>) {
        let row = |_| div().height(px(20.0)).background(Color::BLACK);
        let list = h.mount(
            div()
                .position(Position::Absolute)
                .left(px(10.0))
                .top(px(30.0))
                .width(px(40.0))
                .height(px(50.0))
                .overflow(Overflow::Hidden)
                .child((0..10).map(row)),
        );
        h.frame();
        let rows = h.ui().children(list).collect();
        (list, rows)
    }

    #[test]
    fn scrolling_moves_what_is_inside_as_one() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 25.0));
        h.frame();
        let at = Rect::new(10.0, 5.0, 50.0, 25.0);
        assert_eq!(h.rect(rows[0]), at, "scrolled out of view");
        assert_eq!(h.rect(rows[2]), at + Vec2::new(0.0, 40.0));
        let window = h.window();
        let hit = |h: &Harness, y| {
            h.ui().hit_test(window, Point::new(20.0, y))
        };
        assert_eq!(hit(&h, 31.0), Some(rows[1]));
        assert_eq!(hit(&h, 79.0), Some(rows[3]));
        assert_eq!(hit(&h, 20.0), Some(h.root()), "clipped");

        // From then on nothing in it is placed again.
        let placed = |h: &Harness| {
            let ui = h.ui();
            rows.iter()
                .map(|r| ui.places[r.slot()].composed)
                .collect::<Vec<_>>()
        };
        let before = placed(&h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 5.0));
        h.frame();
        assert_eq!(placed(&h), before);
        let shown = Rect::new(10.0, 30.0, 50.0, 80.0);
        assert_eq!(h.ui().damage(window).rects(), [shown]);
        assert_eq!(hit(&h, 31.0), Some(rows[0]));
    }

    #[test]
    fn a_scrolled_list_in_a_scrolled_list_adds_up() {
        let mut h = Harness::new();
        let (outer, _) = list(&mut h);
        let inner = h
            .ui_mut()
            .mount(
                outer,
                div()
                    .height(px(30.0))
                    .overflow(Overflow::Hidden)
                    .child(div().height(px(90.0))),
            )
            .unwrap();
        h.frame();
        let row = h.ui().children(inner).next().unwrap();
        let before = h.rect(row);
        h.ui_mut().scroll_to(inner, Vec2::new(0.0, 7.0));
        // As far as both go: the outer holds 230 px in 50.
        h.ui_mut().scroll_to(outer, Vec2::new(3.0, 180.0));
        h.frame();
        assert_eq!(h.rect(row), before - Vec2::new(0.0, 187.0));

        // Its space goes with it, and another takes its place.
        h.ui_mut().remove(inner).unwrap();
        h.frame();
        let (other, rows) = list(&mut h);
        h.ui_mut().scroll_to(other, Vec2::new(0.0, 1.0));
        h.frame();
        assert_eq!(h.rect(rows[0]).y0, 29.0);
    }

    #[test]
    fn scrolling_is_in_whole_pixels() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        let window = h.window();
        let size = Size::new(200.0, 100.0);
        h.ui_mut().set_viewport(window, size, 1.5);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 1.0));
        h.frame();
        // 1.5 physical pixels, so two.
        assert_eq!(h.rect(rows[0]).y0, 30.0 - 2.0 / 1.5);
        h.ui_mut().set_viewport(window, size, 1.0);
        h.frame();
        assert_eq!(h.rect(rows[0]).y0, 29.0, "at a new scale too");
    }

    // A scrollbar may still be waiting to fade after scrolling stops.
    fn assert_scroll_stopped(h: &Harness) {
        assert!(
            h.ui().motions.running.iter().all(|track| matches!(
                track.what,
                Moves::Pseudo { .. }
            )),
            "scrolling must have stopped"
        );
    }

    /// Ten 20 px rows in a 40 by 50 px box at (10, 30), scrolled by people.
    fn scrolling_list(h: &mut Harness) -> (NodeId, Vec<NodeId>) {
        let (list, rows) = list(h);
        h.ui_mut().set_style(list, |s| s.overflow(Overflow::Auto));
        h.frame();
        (list, rows)
    }

    /// How far what is in `id` shows scrolled, past its ends included;
    /// the offset itself never goes past them.
    fn offset(h: &Harness, id: NodeId) -> Vec2 {
        h.ui().shown_offset(id).unwrap()
    }

    /// How far a wheel's notch scrolls in `id`: three of its lines.
    fn notch(h: &Harness, id: NodeId) -> f64 {
        let text = h.ui().text_style(id).unwrap();
        3.0 * text.font_size * text.line_height
    }

    #[test]
    fn scrolling_goes_as_far_as_the_content_and_its_padding() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(5.0, 1_000.0));
        h.frame();
        // 200 px of rows in 50, and nothing across.
        assert_eq!(offset(&h, list), Vec2::new(0.0, 150.0));
        assert_eq!(h.rect(rows[9]).y1, 80.0);

        // The end padding is scrolled to as well: 220 px in a box
        // still 50 tall, as boxes are sized with their padding.
        h.ui_mut().set_style(list, |s| s.padding(px(10.0)));
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 1_000.0));
        h.frame();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 170.0));
        assert_eq!(h.rect(rows[9]).y1, 70.0);
    }

    #[test]
    fn content_that_shrinks_takes_the_offset_with_it() {
        let mut h = Harness::new();
        let (list, rows) = list(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 150.0));
        h.frame();
        for &row in &rows[5..] {
            h.ui_mut().remove(row).unwrap();
        }
        h.frame();
        // 100 px of rows in 50 now.
        assert_eq!(offset(&h, list), Vec2::new(0.0, 50.0));
        assert_eq!(h.rect(rows[4]).y1, 80.0);

        // Content that grows keeps a reader where they were.
        let row = div().height(px(20.0));
        h.ui_mut().mount(list, row).unwrap();
        h.frame();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 50.0));
    }

    #[test]
    fn the_wheel_scrolls_what_is_under_the_pointer() {
        let mut h = Harness::new();
        let (list, rows) = scrolling_list(&mut h);
        let by = notch(&h, list);
        h.move_to((20.0, 40.0));
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.settle();
        assert!((offset(&h, list).y - by).abs() < 1e-9);
        h.scroll(ScrollDelta::LineDelta(0.0, 1.0));
        h.settle();
        h.scroll(ScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -7.0,
        )));
        h.frame();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 7.0));
        assert_eq!(h.rect(rows[0]).y0, 23.0);

        // Not a box that only clips.
        h.ui_mut().set_style(list, |s| s.overflow(Overflow::Hidden));
        h.frame();
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.settle();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 7.0));
    }

    #[test]
    fn a_notch_glides_and_notches_add_up() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        let by = notch(&h, list);
        h.move_to((20.0, 40.0));
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        // The frame that starts it shows where it starts.
        assert_eq!(offset(&h, list).y, 0.0);
        assert!(h.ui().next_frame().is_some());
        h.wait(Duration::from_millis(16));
        let early = offset(&h, list).y;
        assert!(early > 0.0 && early < by, "{early}");
        // A second notch adds to where it goes.
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.wait(Duration::from_millis(16));
        assert!(offset(&h, list).y > early);
        h.wait(super::super::motion::GLIDE);
        assert!((offset(&h, list).y - 2.0 * by).abs() < 1e-9);
        assert_scroll_stopped(&h);
    }

    #[test]
    fn a_notch_can_jump_instead() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.ui_mut().set_wheel_glides(false);
        let by = notch(&h, list);
        h.move_to((20.0, 40.0));
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        assert!((offset(&h, list).y - by).abs() < 1e-9);
        assert_scroll_stopped(&h);
        // Caught mid-glide, it goes on from what shows.
        h.ui_mut().set_wheel_glides(true);
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        h.wait(Duration::from_millis(16));
        let shown = offset(&h, list).y;
        h.ui_mut().set_wheel_glides(false);
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        assert!((offset(&h, list).y - (shown + by)).abs() < 1e-9);
        assert_scroll_stopped(&h);
    }

    #[test]
    fn pixels_during_a_glide_go_on_from_what_shows() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.move_to((20.0, 40.0));
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        h.wait(Duration::from_millis(16));
        let shown = offset(&h, list).y;
        h.scroll(ScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -5.0,
        )));
        h.frame();
        assert!((offset(&h, list).y - (shown + 5.0)).abs() < 1e-9);
        // The fingers took over: nothing glides on.
        assert_scroll_stopped(&h);
    }

    #[test]
    fn scroll_to_stops_a_glide() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.move_to((20.0, 40.0));
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 3.0));
        h.wait(Duration::from_millis(100));
        assert_eq!(offset(&h, list), Vec2::new(0.0, 3.0));
    }

    #[test]
    fn shift_turns_the_wheel_across() {
        let mut h = Harness::new();
        let wide = div().width(px(400.0)).height(px(10.0));
        let strip = h.mount(
            div()
                .width(px(100.0))
                .height(px(30.0))
                .overflow(Overflow::Auto)
                .child(wide),
        );
        h.frame();
        h.move_to((20.0, 5.0));
        h.hold(Modifiers::SHIFT);
        h.scroll(ScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -40.0,
        )));
        h.frame();
        assert_eq!(offset(&h, strip), Vec2::new(40.0, 0.0));
    }

    /// Fingers moving `by` logical pixels down, `times` times, 10 ms
    /// apart, after coming down; then lifting 10 ms on.
    fn swipe(h: &mut Harness, by: f64, times: usize) {
        let pixels = |y: f64| {
            ScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -y))
        };
        h.scroll_in(pixels(0.0), ScrollPhase::Started);
        for _ in 0..times {
            h.wait(Duration::from_millis(10));
            h.scroll_in(pixels(by), ScrollPhase::Moved);
        }
        h.wait(Duration::from_millis(10));
        h.scroll_in(pixels(0.0), ScrollPhase::Ended);
    }

    #[test]
    fn letting_go_of_a_swipe_coasts_on_to_a_stop() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.move_to((20.0, 40.0));
        swipe(&mut h, 2.0, 3);
        // 1,000 rows' worth would leave the list; this list has 150.
        assert_eq!(offset(&h, list).y, 6.0);
        assert!(h.ui().next_frame().is_some(), "it coasts");
        h.settle();
        // 200 px a second goes on about 32 more.
        let coasted = offset(&h, list).y - 6.0;
        assert!(
            (coasted - 200.0 / 500f64.ln()).abs() < 1.0,
            "{coasted}"
        );

        // Faster, it stops at the end.
        swipe(&mut h, 20.0, 3);
        h.settle();
        assert_eq!(offset(&h, list).y, 150.0);
    }

    #[test]
    fn a_press_or_new_fingers_catch_a_coast() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.move_to((20.0, 40.0));
        swipe(&mut h, 2.0, 3);
        h.frame();
        h.wait(Duration::from_millis(30));
        h.press();
        h.release();
        let caught = offset(&h, list);
        h.settle();
        assert_eq!(offset(&h, list), caught);

        swipe(&mut h, 2.0, 3);
        h.frame();
        h.wait(Duration::from_millis(30));
        let pixels =
            ScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0));
        h.scroll_in(pixels, ScrollPhase::Started);
        let caught = offset(&h, list);
        h.settle();
        assert_eq!(offset(&h, list), caught);
    }

    #[test]
    fn fingers_held_still_before_lifting_dont_coast() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.move_to((20.0, 40.0));
        let pixels = |y: f64| {
            ScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -y))
        };
        h.scroll_in(pixels(0.0), ScrollPhase::Started);
        h.wait(Duration::from_millis(10));
        h.scroll_in(pixels(5.0), ScrollPhase::Moved);
        h.wait(Duration::from_millis(300));
        h.scroll_in(pixels(0.0), ScrollPhase::Ended);
        assert_scroll_stopped(&h);
        assert_eq!(offset(&h, list).y, 5.0);
    }

    #[test]
    fn coasting_can_be_left_to_the_system() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        h.ui_mut().set_coasting(false);
        h.move_to((20.0, 40.0));
        swipe(&mut h, 2.0, 3);
        assert_scroll_stopped(&h);
        // Its momentum is followed as it comes.
        let pixels =
            ScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -4.0));
        h.scroll_in(pixels, ScrollPhase::Momentum);
        h.frame();
        assert_eq!(offset(&h, list).y, 10.0);
    }

    #[test]
    fn a_swipe_moves_only_what_it_first_moved() {
        let mut h = Harness::new();
        let (outer, rows) = scrolling_list(&mut h);
        let inner = h
            .ui_mut()
            .mount(
                outer,
                div()
                    .height(px(30.0))
                    .overflow(Overflow::Auto)
                    .child(div().height(px(40.0))),
            )
            .unwrap();
        h.ui_mut().insert_before(rows[0], inner).unwrap();
        h.frame();
        h.move_to((20.0, 35.0));
        // 12 px in 4 moves: the inner has 10 to give, and keeps the rest.
        swipe(&mut h, 3.0, 4);
        h.settle();
        assert_eq!(offset(&h, inner), Vec2::new(0.0, 10.0));
        assert_eq!(offset(&h, outer), Vec2::ZERO);
    }

    #[test]
    fn what_a_container_has_no_room_for_scrolls_the_one_it_is_in() {
        let mut h = Harness::new();
        let (outer, rows) = scrolling_list(&mut h);
        let inner = h
            .ui_mut()
            .mount(
                outer,
                div()
                    .height(px(30.0))
                    .overflow(Overflow::Auto)
                    .child(div().height(px(40.0))),
            )
            .unwrap();
        h.ui_mut().insert_before(rows[0], inner).unwrap();
        h.frame();
        h.move_to((20.0, 35.0));
        h.scroll(ScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -25.0,
        )));
        h.frame();
        // The inner had 10 px to give; the outer took the rest.
        assert_eq!(offset(&h, inner), Vec2::new(0.0, 10.0));
        assert_eq!(offset(&h, outer), Vec2::new(0.0, 15.0));
    }

    #[test]
    fn keys_scroll_from_what_was_last_pressed() {
        let mut h = Harness::new();
        let (list, rows) = scrolling_list(&mut h);
        let page = 50.0 - notch(&h, list) / 3.0;
        h.click(rows[0]);
        h.key(Key::Named(NamedKey::PageDown));
        h.settle();
        assert_eq!(offset(&h, list), Vec2::new(0.0, page));
        h.key(Key::Named(NamedKey::End));
        h.settle();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 150.0));
        h.key(Key::Named(NamedKey::ArrowUp));
        h.settle();
        assert_eq!(
            offset(&h, list),
            Vec2::new(0.0, 150.0 - notch(&h, list))
        );
        h.hold(Modifiers::SHIFT);
        h.key(Key::Character(" ".into()));
        h.settle();
        let up = 150.0 - notch(&h, list) - page;
        assert_eq!(offset(&h, list), Vec2::new(0.0, up));
        h.key(Key::Named(NamedKey::Home));
        h.settle();
        assert_eq!(offset(&h, list), Vec2::ZERO);
    }

    #[test]
    fn focus_moved_by_keyboard_is_brought_into_view() {
        let mut h = Harness::new();
        let (list, _) = scrolling_list(&mut h);
        let field = |_| div().height(px(20.0)).focusable(true);
        let fields: Vec<_> = (0..4)
            .map(|at| h.ui_mut().mount(list, field(at)).unwrap())
            .collect();
        h.frame();
        h.ui_mut().focus(fields[1]);
        h.key(Key::Named(NamedKey::Tab));
        h.frame();
        // The third is at 240 in the list, 50 tall: its end shows.
        assert_eq!(offset(&h, list), Vec2::new(0.0, 210.0));
        h.hold(Modifiers::SHIFT);
        for _ in 0..2 {
            h.key(Key::Named(NamedKey::Tab));
        }
        h.frame();
        assert_eq!(offset(&h, list), Vec2::new(0.0, 200.0));
    }

    /// Fingers moving `by` logical pixels down, 10 ms after the last.
    fn drag(h: &mut Harness, by: f64, phase: ScrollPhase) {
        h.wait(Duration::from_millis(10));
        let pixels =
            ScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -by));
        h.scroll_in(pixels, phase);
        h.frame();
    }

    /// Checks that an edge let go of, seen `past` its end at each frame,
    /// goes on out as the fingers did, then back, and out no more.
    #[track_caller]
    fn goes_back_once(past: &[f64]) {
        let mut back = false;
        for pair in past.windows(2) {
            let out = pair[1] - pair[0];
            assert!(out.abs() < 12.0, "a jump: {past:?}");
            assert!(!back || out <= 1e-9, "thrown again: {past:?}");
            back |= out < -1e-9;
        }
        assert!(back, "{past:?}");
    }

    /// A list that overscrolls, under the pointer.
    fn stretching_list(h: &mut Harness) -> NodeId {
        let (list, _) = scrolling_list(h);
        h.ui_mut().set_overscroll(true);
        h.move_to((20.0, 40.0));
        list
    }

    /// Fingers moving across too, 10 ms after the last.
    fn drag_both(h: &mut Harness, by: Vec2, phase: ScrollPhase) {
        h.wait(Duration::from_millis(10));
        let by = PhysicalPosition::new(-by.x, -by.y);
        h.scroll_in(ScrollDelta::PixelDelta(by), phase);
        h.frame();
    }

    #[test]
    fn scrolling_back_from_a_stretch_moves_with_the_fingers() {
        for new_gesture in [false, true] {
            let mut h = Harness::new();
            let list = stretching_list(&mut h);
            h.ui_mut().set_coasting(false);
            drag(&mut h, 0.0, ScrollPhase::Started);
            for _ in 0..4 {
                drag(&mut h, -100.0, ScrollPhase::Moved);
            }
            if new_gesture {
                drag(&mut h, 0.0, ScrollPhase::Ended);
                h.wait(Duration::from_millis(30));
                drag(&mut h, 0.0, ScrollPhase::Started);
            }
            let from = offset(&h, list).y;
            assert!(from < -10.0, "{from}");
            // Part of the way, then through the end into the list.
            for by in [5.0, 45.0, 10.0] {
                let before = offset(&h, list).y;
                drag(&mut h, by, ScrollPhase::Moved);
                let moved = offset(&h, list).y - before;
                assert!((moved - by).abs() < 1e-9, "{moved} of {by}");
            }
        }
    }

    #[test]
    fn a_flick_back_from_a_stretch_keeps_its_momentum() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().set_coasting(false);
        drag(&mut h, 0.0, ScrollPhase::Started);
        for _ in 0..6 {
            drag(&mut h, -100.0, ScrollPhase::Moved);
        }
        drag(&mut h, 0.0, ScrollPhase::Ended);
        drag(&mut h, 5.0, ScrollPhase::Started);
        drag(&mut h, 15.0, ScrollPhase::Moved);
        assert!(offset(&h, list).y < 0.0, "lifted still stretched");
        drag(&mut h, 0.0, ScrollPhase::Ended);
        for _ in 0..5 {
            drag(&mut h, 12.0, ScrollPhase::Momentum);
        }
        drag(&mut h, 0.0, ScrollPhase::Ended);
        h.settle();
        assert!((offset(&h, list).y - 60.0).abs() < 1e-9);
    }

    #[test]
    fn a_gestures_first_event_moves_too() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        drag(&mut h, 12.0, ScrollPhase::Started);
        drag(&mut h, 10.0, ScrollPhase::Moved);
        assert_eq!(offset(&h, list).y, 22.0);
    }

    #[test]
    fn a_stray_pixel_across_doesnt_hold_a_flick_down() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        drag(&mut h, 0.0, ScrollPhase::Started);
        let stray = Vec2::new(1.0, 0.0);
        drag_both(&mut h, stray, ScrollPhase::Moved);
        for _ in 0..3 {
            let by = Vec2::new(1.0, 20.0);
            drag_both(&mut h, by, ScrollPhase::Moved);
        }
        assert_eq!(offset(&h, list).y, 60.0);
    }

    #[test]
    fn fingers_pull_past_an_end_by_a_rubber_band() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -20.0, ScrollPhase::Moved);
        // A twentieth of the pull.
        let stretched = offset(&h, list).y;
        assert!((stretched + 1.0).abs() < 1e-9, "{stretched}");
        // Only shown: the offset a program reads stays at the end.
        assert_eq!(h.ui().scroll_offset(list), Some(Vec2::ZERO));
        drag(&mut h, -20.0, ScrollPhase::Moved);
        assert!(offset(&h, list).y < stretched, "it pulls on");
        // Back, it moves with the fingers: 2 to the end, and on.
        drag(&mut h, 40.0, ScrollPhase::Moved);
        assert!((offset(&h, list).y - 38.0).abs() < 1e-9);
    }

    #[test]
    fn letting_go_past_an_end_springs_back() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -30.0, ScrollPhase::Moved);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        let stretched = offset(&h, list).y;
        h.wait(Duration::from_millis(50));
        h.frame();
        let returning = offset(&h, list).y;
        assert!(
            stretched < returning && returning < 0.0,
            "{returning}"
        );
        h.settle();
        assert_eq!(offset(&h, list).y, 0.0);
    }

    #[test]
    fn fingers_grip_an_edge_springing_back() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -30.0, ScrollPhase::Moved);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        h.wait(Duration::from_millis(40));
        h.frame();
        drag(&mut h, 0.0, ScrollPhase::Started);
        let held = offset(&h, list).y;
        assert!(held < 0.0);
        h.settle();
        assert_eq!(offset(&h, list).y, held);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        h.settle();
        assert_eq!(offset(&h, list).y, 0.0);
    }

    #[test]
    fn a_coast_meeting_an_end_runs_past_and_comes_back() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 100.0));
        h.frame();
        // 1,000 px a second, which would coast about 160 more.
        swipe(&mut h, 10.0, 3);
        let mut furthest = 0f64;
        while h.ui().next_frame().is_some() {
            h.wait(Duration::from_secs_f64(1.0 / 60.0));
            h.frame();
            furthest = furthest.max(offset(&h, list).y);
        }
        assert!(furthest > 151.0, "{furthest}");
        assert_eq!(offset(&h, list).y, 150.0);
    }

    #[test]
    fn notches_and_lists_left_as_they_are_dont_overscroll() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.scroll(ScrollDelta::LineDelta(0.0, 1.0));
        h.settle();
        assert_eq!(offset(&h, list).y, 0.0);

        h.ui_mut().set_overscroll(false);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -20.0, ScrollPhase::Moved);
        assert_eq!(offset(&h, list).y, 0.0);
    }

    #[test]
    fn a_gesture_keeps_to_the_axis_it_started_along() {
        let mut h = Harness::new();
        let wide = div().width(px(400.0)).height(px(400.0));
        let both = h.mount(
            div()
                .width(px(100.0))
                .height(px(100.0))
                .overflow(Overflow::Auto)
                .child(wide),
        );
        h.frame();
        h.move_to((20.0, 20.0));
        let pixels = |x: f64, y: f64| {
            ScrollDelta::PixelDelta(PhysicalPosition::new(-x, -y))
        };
        h.scroll_in(pixels(0.0, 0.0), ScrollPhase::Started);
        for (x, y) in [(2.0, 10.0), (6.0, 10.0), (10.0, 4.0)] {
            h.wait(Duration::from_millis(10));
            h.scroll_in(pixels(x, y), ScrollPhase::Moved);
        }
        h.frame();
        assert_eq!(offset(&h, both), Vec2::new(0.0, 24.0));
        h.scroll_in(pixels(0.0, 0.0), ScrollPhase::Ended);
        h.settle();
        assert_eq!(offset(&h, both).x, 0.0, "it coasts down alone");

        // Diagonal from the first, it moves both ways.
        h.scroll_in(pixels(0.0, 0.0), ScrollPhase::Started);
        for (x, y) in [(5.0, 6.0), (10.0, 0.0)] {
            h.wait(Duration::from_millis(10));
            h.scroll_in(pixels(x, y), ScrollPhase::Moved);
        }
        h.wait(Duration::from_millis(300));
        h.scroll_in(pixels(0.0, 0.0), ScrollPhase::Ended);
        h.frame();
        let down = offset(&h, both).y;
        assert_eq!(offset(&h, both), Vec2::new(15.0, down));
    }

    /// A list 50 tall reaching 200 in a page 60 tall reaching 250, the
    /// system's momentum followed, the pointer over the list.
    fn list_in_a_page(h: &mut Harness) -> (NodeId, NodeId) {
        let row = |_| div().height(px(20.0));
        let list = div()
            .height(px(50.0))
            .overflow(Overflow::Auto)
            .child((0..10).map(row));
        let page = h.mount(
            div()
                .width(px(40.0))
                .height(px(60.0))
                .overflow(Overflow::Auto)
                .child(list)
                .child(div().height(px(200.0))),
        );
        h.frame();
        let list = h.ui().children(page).next().unwrap();
        h.ui_mut().set_coasting(false);
        h.move_to((20.0, 20.0));
        (page, list)
    }

    #[test]
    fn the_systems_momentum_moves_what_the_fingers_did_up_to_an_end()
    {
        let mut h = Harness::new();
        let (page, list) = list_in_a_page(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 140.0));
        h.frame();
        swipe(&mut h, 2.0, 3);
        drag(&mut h, 10.0, ScrollPhase::Momentum);
        assert_eq!(offset(&h, list).y, 150.0);
        // What is left of it is dropped, not passed to the page.
        drag(&mut h, 10.0, ScrollPhase::Momentum);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        assert_eq!(offset(&h, page).y, 0.0);
        assert_scroll_stopped(&h);

        // Where it overscrolls, the edge is thrown past and comes back.
        h.ui_mut().set_overscroll(true);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 140.0));
        h.frame();
        swipe(&mut h, 2.0, 3);
        drag(&mut h, 20.0, ScrollPhase::Momentum);
        let mut furthest = 0f64;
        while h.ui().next_frame().is_some() {
            h.wait(Duration::from_secs_f64(1.0 / 60.0));
            h.frame();
            furthest = furthest.max(offset(&h, list).y);
        }
        assert!(furthest > 150.5, "{furthest}");
        assert_eq!(offset(&h, list).y, 150.0);
        assert_eq!(offset(&h, page).y, 0.0);
    }

    #[test]
    fn letting_go_of_a_stretched_edge_drops_the_momentum() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().set_coasting(false);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -30.0, ScrollPhase::Moved);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        let mut past = vec![-offset(&h, list).y];
        for _ in 0..12 {
            drag(&mut h, -10.0, ScrollPhase::Momentum);
            past.push(-offset(&h, list).y);
        }
        goes_back_once(&past);
        h.settle();
        assert_eq!(offset(&h, list).y, 0.0);
    }

    #[test]
    fn a_flick_past_an_end_goes_back_without_a_jump() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().set_coasting(false);
        // Fast, past the top, then the system's momentum, with a stray
        // movement among it as a host may send.
        drag(&mut h, 0.0, ScrollPhase::Started);
        for _ in 0..5 {
            drag(&mut h, -30.0, ScrollPhase::Moved);
        }
        drag(&mut h, 0.0, ScrollPhase::Ended);
        let mut past = vec![-offset(&h, list).y];
        for phase in [
            ScrollPhase::Momentum,
            ScrollPhase::Momentum,
            ScrollPhase::Moved,
            ScrollPhase::Momentum,
        ] {
            drag(&mut h, -20.0, phase);
            past.push(-offset(&h, list).y);
        }
        drag(&mut h, 0.0, ScrollPhase::Ended);
        for _ in 0..60 {
            h.wait(Duration::from_millis(16));
            h.frame();
            past.push(-offset(&h, list).y);
        }
        assert!(past[0] > 5.0, "{past:?}");
        goes_back_once(&past);
        assert_eq!(offset(&h, list).y, 0.0);
        assert!(h.ui().edges.is_empty(), "none left stretched");
    }

    #[test]
    fn momentum_after_a_stretched_edge_is_let_go_never_throws_it() {
        // The system's momentum outlasts the spring, at either end.
        for down in [-1.0, 1.0] {
            let mut h = Harness::new();
            let list = stretching_list(&mut h);
            h.ui_mut().set_coasting(false);
            // 120 to scroll: stretched past 128, a power of two, what
            // shows is rounded, and less the stretch isn't quite 120.
            h.ui_mut().set_style(list, |s| s.height(px(80.0)));
            h.frame();
            let end = if down > 0.0 { 120.0 } else { 0.0 };
            h.ui_mut().scroll_to(list, Vec2::new(0.0, end));
            h.frame();
            drag(&mut h, 0.0, ScrollPhase::Started);
            for _ in 0..5 {
                drag(&mut h, 31.7 * down, ScrollPhase::Moved);
            }
            drag(&mut h, 0.0, ScrollPhase::Ended);
            let mut past = vec![(offset(&h, list).y - end) * down];
            assert!(past[0] > 5.0, "{past:?}");
            for i in 0..80 {
                let by = 40.0 * 0.95f64.powi(i);
                drag(&mut h, by * down, ScrollPhase::Momentum);
                past.push((offset(&h, list).y - end) * down);
            }
            goes_back_once(&past);
            h.settle();
            assert!((offset(&h, list).y - end).abs() < 1e-9);
        }
    }

    #[test]
    fn momentum_dropped_at_an_end_never_reaches_the_page() {
        let mut h = Harness::new();
        let (page, list) = list_in_a_page(&mut h);
        h.ui_mut().scroll_to(list, Vec2::new(0.0, 140.0));
        h.frame();
        swipe(&mut h, 2.0, 3);
        // Longer than a gesture without a scroll lasts.
        for _ in 0..30 {
            drag(&mut h, 10.0, ScrollPhase::Momentum);
        }
        assert_eq!(offset(&h, list).y, 150.0);
        assert_eq!(offset(&h, page).y, 0.0);
    }

    #[test]
    fn fingers_coming_down_again_hold_the_edge_until_they_lift() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().set_coasting(false);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -40.0, ScrollPhase::Moved);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        drag(&mut h, 0.0, ScrollPhase::Started);
        let held = offset(&h, list).y;
        assert!(held < 0.0);
        h.wait(Duration::from_secs(1));
        h.frame();
        assert_eq!(offset(&h, list).y, held, "held, it doesn't move");
        assert_scroll_stopped(&h);
        drag(&mut h, 0.0, ScrollPhase::Ended);
        h.settle();
        assert_eq!(offset(&h, list).y, 0.0);
        assert!(h.ui().edges.is_empty());
    }

    #[test]
    fn nothing_to_scroll_across_doesnt_stretch_across() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        let across = |x: f64| {
            ScrollDelta::PixelDelta(PhysicalPosition::new(-x, 0.0))
        };
        h.scroll_in(across(0.0), ScrollPhase::Started);
        h.wait(Duration::from_millis(10));
        h.scroll_in(across(-30.0), ScrollPhase::Moved);
        h.frame();
        assert_eq!(offset(&h, list), Vec2::ZERO);
        // Down still stretches.
        drag(&mut h, 0.0, ScrollPhase::Ended);
        drag(&mut h, 0.0, ScrollPhase::Started);
        drag(&mut h, -30.0, ScrollPhase::Moved);
        assert!(offset(&h, list).y < 0.0);
    }

    #[test]
    fn the_offset_stays_exactly_at_the_end_past_it() {
        let mut h = Harness::new();
        let list = stretching_list(&mut h);
        h.ui_mut().set_coasting(false);
        // A length whose end, plus a stretch, rounds short taken away.
        h.ui_mut().set_style(list, |s| s.height(px(136.8)));
        h.frame();
        let end = h.ui().scroll_range(list).y;
        h.ui_mut().scroll_to(list, Vec2::new(0.0, end));
        h.frame();
        drag(&mut h, 0.0, ScrollPhase::Started);
        let mut rounds = false;
        for _ in 0..40 {
            drag(&mut h, 37.7, ScrollPhase::Moved);
            let offset = h.ui().scroll_offset(list).unwrap();
            assert_eq!(offset, Vec2::new(0.0, end));
            let stretch = h.ui().stretch(list).y;
            rounds |= (end + stretch) - stretch != end;
        }
        assert!(rounds, "what showed, less the stretch, would round");
    }
}
