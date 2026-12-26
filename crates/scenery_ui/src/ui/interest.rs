//! Interest: what shows while the pointer rests on a node or the keyboard
//! has it, as a tooltip does. The web's "interest invokers"
//! (`interestfor`), as Open UI has them.
//!
//! A node with [`interest_for`](crate::NodeBuilder::interest_for) is the source,
//! and the node it names the target. Input only notes that hover or focus
//! changed; the next frame works out who gained or lost attention, as a
//! delay counts from a frame's time.

use std::time::Duration;

use kurbo::Point;

use super::Ui;
use super::input::PointerKey;
use crate::event::{InterestEvent, Payload};
use crate::flags::Flags;
use crate::node::NodeId;
use crate::style::BoxStyle;
use ui_events::pointer::PointerType;

/// What `interest-delay-start: normal` is, in seconds: Chromium's.
const STARTS_AFTER: f64 = 0.25;

/// What `interest-delay-end: normal` is.
const ENDS_AFTER: f64 = 0.15;

/// How long a touch rests on a source to show interest: about what
/// Android and iOS take for a long press.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// How far a touch may stray while it does, in logical pixels.
const STRAY: f64 = 10.0;

/// A source that has interest.
struct Shown {
    source: NodeId,
    target: NodeId,
    /// Whether interest is what opened the target, and so closes it.
    opened: bool,
    /// Whether it was asked for with a long press, and so isn't lost as
    /// attention goes elsewhere.
    explicit: bool,
    /// Whether the pointer or the keyboard is at the source or target.
    held: bool,
    /// When it is lost, unless attention comes back.
    ends: Option<Duration>,
}

/// A touch resting on a source.
struct LongPress {
    key: PointerKey,
    source: NodeId,
    from: Point,
    /// When it shows interest, once a frame has started the time.
    at: Option<Duration>,
    /// Whether it did: its release is then no click.
    done: bool,
}

/// Who has interest, and who is about to.
#[derive(Default)]
pub(super) struct Interests {
    /// Whether any node was ever a source: if not, there is nothing to
    /// work out.
    used: bool,
    /// Whether attention may have moved since the last frame.
    moved: bool,
    /// The sources the pointers are on, and the one the keyboard is.
    hovered: Vec<NodeId>,
    focused: Vec<NodeId>,
    /// Those that will have interest, and when.
    starting: Vec<(NodeId, Duration)>,
    shown: Vec<Shown>,
    press: Option<LongPress>,
    /// What was given focus back as a popover closed, which doesn't show
    /// it again.
    refocused: Option<NodeId>,
}

impl Interests {
    /// Notes that the pointer, focus, or what is open may have moved.
    pub(super) fn attention_moved(&mut self) {
        self.moved |= self.used;
    }

    /// Notes that some node is a source now, or of another target.
    pub(super) fn sources_changed(&mut self) {
        self.used = true;
        self.moved = true;
    }

    /// Whether the next frame has attention to work out.
    pub(super) fn is_waiting(&self) -> bool {
        self.moved
    }

    /// When interest next starts or ends by itself.
    pub(super) fn next(&self) -> Option<Duration> {
        let starts = self.starting.iter().map(|&(_, at)| at);
        let ends = self.shown.iter().filter_map(|shown| shown.ends);
        let press = self.press.iter().filter(|press| !press.done);
        starts.chain(ends).chain(press.filter_map(|p| p.at)).min()
    }
}

/// When a delay of `seconds` from `now` is over; `None` if never.
fn after(now: Duration, seconds: f64) -> Option<Duration> {
    now.checked_add(Duration::try_from_secs_f64(seconds).ok()?)
}

/// `interest-delay-start`, in seconds.
fn start_delay(style: &BoxStyle) -> f64 {
    style.interest_delay_start.unwrap_or(STARTS_AFTER)
}

/// `interest-delay-end`, in seconds.
fn end_delay(style: &BoxStyle) -> f64 {
    style.interest_delay_end.unwrap_or(ENDS_AFTER)
}

// Who is what.

impl Ui {
    /// The node that interest in `id` shows, if any.
    pub(super) fn interest_of(&self, id: NodeId) -> Option<NodeId> {
        let target =
            self.access[id.slot()].as_deref()?.related().interest?;
        (target != id && self.contains(target)).then_some(target)
    }

    /// Whether interest in `id` shows something: CSS's `[interestfor]`.
    pub(super) fn has_interest_for(&self, id: NodeId) -> bool {
        self.has_tooltip(id)
            || self.access[id.slot()].as_deref().is_some_and(
                |access| access.related().interest.is_some(),
            )
    }

    /// Lists the sources `at` is on: itself and what it is in, up to what
    /// is open over the rest. So a menu's items don't show the tooltip of
    /// the button the menu is in.
    fn sources_at(&self, at: Option<NodeId>, out: &mut Vec<NodeId>) {
        let mut at = at.filter(|&id| self.contains(id));
        while let Some(id) = at {
            if (self.interest_of(id).is_some()
                || self.has_tooltip(id))
                && !out.contains(&id)
            {
                out.push(id);
            }
            if self.is_on_top(id) {
                return;
            }
            at = self.parent(id);
        }
    }

    /// Whether `from` is in `node`, or in what was opened or shows
    /// interest from something in it, however far down.
    fn leads_to(&self, from: NodeId, node: NodeId) -> bool {
        let mut left = vec![from];
        let mut seen = Vec::new();
        while let Some(from) = left.pop() {
            let mut at = Some(from);
            while let Some(id) = at {
                if id == node {
                    return true;
                }
                let interest =
                    self.interests.shown.iter().filter_map(|shown| {
                        (shown.target == id).then_some(shown.source)
                    });
                for source in interest.chain(self.source_of(id)) {
                    if !seen.contains(&source) {
                        seen.push(source);
                        left.push(source);
                    }
                }
                at = self.parent(id);
            }
        }
        false
    }

    /// Whether the pointer or the keyboard is at `source` or `target`.
    fn is_attended(&self, source: NodeId, target: NodeId) -> bool {
        self.hovering().any(|id| {
            self.leads_to(id, source) || self.leads_to(id, target)
        }) || self.windows.iter().filter_map(|w| w.focus).any(|id| {
            self.leads_to(id, target)
                || (self.shows_focus(id) && self.leads_to(id, source))
        })
    }

    /// The deepest node each pointer hovers. A touch hovers nothing.
    fn hovering(&self) -> impl Iterator<Item = NodeId> {
        self.input.pointers.iter().filter_map(|p| p.hover)
    }

    /// Whether `id` has focus from the keyboard: a press on a button
    /// leaves focus on it, which isn't interest in it.
    fn shows_focus(&self, id: NodeId) -> bool {
        self.flags(id)
            .is_some_and(|f| f.contains(Flags::FOCUS_VISIBLE))
    }
}

// What happens.

impl Ui {
    /// Has sources gain and lose interest as their time comes.
    pub(super) fn follow_interest(&mut self) {
        if !self.interests.used {
            return;
        }
        if std::mem::take(&mut self.interests.moved) {
            self.forget_interest();
            self.find_interest();
        }
        let now = self.clock.now();
        if let Some(press) = &mut self.interests.press {
            press.at.get_or_insert(now + LONG_PRESS);
        }
        // The old before the new, so one that takes over finds it gone.
        while let Some(at) =
            self.interests.shown.iter().rposition(|shown| {
                shown.ends.is_some_and(|e| e <= now)
            })
        {
            // A handler may refuse, until attention comes and goes again.
            self.interests.shown[at].ends = None;
            let source = self.interests.shown[at].source;
            self.lose_interest(source, false);
        }
        // What is around another first, or its hint would close that one's.
        while let Some(at) = self
            .interests
            .starting
            .iter()
            .position(|&(_, at)| at <= now)
        {
            let (source, _) = self.interests.starting.remove(at);
            self.show_interest(source, false);
        }
        if let Some(press) = &mut self.interests.press
            && !press.done
            && press.at.is_some_and(|at| at <= now)
        {
            press.done = true;
            let source = press.source;
            self.show_interest(source, true);
        }
    }

    /// Lets go of interest whose source or target went, or is another
    /// now, without telling anything.
    fn forget_interest(&mut self) {
        while let Some(at) =
            self.interests.shown.iter().position(|shown| {
                !self.contains(shown.source)
                    || self.interest_of(shown.source)
                        != Some(shown.target)
            })
        {
            let shown = self.interests.shown.remove(at);
            self.end_interest(&shown);
        }
    }

    /// Works out who the pointers and the keyboard are on now, and starts
    /// the time of those that they came to or left.
    fn find_interest(&mut self) {
        let now = self.clock.now();
        let mut hovered = Vec::new();
        for id in self.hovering().collect::<Vec<_>>() {
            self.sources_at(Some(id), &mut hovered);
        }
        let mut focused = Vec::new();
        let mut quiet = false;
        for window in &self.windows {
            let focus = window.focus.filter(|&f| self.shows_focus(f));
            self.sources_at(focus, &mut focused);
            quiet |=
                focus.is_some() && focus == self.interests.refocused;
        }
        self.interests.refocused = None;

        let came_over = hovered
            .iter()
            .filter(|id| !self.interests.hovered.contains(id));
        let came_to = focused.iter().filter(|id| {
            !quiet && !self.interests.focused.contains(id)
        });
        let mut starting: Vec<_> =
            came_over.chain(came_to).copied().collect();
        starting.dedup();
        for source in starting.into_iter().rev() {
            let has = |id: &NodeId| *id == source;
            if self.interests.shown.iter().any(|s| has(&s.source))
                || self.interests.starting.iter().any(|(s, _)| has(s))
            {
                continue;
            }
            let delay = start_delay(self.shown_box(source.slot()));
            if let Some(at) = after(now, delay) {
                self.interests.starting.push((source, at));
            }
        }
        self.interests.starting.retain(|(source, _)| {
            hovered.contains(source) || focused.contains(source)
        });
        self.interests.hovered = hovered;
        self.interests.focused = focused;

        for at in 0..self.interests.shown.len() {
            let shown = &self.interests.shown[at];
            if shown.explicit {
                continue;
            }
            let (source, was) = (shown.source, shown.held);
            let held = self.is_attended(source, shown.target);
            if held == was {
                continue;
            }
            let delay = end_delay(self.shown_box(source.slot()));
            let shown = &mut self.interests.shown[at];
            shown.held = held;
            shown.ends = (!held).then(|| after(now, delay)).flatten();
        }
    }

    /// Open UI's "show interest": tells the target, and opens it if it is
    /// a popover, unless a handler prevents that.
    fn show_interest(&mut self, source: NodeId, explicit: bool) {
        if !self.contains(source) {
            return;
        }
        let Some(target) = self
            .interest_of(source)
            .or_else(|| self.make_tooltip(source))
        else {
            return;
        };
        let shown = &mut self.interests.shown;
        if let Some(shown) =
            shown.iter_mut().find(|shown| shown.source == source)
        {
            shown.explicit |= explicit;
            return;
        }
        // A target has interest from one source at a time.
        if let Some(before) =
            shown.iter().find(|shown| shown.target == target)
        {
            let before = before.source;
            self.lose_interest(before, true);
        }
        let event = InterestEvent::Shown { source };
        let reply =
            self.dispatch_alone_to(target, Payload::Interest(event));
        if reply.default_prevented
            || self.interest_of(source) != Some(target)
        {
            return;
        }
        self.interests.shown.push(Shown {
            source,
            target,
            opened: false,
            explicit,
            held: true,
            ends: None,
        });
        self.set_interest(source, Flags::INTEREST_SOURCE, true);
        self.set_interest(target, Flags::INTEREST_TARGET, true);
        if !self.is_open(target) && self.is_popover(target) {
            let opened = self.open_popup(target, Some(source), true);
            if let Some(shown) = self
                .interests
                .shown
                .iter_mut()
                .find(|shown| shown.source == source)
            {
                shown.opened = opened;
            }
        }
        // It may be that the pointer left while the time ran out.
        self.interests.moved = true;
    }

    /// Open UI's "lose interest": tells the target, and closes what
    /// interest opened. A handler can keep it, unless it is `final`.
    fn lose_interest(&mut self, source: NodeId, is_final: bool) {
        let Some(target) = self
            .interests
            .shown
            .iter()
            .find(|shown| shown.source == source)
            .map(|shown| shown.target)
        else {
            return;
        };
        let event = InterestEvent::Lost { source };
        let reply =
            self.dispatch_alone_to(target, Payload::Interest(event));
        if reply.default_prevented && !is_final {
            return;
        }
        // The handler may have closed it, which loses interest too.
        let shown = &mut self.interests.shown;
        if let Some(at) =
            shown.iter().position(|shown| shown.source == source)
        {
            let shown = shown.remove(at);
            self.end_interest(&shown);
        }
    }

    /// Has the nodes of `shown`, which is no longer listed, as they were
    /// before it.
    fn end_interest(&mut self, shown: &Shown) {
        self.set_interest(
            shown.source,
            Flags::INTEREST_SOURCE,
            false,
        );
        self.set_interest(
            shown.target,
            Flags::INTEREST_TARGET,
            false,
        );
        if shown.opened && self.contains(shown.target) {
            self.close_popup(shown.target, true, true);
        }
    }

    fn set_interest(&self, id: NodeId, flag: Flags, on: bool) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        if on {
            node.insert_flags(flag);
        } else {
            node.remove_flags(flag);
        }
        self.states_changed(id, flag);
    }

    /// Has the popover `id`, which closed, lose the interest it had, and
    /// that it was about to: it was just told to go.
    pub(super) fn popover_closed(&mut self, id: NodeId) {
        let mut starting =
            std::mem::take(&mut self.interests.starting);
        starting.retain(|&(s, _)| self.interest_of(s) != Some(id));
        self.interests.starting = starting;
        let shown = &mut self.interests.shown;
        if let Some(shown) = shown.iter_mut().find(|s| s.target == id)
        {
            shown.opened = false;
            let source = shown.source;
            self.lose_interest(source, true);
        }
    }

    /// Has the popover `id` stay open once interest is lost, as its
    /// source was clicked.
    pub(super) fn keep_open(&mut self, id: NodeId) {
        let shown = self.interests.shown.iter_mut();
        for shown in shown.filter(|shown| shown.target == id) {
            shown.opened = false;
        }
    }

    /// Notes that `id` was given focus back.
    pub(super) fn focus_returned(&mut self, id: NodeId) {
        if self.interests.used {
            self.interests.refocused = Some(id);
        }
    }

    /// Has everything lose interest, as Escape was pressed. Returns
    /// whether that closed anything: Escape then closes nothing else.
    pub(super) fn escape_interest(&mut self) -> bool {
        self.interests.starting.clear();
        let mut closed = false;
        while let Some(shown) = self.interests.shown.last() {
            let source = shown.source;
            closed |= shown.opened;
            self.lose_interest(source, true);
        }
        closed
    }
}

// Touches.

impl Ui {
    /// Starts a long press, if pointer `key`, a touch that just came down
    /// on `under`, is on a source.
    pub(super) fn start_long_press(
        &mut self,
        key: PointerKey,
        under: Option<NodeId>,
    ) {
        if !self.interests.used || key.1 != PointerType::Touch {
            return;
        }
        let mut sources = Vec::new();
        self.sources_at(under, &mut sources);
        let from = self.pointer(key).map(|p| p.point);
        self.interests.press =
            sources.first().zip(from).map(|(&source, from)| {
                LongPress {
                    key,
                    source,
                    from,
                    at: None,
                    done: false,
                }
            });
        self.interests.attention_moved();
    }

    /// Calls the long press off if its touch strayed.
    pub(super) fn move_long_press(&mut self, key: PointerKey) {
        let Some(at) = self.pointer(key).map(|p| p.point) else {
            return;
        };
        self.interests.press.take_if(|press| {
            press.key == key
                && !press.done
                && press.from.distance(at) > STRAY
        });
    }

    /// Ends the long press of `key`. Returns whether it was one.
    pub(super) fn end_long_press(&mut self, key: PointerKey) -> bool {
        self.interests
            .press
            .take_if(|press| press.key == key)
            .is_some_and(|press| press.done)
    }
}
