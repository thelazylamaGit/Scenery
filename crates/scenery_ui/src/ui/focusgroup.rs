//! Focus going through a [`Focusgroup`] by arrow keys, and Tab stopping at
//! it once.

use ui_events::keyboard::{Key, NamedKey};

use super::Ui;
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
use crate::node::NodeId;

/// Where a key goes in a group.
#[derive(Clone, Copy)]
enum To {
    Next,
    Previous,
    First,
    Last,
}

impl Focusgroup {
    fn of_key(self, key: &Key) -> Option<To> {
        let Key::Named(key) = key else {
            return None;
        };
        Some(match (self, key) {
            (_, NamedKey::ArrowRight)
            | (Self::Radiogroup, NamedKey::ArrowDown) => To::Next,
            (_, NamedKey::ArrowLeft)
            | (Self::Radiogroup, NamedKey::ArrowUp) => To::Previous,
            (Self::Toolbar, NamedKey::Home) => To::First,
            (Self::Toolbar, NamedKey::End) => To::Last,
            _ => return None,
        })
    }

    const fn wraps(self) -> bool {
        match self {
            Self::Toolbar => false,
            Self::Radiogroup => true,
        }
    }
}

impl Ui {
    fn focusgroup(
        &self,
        id: NodeId,
    ) -> Option<(Focusgroup, Option<NodeId>)> {
        let declared = self.declared[id.slot()].as_ref()?;
        declared.component.as_ref()?.focusgroup
    }

    /// The group that `id` is in, if any: the nearest around it, but none
    /// that it is open over.
    pub(super) fn focusgroup_of(&self, id: NodeId) -> Option<NodeId> {
        if !self.uses_focusgroups {
            return None;
        }
        let mut at = id;
        while !self.is_on_top(at) {
            at = self.parent(at)?;
            if self.focusgroup(at).is_some() {
                return Some(at);
            }
        }
        None
    }

    /// What can have focus in `group`, in the tree's order.
    fn focusgroup_items(&self, group: NodeId) -> Vec<NodeId> {
        self.descendants(group)
            .filter(|&id| {
                self.focus_allowed(id)
                    && self.focusgroup_of(id) == Some(group)
            })
            .collect()
    }

    /// Where Tab stops in `group`: what is checked in one of radio buttons,
    /// or else what had focus last, or else the first.
    pub(super) fn focusgroup_stop(
        &self,
        group: NodeId,
    ) -> Option<NodeId> {
        let (kind, last) = self.focusgroup(group)?;
        let items = self.focusgroup_items(group);
        let checked = || {
            items.iter().copied().find(|&id| {
                self.flags(id)
                    .is_some_and(|f| f.contains(Flags::CHECKED))
            })
        };
        let last = last.filter(|last| items.contains(last));
        match kind {
            Focusgroup::Radiogroup => checked().or(last),
            Focusgroup::Toolbar => last,
        }
        .or_else(|| items.first().copied())
    }

    /// Notes that `id` has focus, for Tab to come back to in its group.
    pub(super) fn remember_in_focusgroup(&mut self, id: NodeId) {
        if let Some(group) = self.focusgroup_of(id)
            && let Some(declared) = &mut self.declared[group.slot()]
            && let Some((_, last)) =
                &mut declared.component_mut().focusgroup
        {
            *last = Some(id);
        }
    }

    /// Moves focus in the group of what has it in `window`, if `key` does
    /// that there. Returns whether it does.
    pub(super) fn move_in_focusgroup(
        &mut self,
        window: usize,
        key: &Key,
    ) -> bool {
        let Some(focus) = self.windows[window].focus else {
            return false;
        };
        // An arrow is the caret's in a text field.
        #[cfg(feature = "text-input")]
        if matches!(
            self.nodes.get(focus.0).map(|node| node.kind),
            Some(crate::node::Kind::Field(_))
        ) {
            return false;
        }
        let Some(group) = self.focusgroup_of(focus) else {
            return false;
        };
        let Some((kind, _)) = self.focusgroup(group) else {
            return false;
        };
        let Some(to) = kind.of_key(key) else {
            return false;
        };
        let items = self.focusgroup_items(group);
        let Some(at) = items.iter().position(|&id| id == focus)
        else {
            return false;
        };
        let last = items.len() - 1;
        let next = match to {
            To::First => 0,
            To::Last => last,
            To::Next if at < last => at + 1,
            To::Previous if at > 0 => at - 1,
            To::Next if kind.wraps() => 0,
            To::Previous if kind.wraps() => last,
            To::Next | To::Previous => at,
        };
        let next = items[next];
        if next != focus {
            self.set_focus(window, Some(next), true);
            self.scroll_into_view(next);
            // What heard that it has focus may have taken it out.
            if kind == Focusgroup::Radiogroup && self.contains(next) {
                self.click(next);
            }
        }
        true
    }
}
