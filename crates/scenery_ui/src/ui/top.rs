//! The top layer: the popovers and dialogs that are open, over the rest
//! of their window.
//!
//! Nothing moves in the tree. Each window lists what is open in the order
//! it opened, and what is in that list is laid out in the window, painted
//! and found by a point after everything else, and free of what clips or
//! scrolls the nodes it is in. Styles, events and focus go by the tree.
//!
//! What opens and closes what follows HTML: its popover and dialog
//! algorithms are named where they are followed.

use hashbrown::HashMap;

use super::backdrop::Backdrop;
use super::cascade::Matched;
use super::motion::Moves;
use super::transition::timing_for;
use super::{Ui, user_agent};
use crate::event::Payload;
use crate::flags::Flags;
use crate::node::NodeId;
use crate::popup::{ClosedBy, Kind, Popover, PopoverTargetAction};
use crate::style::{
    AnimatedValue, BoxStyle, Position, Property, TransitionBehavior,
};
use scenery_ui_style::{Named, State, Tag};

/// How many times in one frame opening or closing something may have a
/// handler ask for more. Past it the rest wait for the next frame, so two
/// that open each other for ever don't stop the window.
const ROUNDS: usize = 20;

/// A node in a window's top layer: open, or closed and staying until its
/// `overlay` transition ends.
pub(super) struct Entry {
    pub(super) node: NodeId,
    kind: Kind,
    /// What was used to open it, if a node was.
    source: Option<NodeId>,
    /// What had focus when it opened.
    previous_focus: Option<NodeId>,
    /// Its `::backdrop`, once a frame has worked it out.
    pub(super) backdrop: Backdrop,
}

/// What a press may close, looked at again when it is released.
#[derive(Clone, Copy, PartialEq)]
struct Pressed {
    /// The popover it was in, or on what opens.
    popover: Option<NodeId>,
    /// The dialog it was in, and not on the backdrop of.
    dialog: Option<NodeId>,
}

/// What the popovers and dialogs of every window share.
#[derive(Default)]
pub(super) struct TopLayer {
    /// The nodes that can open, open or not.
    kinds: HashMap<NodeId, Kind>,
    /// Those to open or close in the next frame, and whether to tell
    /// them.
    wanted: Vec<(NodeId, bool, bool)>,
    /// Those that opened, and have yet to be given focus.
    focusing: Vec<NodeId>,
    /// Those whose style was worked out, and their backdrop's not yet.
    pub(super) restyled: Vec<NodeId>,
    /// The nodes that say to assistive technology how they relate to
    /// others.
    related: Vec<NodeId>,
    pressed: Option<Pressed>,
}

impl TopLayer {
    /// Whether the next frame has something to open or close.
    pub(super) fn is_waiting(&self) -> bool {
        !self.wanted.is_empty() || !self.focusing.is_empty()
    }
}

/// What `flags` say of a node that can open, as CSS's pseudo-classes.
pub(super) fn state(flags: Flags) -> State {
    if !flags.contains(Flags::OPEN) {
        State::NONE
    } else if !flags.intersects(Flags::DIALOG | Flags::POPOVER) {
        // A select, which its picker being open makes so.
        State::OPEN
    } else if flags.contains(Flags::DIALOG) {
        State::OPEN | State::MODAL
    } else {
        State::POPOVER_OPEN
    }
}

// Opening and closing.

impl Ui {
    /// Opens the popover or dialog `id`, over everything in its window.
    /// Returns whether it is open now: it must be live, in a window and
    /// made as a [popover](crate::Div::popover) or a
    /// [dialog](crate::dialog()).
    ///
    /// Opening one closes the popovers that don't stay open beside it: see
    /// [`Popover`]. Its style resolves in the next [`frame`](Self::frame),
    /// which also moves focus into it, if it takes it.
    pub fn show_popover(&mut self, id: NodeId) -> bool {
        self.open_popup(id, None, true)
    }

    /// Opens the popover or dialog `id` as [`show_popover`](Self::show_popover)
    /// does, from `source`: what it is placed beside, as if a click on that
    /// had opened it. HTML's `showPopover({ source })`.
    pub fn show_popover_from(
        &mut self,
        id: NodeId,
        source: NodeId,
    ) -> bool {
        self.open_popup(id, Some(source), true)
    }

    /// Closes the popover or dialog `id`, and those opened from it, and
    /// gives focus back to what had it before if it was in it. Returns
    /// whether `id` is live.
    ///
    /// It is out of sight in the next [`frame`](Self::frame), or once its
    /// transitions of `display` and `overlay` end. A dialog isn't sent
    /// `on_cancel`, which is for what a person closes.
    pub fn hide_popover(&mut self, id: NodeId) -> bool {
        self.close_popup(id, true, true);
        self.contains(id)
    }

    /// Makes `id`, just made, one that can open as `kind`.
    pub(super) fn add_popup(&mut self, id: NodeId, kind: Kind) {
        self.top.kinds.insert(id, kind);
        if let Some(node) = self.nodes.get(id.0) {
            node.insert_flags(match kind {
                Kind::Popover(_) => Flags::POPOVER,
                Kind::Dialog(_) => Flags::DIALOG,
            });
        }
    }

    /// Has the next frame open or close `id`, telling it if `tell`.
    pub(crate) fn want_open(
        &mut self,
        id: NodeId,
        open: bool,
        tell: bool,
    ) {
        self.top.wanted.push((id, open, tell));
    }

    /// Opens and closes what was asked for since the last frame, and what
    /// that leads to.
    pub(super) fn open_wanted(&mut self) {
        for _ in 0..ROUNDS {
            if self.top.wanted.is_empty() {
                return;
            }
            for (id, open, tell) in
                std::mem::take(&mut self.top.wanted)
            {
                if open {
                    self.open_popup(id, None, tell);
                } else {
                    self.close_popup(id, true, tell);
                }
            }
            #[cfg(feature = "reactive")]
            self.follow_signals();
        }
    }

    /// The popover that a click on `id` opens and closes, if it does.
    pub(super) fn popover_of(&self, id: NodeId) -> Option<NodeId> {
        let popover =
            self.access[id.slot()].as_deref()?.related().popover?;
        self.top.kinds.contains_key(&popover).then_some(popover)
    }

    /// The popover that a click on `target` opens and closes, and the node
    /// it is on that does so: the nearest one that a click is for.
    pub(super) fn popover_toggled(
        &self,
        target: NodeId,
    ) -> Option<(NodeId, NodeId)> {
        let source = self.nearest(Some(target), |ui, id| {
            ui.popover_of(id).is_some()
                || (ui.is_clickable(id)
                    && ui.flags(id).is_some_and(|f| {
                        f.contains(Flags::FOCUSABLE)
                    }))
        })?;
        let popover = self.popover_of(source)?;
        // One in what opens it isn't closed by a click in itself.
        let within = self.is_below(Some(target), popover)
            && self.is_below(Some(popover), source);
        (!within).then_some((popover, source))
    }

    /// Opens `id`, or closes it if it is open, as `source` was used to
    /// and its action has it.
    pub(super) fn toggle_popup(
        &mut self,
        id: NodeId,
        source: NodeId,
    ) {
        let access = self.access[source.slot()].as_deref();
        let action = access.map(|a| a.related().action);
        let shows = action != Some(PopoverTargetAction::Hide);
        let hides = action != Some(PopoverTargetAction::Show);
        match (self.is_open(id), shows, hides) {
            (true, _, true) => self.close_popup(id, true, true),
            (true, _, false) => self.keep_open(id),
            (false, true, _) => {
                self.open_popup(id, Some(source), true);
            }
            (false, false, _) => {}
        }
    }

    /// What was used to open `id`, if a node was: its "invoker" in HTML,
    /// and CSS's "implicit anchor element".
    pub(super) fn source_of(&self, id: NodeId) -> Option<NodeId> {
        let mut top = self.windows.iter().flat_map(|w| &w.top);
        top.find(|entry| entry.node == id)?.source
    }

    /// Whether `id` opens as a hint, which HTML takes for a tooltip.
    pub(super) fn is_hint(&self, id: NodeId) -> bool {
        self.is_popover(id)
            && self.top.kinds.get(&id)
                == Some(&Kind::Popover(Popover::Hint))
    }

    pub(super) fn is_popover(&self, id: NodeId) -> bool {
        self.flags(id).is_some_and(|f| f.contains(Flags::POPOVER))
    }

    pub(super) fn is_open(&self, id: NodeId) -> bool {
        self.flags(id).is_some_and(|f| f.contains(Flags::OPEN))
    }

    /// HTML's "show popover", and "show a modal dialog".
    pub(super) fn open_popup(
        &mut self,
        id: NodeId,
        source: Option<NodeId>,
        tell: bool,
    ) -> bool {
        let Some(&kind) = self.top.kinds.get(&id) else {
            return false;
        };
        if self.is_open(id) {
            return true;
        }
        let Some(window) = self.window_of(id) else {
            return false;
        };
        let around = self.popover_around(window, id, source);
        match kind {
            Kind::Popover(Popover::Manual) => {}
            Kind::Popover(Popover::Hint) => {
                self.close_until(window, around, |kind| {
                    kind == Kind::Popover(Popover::Hint)
                });
            }
            _ => self.close_until(window, around, Kind::is_light),
        }
        // What was told of that may have done anything.
        let Some(window) = self.window_of(id) else {
            return false;
        };
        if self.is_open(id) {
            return true;
        }
        let state = &mut self.windows[window];
        let previous_focus = state.focus;
        // One still on its way out goes on from how it looks.
        let leaving = state.top.iter().position(|e| e.node == id);
        let backdrop = leaving
            .map(|at| state.top.remove(at).backdrop)
            .unwrap_or_default();
        state.top.push(Entry {
            node: id,
            kind,
            source: source.filter(|&source| source != id),
            previous_focus,
            backdrop,
        });
        if let Some(node) = self.nodes.get(id.0) {
            node.insert_flags(Flags::OPEN | Flags::TOP_LAYER);
        }
        self.popup_changed(window, id);
        self.top.focusing.push(id);
        if matches!(kind, Kind::Dialog(_)) {
            // What is behind it is out of reach from now on.
            self.drop_unreachable();
        }
        if tell {
            self.dispatch_alone_to(id, Payload::Toggle(true));
        }
        self.is_open(id)
    }

    /// HTML's "hide popover", and "close the dialog": gives focus back if
    /// `refocus`, and tells `id` if `tell`.
    pub(super) fn close_popup(
        &mut self,
        id: NodeId,
        refocus: bool,
        tell: bool,
    ) {
        if !self.is_open(id) {
            return;
        }
        let Some(window) = self.window_of(id) else {
            return;
        };
        self.close_nested(window, id);
        let (true, Some(window)) =
            (self.is_open(id), self.window_of(id))
        else {
            return;
        };
        let Some(entry) =
            self.windows[window].top.iter().find(|e| e.node == id)
        else {
            return;
        };
        let (kind, previous) = (entry.kind, entry.previous_focus);
        if let Some(node) = self.nodes.get(id.0) {
            node.remove_flags(Flags::OPEN);
        }
        self.top.focusing.retain(|&opened| opened != id);
        self.popup_changed(window, id);
        let is_dialog = matches!(kind, Kind::Dialog(_));
        let focus = self.windows[window].focus;
        if refocus
            && let Some(previous) = previous
            && (is_dialog || self.is_below(focus, id))
        {
            self.focus(previous);
            self.focus_returned(previous);
        }
        if tell {
            self.dispatch_alone_to(id, Payload::Toggle(false));
        }
        self.popover_closed(id);
    }

    /// Closes the popovers opened from `id`, which is about to close:
    /// those over it, if it closes when another opens, and those in it.
    fn close_nested(&mut self, window: usize, id: NodeId) {
        let kind = self.top.kinds.get(&id);
        if kind.is_some_and(|kind| kind.is_light()) {
            self.close_until(window, Some(id), Kind::is_light);
        }
        self.close_all(window, |ui, entry| {
            entry.kind.is_light()
                && entry.node != id
                && ui.is_below(Some(entry.node), id)
        });
    }

    /// HTML's "hide all popovers until": closes the open ones that
    /// `closes` picks and that opened after `last`, or all of them.
    fn close_until(
        &mut self,
        window: usize,
        last: Option<NodeId>,
        closes: impl Fn(Kind) -> bool,
    ) {
        self.close_all(window, |ui, entry| {
            let top = &ui.windows[window].top;
            let at = |id| top.iter().position(|e| e.node == id);
            closes(entry.kind)
                && last.is_none_or(|last| at(last) < at(entry.node))
        });
    }

    /// Closes each open one that `closes` picks, the last opened first.
    fn close_all(
        &mut self,
        window: usize,
        closes: impl Fn(&Self, &Entry) -> bool,
    ) {
        // Looked for again each time, as closing one tells handlers.
        let mut closed = Vec::new();
        while let Some(id) = self.windows[window]
            .top
            .iter()
            .rev()
            .find(|entry| {
                self.is_open(entry.node)
                    && !closed.contains(&entry.node)
                    && closes(self, entry)
            })
            .map(|entry| entry.node)
        {
            closed.push(id);
            self.close_popup(id, false, true);
        }
    }

    /// HTML's "topmost popover ancestor": the open one that `id`, opened
    /// by `source`, is opened from, by being in it or by `source` being.
    fn popover_around(
        &self,
        window: usize,
        id: NodeId,
        source: Option<NodeId>,
    ) -> Option<NodeId> {
        let light = |id: Option<NodeId>| {
            self.nearest(id, |ui, id| {
                ui.is_open(id)
                    && ui
                        .top
                        .kinds
                        .get(&id)
                        .is_some_and(|kind| kind.is_light())
            })
        };
        self.last_opened(
            window,
            [light(self.parent(id)), light(source)],
        )
    }

    /// The nearest of `id` and what it is in that `is` picks.
    fn nearest(
        &self,
        id: Option<NodeId>,
        is: impl Fn(&Self, NodeId) -> bool,
    ) -> Option<NodeId> {
        std::iter::successors(id, |&id| self.parent(id))
            .find(|&id| is(self, id))
    }

    /// Which of `these` opened last.
    fn last_opened(
        &self,
        window: usize,
        these: [Option<NodeId>; 2],
    ) -> Option<NodeId> {
        let top = &self.windows[window].top;
        these
            .into_iter()
            .flatten()
            .max_by_key(|id| top.iter().position(|e| e.node == *id))
    }

    /// Has what `id` opening or closing changes worked out again.
    fn popup_changed(&mut self, window: usize, id: NodeId) {
        self.mark(
            id,
            Flags::STYLE
                | Flags::TRANSFORM
                | Flags::PAINT_BELOW
                | Flags::ACCESSIBILITY,
        );
        self.state_changed(
            id,
            State::POPOVER_OPEN | State::OPEN | State::MODAL,
        );
        for &related in &self.top.related {
            let access = self.access[related.slot()].as_deref();
            if access.is_some_and(|a| {
                let related = a.related();
                [related.popover, related.interest]
                    .contains(&Some(id))
            }) {
                self.mark(related, Flags::ACCESSIBILITY);
                if self.tag(related) == Some(Tag::Select)
                    && access.is_some_and(|a| {
                        a.related().popover == Some(id)
                    })
                {
                    self.set_state_of(
                        related,
                        Flags::OPEN,
                        self.is_open(id),
                    );
                }
            }
        }
        self.top_layer_changed(window);
        // The pointer may be over something else before it moves.
        self.find_again();
        self.interests.attention_moved();
    }

    /// Has what assistive technology is told of a window's top layer, and
    /// of what is out of reach behind it, said again.
    fn top_layer_changed(&mut self, window: usize) {
        if !self.access_changes.wanted {
            return;
        }
        let window = &self.windows[window];
        let root = window.content;
        let mut marked =
            std::mem::take(&mut self.access_changes.marked);
        marked.push(root);
        marked.extend(self.children(root));
        for entry in &window.top {
            marked.push(entry.node);
            marked.extend(self.parent(entry.node));
        }
        self.access_changes.marked = marked;
    }

    /// Notes that `id` says how it relates to other nodes.
    pub(super) fn relate(&mut self, id: NodeId) {
        if !self.top.related.contains(&id) {
            self.top.related.push(id);
        }
    }

    /// Lists the nodes whose tooltip `id` is in, as they are described by
    /// what it says.
    pub(super) fn list_shown_by(&mut self, id: NodeId) {
        for &source in &self.top.related {
            if !self.contains(source) {
                continue;
            }
            if let Some(target) = self.interest_of(source)
                && self.is_below(Some(id), target)
            {
                self.access_changes.marked.push(source);
            }
        }
    }

    /// The label that says it is `id`'s.
    pub(super) fn labels_naming(&self, id: NodeId) -> Option<NodeId> {
        self.top.related.iter().copied().find(|&label| {
            self.contains(label)
                && self.access[label.slot()]
                    .as_deref()
                    .is_some_and(|a| a.related().labels == Some(id))
        })
    }

    /// Lists in `marked` the nodes that name one that went, to be
    /// described without it.
    pub(super) fn list_unrelated(&self, marked: &mut Vec<NodeId>) {
        marked.extend(self.top.related.iter().filter(|id| {
            self.contains(**id)
                && self.access[id.slot()].as_deref().is_some_and(
                    |access| {
                        access
                            .related()
                            .nodes()
                            .any(|to| !self.contains(to))
                    },
                )
        }));
    }
}

// What closes them by itself.

impl Ui {
    /// Notes where a press, on `under`, was, for its release to close
    /// what it is outside of.
    pub(super) fn press_outside(
        &mut self,
        window: usize,
        under: Option<NodeId>,
        point: kurbo::Point,
    ) {
        self.top.pressed = (!self.windows[window].top.is_empty())
            .then(|| self.pressed_at(window, under, point));
    }

    /// HTML's "light dismiss activities", as a press is released on
    /// `under`: closes what both that and the press were outside of.
    pub(super) fn release_outside(
        &mut self,
        window: usize,
        under: Option<NodeId>,
        point: kurbo::Point,
    ) {
        let Some(pressed) = self.top.pressed.take() else {
            return;
        };
        let released = self.pressed_at(window, under, point);
        if released.popover == pressed.popover {
            self.close_until(window, pressed.popover, Kind::is_light);
        }
        if released.dialog == pressed.dialog
            && let Some(modal) = self.modal(window)
            && released.dialog != Some(modal)
            && self.top.kinds.get(&modal)
                == Some(&Kind::Dialog(ClosedBy::Any))
        {
            self.request_close(modal);
        }
    }

    /// What `point`, on `under`, is in.
    fn pressed_at(
        &self,
        window: usize,
        under: Option<NodeId>,
        point: kurbo::Point,
    ) -> Pressed {
        let popover = self.nearest(under, |ui, id| {
            ui.is_open(id)
                && ui
                    .top
                    .kinds
                    .get(&id)
                    .is_some_and(|kind| kind.is_light())
        });
        // What opens one belongs to it, or a press there would close it
        // before the click asks what it is.
        let opens = |ui: &Self, id: NodeId| {
            let related = ui.access[id.slot()].as_deref()?.related();
            [related.popover, related.interest]
                .into_iter()
                .flatten()
                .find(|&popover| ui.is_open(popover))
        };
        let source =
            self.nearest(under, |ui, id| opens(ui, id).is_some());
        let opened = source.and_then(|id| opens(self, id));
        // The backdrop is its dialog's, but isn't in it.
        let on_backdrop = under.is_some_and(|id| {
            self.is_dialog(id)
                && !self.window_rect(id).contains(point)
        });
        let dialog = (!on_backdrop)
            .then(|| self.nearest(under, Self::is_open_dialog))
            .flatten();
        Pressed {
            popover: self.last_opened(window, [popover, opened]),
            dialog,
        }
    }

    fn is_dialog(&self, id: NodeId) -> bool {
        self.flags(id).is_some_and(|f| f.contains(Flags::DIALOG))
    }

    fn is_open_dialog(&self, id: NodeId) -> bool {
        self.is_dialog(id) && self.is_open(id)
    }

    /// Closes the last opened of `window` that Escape does. Returns
    /// whether one was there to close, which it may have refused.
    pub(super) fn escape(&mut self, window: usize) -> bool {
        if self.escape_interest() {
            return true;
        }
        let last =
            self.windows[window].top.iter().rev().find(|entry| {
                entry.kind != Kind::Popover(Popover::Manual)
                    && self.is_open(entry.node)
            });
        let Some(&Entry { node, kind, .. }) = last else {
            return false;
        };
        match kind {
            Kind::Popover(_) => self.close_popup(node, true, true),
            Kind::Dialog(ClosedBy::None) => {}
            Kind::Dialog(_) => self.request_close(node),
        }
        true
    }

    /// HTML's "request to close the dialog": closes it, unless a handler
    /// prevents that.
    fn request_close(&mut self, dialog: NodeId) {
        let reply = self.dispatch_alone_to(dialog, Payload::Cancel);
        if !reply.default_prevented {
            self.close_popup(dialog, true, true);
        }
    }
}

// Focus, and what is out of reach.

impl Ui {
    /// The open dialog of `window` that is over the others: only what is
    /// in it can be reached.
    pub(super) fn modal(&self, window: usize) -> Option<NodeId> {
        self.windows[window]
            .top
            .iter()
            .rev()
            .map(|entry| entry.node)
            .find(|&id| self.is_open_dialog(id))
    }

    /// Whether an open dialog keeps `id` out of reach: HTML's "inert".
    pub(super) fn is_inert(&self, id: NodeId) -> bool {
        if self.windows.iter().all(|w| w.top.is_empty()) {
            return false;
        }
        self.window_of(id)
            .and_then(|window| self.modal(window))
            .is_some_and(|modal| !self.is_below(Some(id), modal))
    }

    /// Gives focus to what opened since the last frame, now that it is
    /// laid out: HTML's "popover focusing steps" and "dialog focusing
    /// steps".
    pub(super) fn focus_opened(&mut self) {
        for id in std::mem::take(&mut self.top.focusing) {
            if !self.is_open(id) {
                continue;
            }
            let Some(window) = self.window_of(id) else {
                continue;
            };
            let asks = |id: &NodeId| {
                self.flags(*id)
                    .is_some_and(|f| f.contains(Flags::AUTOFOCUS))
            };
            let can: Vec<_> = self
                .descendants(id)
                .filter(|&id| self.focus_allowed(id))
                .collect();
            let to = can.iter().copied().find(asks).or_else(|| {
                // As a select has it: on what is chosen.
                if self.is_listbox(id) {
                    return self.focusgroup_stop(id);
                }
                // A menu that opens leaves focus where it is.
                self.is_dialog(id).then(|| can.first().copied())?
            });
            if let Some(to) = to {
                self.set_focus(window, Some(to), self.input.keyboard);
                self.scroll_into_view(to);
            }
        }
    }

    /// The nodes of `top` in the order Tab goes through them: the tree's,
    /// but that what is in an open popover comes after what opened it.
    pub(super) fn tab_order(
        &self,
        window: usize,
        top: NodeId,
    ) -> Vec<NodeId> {
        let opened: Vec<_> = self.windows[window]
            .top
            .iter()
            .filter(|entry| {
                matches!(entry.kind, Kind::Popover(_))
                    && self.is_open(entry.node)
                    // Or it would be come to from what is in it.
                    && entry.node != top
            })
            .filter_map(|entry| Some((entry.source?, entry.node)))
            .filter(|&(source, node)| {
                self.is_below(Some(source), top)
                    && self.is_below(Some(node), top)
                    && !self.is_below(Some(source), node)
            })
            .collect();
        if opened.is_empty() {
            return self.descendants(top).collect();
        }
        let mut order = Vec::new();
        self.list_in_tab_order(top, &opened, &mut order);
        order
    }

    fn list_in_tab_order(
        &self,
        id: NodeId,
        opened: &[(NodeId, NodeId)],
        order: &mut Vec<NodeId>,
    ) {
        order.push(id);
        for &(source, popover) in opened {
            if source == id {
                self.list_in_tab_order(popover, opened, order);
            }
        }
        for child in self.children(id) {
            if opened.iter().all(|&(_, popover)| popover != child) {
                self.list_in_tab_order(child, opened, order);
            }
        }
    }
}

// The frame.

impl Ui {
    /// The node `id` is in as it is painted, clipped and scrolled: its
    /// parent, unless it is in the top layer, over them all.
    pub(super) fn outer(&self, id: NodeId) -> Option<NodeId> {
        if self.places[id.slot()].top {
            return None;
        }
        self.parent(id)
    }

    /// Adds the default rules `id` matches in `state`, which are before
    /// any other.
    pub(super) fn match_defaults(
        &self,
        id: NodeId,
        state: State,
        matched: &mut Vec<Matched>,
    ) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        let flags = node.flags();
        let sheet = &user_agent::STYLESHEET;
        let popover = flags
            .contains(Flags::POPOVER)
            .then_some(user_agent::popover);
        let element =
            node.tag.and_then(|tag| sheet.filed_for(Named::Tag(tag)));
        for class in popover.into_iter().chain(element) {
            for &index in class.info().rules {
                let rule = &sheet.rules()[usize::from(index)];
                if state.contains(rule.subject.state) {
                    matched.push((u64::from(index), rule));
                }
            }
        }
    }

    /// Has `id`, which is in the top layer and about to be `boxed`, stay
    /// there or leave: once it is closed, it stays only while `boxed` has
    /// its `overlay` in transition. Returns what that needs redone.
    pub(super) fn turn_overlay(
        &mut self,
        id: NodeId,
        boxed: &mut BoxStyle,
    ) -> Flags {
        let what = Moves::Property(Property::Overlay);
        let mut stays = self.is_open(id);
        if stays {
            // It was on its way out, and opened again.
            if let Some(at) = self.motions.find(id, what) {
                self.motions.running.swap_remove(at);
            }
        } else {
            let transitions = self.motions.allowed(
                boxed.transition.as_deref().unwrap_or_default(),
            );
            let timing = timing_for(transitions, Property::Overlay)
                .filter(|t| {
                    t.behavior == TransitionBehavior::AllowDiscrete
                })
                .copied();
            let held = self.hold(
                (id, what),
                timing,
                self.showed(id)
                    .then_some(AnimatedValue::Overlay(true)),
                AnimatedValue::Overlay(false),
            );
            stays = held == Some(AnimatedValue::Overlay(true));
        }
        if stays {
            // As CSS makes it, if not absolute, which is the same here.
            boxed.position = Position::Fixed;
            self.top.restyled.push(id);
            Flags::NONE
        } else {
            self.leave_top_layer(id);
            Flags::TRANSFORM | Flags::PAINT_BELOW
        }
    }

    /// Takes `id` out of the top layer.
    fn leave_top_layer(&mut self, id: NodeId) {
        if let Some(node) = self.nodes.get(id.0) {
            node.remove_flags(Flags::TOP_LAYER);
        }
        for window in 0..self.windows.len() {
            let state = &mut self.windows[window];
            let Some(at) =
                state.top.iter().position(|e| e.node == id)
            else {
                continue;
            };
            self.top_layer_changed(window);
            let state = &mut self.windows[window];
            let entry = state.top.remove(at);
            if entry.backdrop.draws() {
                state.damage.add(state.size.to_rect());
            }
        }
        self.stop_backdrop(id);
    }

    /// Whether `id` is in the top layer, or stays there on its way out.
    pub(super) fn is_on_top(&self, id: NodeId) -> bool {
        self.flags(id).is_some_and(|f| f.contains(Flags::TOP_LAYER))
    }

    /// Lets go of the popovers and dialogs in `top`, which is about to be
    /// removed. Returns what to give focus back to once it is: what had
    /// it before, if it is in one of them.
    pub(super) fn forget_popups(
        &mut self,
        top: NodeId,
    ) -> Option<NodeId> {
        if self.top.kinds.is_empty() {
            return None;
        }
        let gone: Vec<_> = self
            .top
            .kinds
            .keys()
            .copied()
            .filter(|&id| self.is_below(Some(id), top))
            .collect();
        for id in &gone {
            self.top.kinds.remove(id);
        }
        self.top.focusing.retain(|id| !gone.contains(id));
        self.top.restyled.retain(|id| !gone.contains(id));
        self.top.wanted.retain(|(id, ..)| !gone.contains(id));
        let mut previous = None;
        for window in 0..self.windows.len() {
            let state = &self.windows[window];
            if !state.top.iter().any(|e| gone.contains(&e.node)) {
                continue;
            }
            let focus = state.focus;
            // The first opened of them had what was before them all.
            previous = state
                .top
                .iter()
                .filter(|entry| {
                    gone.contains(&entry.node)
                        && self.is_open(entry.node)
                        && self.is_below(focus, entry.node)
                })
                .find_map(|entry| entry.previous_focus)
                .or(previous);
            self.top_layer_changed(window);
            let state = &mut self.windows[window];
            let whole = state.size.to_rect();
            state.top.retain(|entry| {
                let goes = gone.contains(&entry.node);
                if goes && entry.backdrop.draws() {
                    state.pending.add(whole);
                }
                !goes
            });
            self.find_again();
        }
        if let Some(pressed) = &mut self.top.pressed {
            for id in [&mut pressed.popover, &mut pressed.dialog] {
                id.take_if(|id| gone.contains(id));
            }
        }
        previous.filter(|&id| !self.is_below(Some(id), top))
    }

    /// Lets go of what else was kept of `id`, which was removed.
    pub(super) fn forget_relations(&mut self) {
        if !self.top.related.is_empty() {
            let nodes = &self.nodes;
            self.top.related.retain(|id| nodes.contains(id.0));
        }
    }

    /// Moves what is open in `top`, which was moved, to the list of the
    /// window it is in now.
    pub(super) fn follow_popups(&mut self, top: NodeId) {
        if self.windows.iter().all(|w| w.top.is_empty()) {
            return;
        }
        let Some(to) = self.window_of(top) else {
            return;
        };
        for from in 0..self.windows.len() {
            if from == to {
                continue;
            }
            let mut at = 0;
            while let Some(entry) = self.windows[from].top.get(at) {
                if !self.is_below(Some(entry.node), top) {
                    at += 1;
                    continue;
                }
                let entry = self.windows[from].top.remove(at);
                self.top.restyled.push(entry.node);
                self.windows[to].top.push(entry);
                for window in [from, to] {
                    let state = &mut self.windows[window];
                    state.pending.add(state.size.to_rect());
                    self.top_layer_changed(window);
                }
            }
        }
    }
}
