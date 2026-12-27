//! Focus going through a [`Focusgroup`] by arrow keys, and Tab stopping at
//! it once.

use std::time::Duration;

use ui_events::keyboard::{Key, NamedKey};

use super::Ui;
use super::timeout::TimeoutId;
use crate::flags::Flags;
use crate::focusgroup::Focusgroup;
use crate::node::NodeId;

/// How long after a letter the next still goes on from it.
const TYPING_PAUSE: Duration = Duration::from_secs(1);

/// What is being typed to find something in a group by.
pub(super) struct Typed {
    group: NodeId,
    /// In lower case.
    text: String,
    /// What forgets it.
    timeout: TimeoutId,
}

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
            (
                Self::Toolbar | Self::Radiogroup,
                NamedKey::ArrowRight,
            )
            | (
                Self::Radiogroup | Self::Listbox,
                NamedKey::ArrowDown,
            ) => To::Next,
            (
                Self::Toolbar | Self::Radiogroup,
                NamedKey::ArrowLeft,
            )
            | (Self::Radiogroup | Self::Listbox, NamedKey::ArrowUp) => {
                To::Previous
            }
            (Self::Toolbar | Self::Listbox, NamedKey::Home) => {
                To::First
            }
            (Self::Toolbar | Self::Listbox, NamedKey::End) => {
                To::Last
            }
            _ => return None,
        })
    }

    const fn wraps(self) -> bool {
        match self {
            Self::Toolbar | Self::Listbox => false,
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

    /// Whether `id` is a list of options.
    pub(super) fn is_listbox(&self, id: NodeId) -> bool {
        self.focusgroup(id)
            .is_some_and(|(kind, _)| kind == Focusgroup::Listbox)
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
            // Where it was left says nothing of what is chosen.
            Focusgroup::Listbox => checked(),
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

    /// Moves focus in `window` to the next option that starts with what is
    /// being typed, if `key` goes on with that. Returns whether it does.
    ///
    /// One letter again and again goes through those that start with it.
    pub(super) fn type_in_focusgroup(
        &mut self,
        window: usize,
        key: &Key,
    ) -> bool {
        let Key::Character(typed) = key else {
            return false;
        };
        let Some(focus) = self.windows[window].focus else {
            return false;
        };
        let Some(group) = self.focusgroup_of(focus) else {
            return false;
        };
        if !self.is_listbox(group) {
            return false;
        }
        let before = self.typed.take();
        if let Some(before) = &before {
            self.clear_timeout(before.timeout);
        }
        let before = before.filter(|before| before.group == group);
        // At first a space chooses.
        if before.is_none() && typed == " " {
            return false;
        }
        let mut text = before.map_or_else(String::new, |b| b.text);
        text.push_str(&typed.to_lowercase());
        let timeout =
            self.set_timeout(TYPING_PAUSE, |ui| ui.typed = None);

        let first = text.chars().next();
        let same = text.chars().all(|c| Some(c) == first);
        let sought = match first {
            Some(first) if same => first.to_string(),
            _ => text.clone(),
        };
        self.typed = Some(Typed {
            group,
            text,
            timeout,
        });
        let items = self.focusgroup_items(group);
        let Some(at) = items.iter().position(|&id| id == focus)
        else {
            return true;
        };
        // More of a word may still be what has focus; its first letter is
        // for the next.
        let start = at + usize::from(same);
        let found = items
            .iter()
            .cycle()
            .skip(start)
            .take(items.len())
            .copied()
            .find(|&id| {
                self.access_name(id, self.role(id)).is_some_and(
                    |name| name.to_lowercase().starts_with(&sought),
                )
            });
        if let Some(found) = found {
            self.set_focus(window, Some(found), true);
            self.scroll_into_view(found);
        }
        true
    }
}
