//! The keyboard, and which node has its focus.

use kurbo::Rect;
use ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
};

use super::input::{Delivery, PointerKey, Reply, key_of};
use super::scroll::Step;
use super::{Ui, WindowId};
use crate::event::{FocusEvent, Payload};
use crate::flags::Flags;
use crate::node::{Kind, NodeId};

impl Ui {
    pub(super) fn key_input(
        &mut self,
        window: usize,
        event: &KeyboardEvent,
    ) -> (Option<NodeId>, Reply) {
        self.input.modifiers = event.modifiers;
        let down = event.state == KeyState::Down;
        if down && !is_modifier(&event.key) {
            self.input.keyboard = true;
        }
        let state = &self.windows[window];
        let target = state
            .focus
            .or_else(|| self.modal(window))
            .unwrap_or(state.content);
        let target = self.enabled(target);
        let reply = self.send_to(target, Payload::Key(event));
        #[cfg(feature = "text-input")]
        if down && !reply.default_prevented {
            self.copy_selected(event);
        }
        let chorded = event.modifiers.intersects(
            Modifiers::CONTROL | Modifiers::ALT | Modifiers::META,
        );
        let space = event.key == Key::Character(" ".into());
        if !down {
            // Armed only if the press was left to us, so a shortcut that
            // took Space doesn't click on its release.
            if space && let Some(armed) = self.input.armed {
                self.arm(None);
                if !reply.default_prevented {
                    self.send_to(Some(armed), Payload::Click);
                }
            }
            return (target, reply);
        }
        if reply.default_prevented {
            return (target, reply);
        }
        if chorded {
            self.zoom_by_key(window, event);
            return (target, reply);
        }
        let shift = event.modifiers.contains(Modifiers::SHIFT);
        let clicks = self.windows[window]
            .focus
            .is_some_and(|focus| self.is_clickable(focus));
        if event.key == Key::Named(NamedKey::Tab) {
            self.move_focus(window, shift);
        } else if event.key == Key::Named(NamedKey::Escape) {
            if !event.repeat {
                self.escape(window);
            }
        } else if self.move_in_focusgroup(window, &event.key)
            || self.type_in_focusgroup(window, &event.key)
        {
        } else if let Some(step) = Step::of_key(&event.key, shift)
            && !(space && clicks)
        {
            // From what has focus, or else what was last pressed.
            let state = &self.windows[window];
            let from = state
                .focus
                .or(state.navigate_from)
                .filter(|&id| self.contains(id) && !self.is_inert(id))
                .or_else(|| self.modal(window))
                .unwrap_or(state.content);
            self.scroll_chain(from, step, true);
        } else if !event.repeat
            && let Some(focus) = self.windows[window].focus
            && self.is_clickable(focus)
        {
            if space {
                self.arm(Some(focus));
            } else if event.key == Key::Named(NamedKey::Enter) {
                self.send_to(Some(focus), Payload::Click);
            }
        }
        (target, reply)
    }

    /// The node in `window` with keyboard focus, if any.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn focused(&self, window: WindowId) -> Option<NodeId> {
        self.window(window).focus
    }

    /// Gives `id` keyboard focus in its window, shown
    /// ([`FOCUS_VISIBLE`](Flags::FOCUS_VISIBLE)) if the keyboard was used
    /// last. Returns whether it can have it: it must be live and
    /// [focusable](crate::NodeBuilder::focusable), and neither disabled nor
    /// hidden.
    pub fn focus(&mut self, id: NodeId) -> bool {
        if !self.focus_allowed(id) {
            return false;
        }
        let Some(window) = self.window_of(id) else {
            return false;
        };
        self.set_focus(window, Some(id), self.input.keyboard);
        true
    }

    /// Takes keyboard focus from whatever in `window` has it.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn blur(&mut self, window: WindowId) {
        let window = self.window_index(window);
        self.set_focus(window, None, false);
    }

    /// Where the focused text field's or widget's caret is in `window`, in logical
    /// pixels: for the host to place an input method's window by. `None`
    /// if the focused node isn't editing text.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn caret(&self, window: WindowId) -> Option<Rect> {
        let id = self.window(window).focus?;
        #[cfg(feature = "text-input")]
        if let Some(caret) = self.field_caret(id) {
            return Some(caret);
        }
        let Kind::Custom(key) = self.nodes.get(id.0)?.kind else {
            return None;
        };
        let caret = self.widgets.get(key)?.widget.caret()?;
        Some(caret + self.window_rect(id).origin().to_vec2())
    }

    pub(super) fn focus_allowed(&self, id: NodeId) -> bool {
        self.flags(id).is_some_and(|f| f.contains(Flags::FOCUSABLE))
            && self.reachable(id)
    }

    pub(super) fn set_focus(
        &mut self,
        window: usize,
        id: Option<NodeId>,
        visible: bool,
    ) {
        // What takes the keyboard's letters says so, as browsers have it.
        #[cfg(feature = "text-input")]
        let visible =
            visible || id.is_some_and(|id| self.field(id).is_some());
        self.interests.attention_moved();
        let before =
            std::mem::replace(&mut self.windows[window].focus, id);
        if before == id {
            if let Some(id) = id {
                self.show_focus(id, visible);
            }
            return;
        }
        if self.input.armed.is_some() && self.input.armed == before {
            self.arm(None);
        }
        if let Some(before) = before
            && let Some(node) = self.nodes.get(before.0)
        {
            node.remove_flags(Flags::FOCUS | Flags::FOCUS_VISIBLE);
            self.states_changed(before, Flags::FOCUS_VISIBLE);
            self.send_focus(before, FocusEvent::Lost);
        }
        // A handler of the loss may have moved focus on.
        if let Some(id) = id
            && self.windows[window].focus == Some(id)
            && let Some(node) = self.nodes.get(id.0)
        {
            node.insert_flags(Flags::FOCUS);
            self.windows[window].navigate_from = Some(id);
            self.remember_in_focusgroup(id);
            #[cfg(feature = "reactive")]
            self.ask_lists();
            self.show_focus(id, visible);
            self.send_focus(id, FocusEvent::Gained { visible });
        }
    }

    fn show_focus(&self, id: NodeId, visible: bool) {
        if let Some(node) = self.nodes.get(id.0) {
            if visible {
                node.insert_flags(Flags::FOCUS_VISIBLE);
            } else {
                node.remove_flags(Flags::FOCUS_VISIBLE);
            }
            self.states_changed(id, Flags::FOCUS_VISIBLE);
        }
    }

    fn send_focus(&mut self, target: NodeId, event: FocusEvent) {
        // First, so that what hears of a loss finds what was being
        // composed done, as browsers have it.
        #[cfg(feature = "text-input")]
        self.field_focus(target, event);
        self.dispatch_alone(&Delivery {
            target,
            payload: Payload::Focus(event),
            pointer: None,
            point: None,
            captured: None,
        });
    }

    /// Moves focus to the next focusable node in the tree's order, or the
    /// one before, round from the last to the first: within the nearest
    /// [focus scope](crate::NodeBuilder::focus_scope), an open dialog, or the
    /// whole window. With nothing focused it starts from what was last
    /// pressed or focused, as browsers do. It stops at a
    /// [focusgroup](crate::NodeBuilder::focusgroup) once.
    fn move_focus(&mut self, window: usize, backwards: bool) {
        let state = &self.windows[window];
        let modal = self.modal(window);
        let from =
            state.navigate_from.filter(|&id| self.contains(id));
        let from = match modal {
            Some(modal) if !self.is_below(from, modal) => Some(modal),
            _ => from,
        };
        let mut scope = from;
        while let Some(id) = scope
            && scope != modal
            && !self
                .flags(id)
                .is_some_and(|f| f.contains(Flags::FOCUS_SCOPE))
        {
            scope = self.parent(id);
        }
        let top = scope.unwrap_or(state.content);
        // Whether `from` itself takes part, and how many come before it.
        let (mut start, mut at_start) = (0, false);
        let mut order = Vec::new();
        // Where to stop in each focusgroup: only once, and to leave the one
        // that has focus, where that is.
        let mut stops: Vec<(NodeId, Option<NodeId>)> = Vec::new();
        if let Some(focus) = self.windows[window].focus
            && let Some(group) = self.focusgroup_of(focus)
        {
            stops.push((group, Some(focus)));
        }
        for id in self.tab_order(window, top) {
            let mut focusable = self.focus_allowed(id);
            if focusable && let Some(group) = self.focusgroup_of(id) {
                let known = stops.iter().find(|(of, _)| *of == group);
                let stop = match known {
                    Some(&(_, stop)) => stop,
                    None => {
                        let stop = self.focusgroup_stop(group);
                        stops.push((group, stop));
                        stop
                    }
                };
                focusable = stop == Some(id);
            }
            if Some(id) == from {
                start = order.len();
                at_start = focusable;
            }
            if focusable {
                order.push(id);
            }
        }
        if order.is_empty() {
            return;
        }
        let count = order.len();
        let next = if backwards {
            (start + count - 1) % count
        } else {
            (start + usize::from(at_start)) % count
        };
        self.set_focus(window, Some(order[next]), true);
        self.scroll_into_view(order[next]);
    }

    pub(super) fn window_focus_input(
        &mut self,
        window: usize,
        gained: bool,
    ) {
        if !gained {
            self.arm(None);
            // Their releases may go to another window.
            let held: Vec<PointerKey> = self
                .input
                .pointers
                .iter()
                .filter(|p| p.window == window && p.down)
                .map(|p| key_of(&p.info))
                .collect();
            for key in held {
                self.cancel_pointer(key);
                self.hover_again(key);
            }
        }
        // The focused node keeps its place, to have focus again when the
        // window does.
        if let Some(id) = self.windows[window].focus {
            let visible = self
                .flags(id)
                .is_some_and(|f| f.contains(Flags::FOCUS_VISIBLE));
            self.send_focus(
                id,
                if gained {
                    FocusEvent::Gained { visible }
                } else {
                    FocusEvent::Lost
                },
            );
        }
    }
}

/// Whether `key` only modifies others: pressing one isn't yet using the
/// keyboard to get around.
fn is_modifier(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::CapsLock
                | NamedKey::Control
                | NamedKey::Fn
                | NamedKey::Meta
                | NamedKey::Shift
        )
    )
}
