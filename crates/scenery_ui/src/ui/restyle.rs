//! The style pass: resolving the styles that changed, and passing on what
//! nodes inherit.

use super::Ui;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{BoxStyle, STATES, Style};

/// Whether a node's parent passes on something new, so it must be
/// resolved whether or not its own style changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Parent {
    Same,
    Changed,
}

impl Ui {
    /// Lists every node with dirty bits in `dirty`, and clears them,
    /// walking only into subtrees marked as having some. On the way,
    /// parents first, it resolves the nodes marked
    /// [`STYLE`](Flags::STYLE) and those that inherit what that changes,
    /// and lists what their new styles need redone.
    pub(super) fn restyle(
        &mut self,
        stack: &mut Vec<(NodeId, Parent)>,
        dirty: &mut Vec<(NodeId, Flags)>,
    ) {
        dirty.clear();
        stack.clear();
        stack.extend(self.roots().map(|root| (root, Parent::Same)));
        while let Some((id, parent)) = stack.pop() {
            let flags = self
                .nodes
                .get(id.0)
                .expect("linked nodes are live")
                .remove_flags(Flags::DIRTY | Flags::DIRTY_BELOW);
            let mut needs = flags & Flags::DIRTY;
            let mut passes_on = Parent::Same;
            if parent == Parent::Changed
                || flags.contains(Flags::STYLE)
            {
                let (changed, more) = self.resolve_node(id, flags);
                passes_on = changed;
                needs |= more;
            }
            if needs != Flags::NONE {
                dirty.push((id, needs));
            }
            if passes_on == Parent::Changed
                || flags.contains(Flags::DIRTY_BELOW)
            {
                stack.extend(
                    self.children(id).map(|child| (child, passes_on)),
                );
            }
        }
    }

    /// Resolves `id`'s style. Returns whether what it passes on changed,
    /// and what the new style needs redone.
    fn resolve_node(
        &mut self,
        id: NodeId,
        flags: Flags,
    ) -> (Parent, Flags) {
        let slot = id.slot();
        let (parent, parent_box) = match self.parent(id) {
            Some(parent) => {
                let slot = parent.slot();
                (
                    &self.inherited[slot],
                    self.store.get(self.styles[slot]),
                )
            }
            None => (&self.initial, &BoxStyle::INITIAL),
        };
        let mut state = flags & STATES;
        if parent.disabled {
            state |= Flags::DISABLED;
        }
        // Most nodes are styled by nothing but what they inherit.
        let (boxed, mut inherited) = match &self.declared[slot] {
            Some(style) => style.resolve(state, parent, parent_box),
            None => {
                Style::default().resolve(state, parent, parent_box)
            }
        };

        let before = &self.inherited[slot];
        let passes_on = if *before == inherited {
            // Kept, so what it already shares with the nodes in it
            // stays shared.
            inherited = before.clone();
            Parent::Same
        } else {
            Parent::Changed
        };

        let mut needs = Flags::NONE;
        let old = self.styles[slot];
        if *self.store.get(old) != boxed {
            self.styles[slot] = self.store.intern(&boxed);
            self.store.release(old);
            needs |= Flags::STYLE | Flags::PAINT;
        }
        if let Some(Kind::Text(key)) =
            self.nodes.get(id.0).map(|n| n.kind)
            && let Some(text) = self.texts.get_mut(key)
        {
            match text.set_style(&inherited.text) {
                Some(true) => needs |= Flags::LAYOUT | Flags::PAINT,
                Some(false) => needs |= Flags::PAINT,
                None => {}
            }
        }
        self.inherited[slot] = inherited;
        (passes_on, needs)
    }
}
