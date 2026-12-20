//! The style pass: resolving the styles that changed, and passing on what
//! nodes inherit.

use std::mem;

use scenery_ui_style::{Cascade, Properties};

use super::Ui;
use super::cascade::Matched;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{BoxStyle, Display, Position};

/// Whether a node's parent passes on something new, so it must be
/// resolved whether or not its own style changed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Parent {
    Same,
    Changed,
}

/// Whether a line of text in a node styled `style` ends with an ellipsis
/// where it doesn't fit. A flex container's text is an item of its own,
/// with its own style, as in CSS.
fn ends_text_in_it(style: &BoxStyle) -> bool {
    style.display == Display::Block && style.has_ellipsis()
}

impl Ui {
    /// Lists every node with dirty bits in `dirty`, and clears them,
    /// walking only into subtrees marked as having some. On the way,
    /// parents first, it resolves the nodes marked
    /// [`STYLE`](Flags::STYLE) and those that inherit what that changes,
    /// and the [`PROPERTIES`](Flags::PROPERTIES) alone of those marked so,
    /// and lists what their new styles need redone.
    pub(super) fn restyle(
        &mut self,
        stack: &mut Vec<(NodeId, Parent)>,
        dirty: &mut Vec<(NodeId, Flags)>,
        matched: &mut Vec<Matched>,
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
            let mut only = None;
            if flags.contains(Flags::PROPERTIES)
                && let Some(declared) = &mut self.declared[id.slot()]
            {
                only = Some(mem::take(&mut declared.changed));
            }
            let whole = parent == Parent::Changed
                || flags.contains(Flags::STYLE);
            if whole {
                only = None;
            }
            if whole || only.is_some() {
                let (changed, more) =
                    self.resolve_node(id, only, matched);
                passes_on = changed;
                needs |= more;
            }
            if needs != Flags::NONE {
                dirty.push((id, needs));
            }
            if passes_on == Parent::Changed {
                stack.extend(
                    self.children(id).map(|child| (child, passes_on)),
                );
            } else if flags.contains(Flags::DIRTY_BELOW) {
                // Only those with something to do, as one row of a long
                // list changes far more often than all of them.
                let mut at =
                    self.nodes.get(id.0).and_then(|n| n.first_child);
                while let Some(child) = at {
                    let node = self
                        .nodes
                        .get(child.0)
                        .expect("linked nodes are live");
                    if node
                        .flags()
                        .intersects(Flags::DIRTY | Flags::DIRTY_BELOW)
                    {
                        stack.push((child, passes_on));
                    }
                    at = node.next_sibling;
                }
            }
        }
    }

    /// Resolves `id`'s style, or `only` the properties of it that
    /// changed. Returns whether what it passes on changed, and what the
    /// new style needs redone.
    fn resolve_node(
        &mut self,
        id: NodeId,
        only: Option<Properties>,
        matched: &mut Vec<Matched>,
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
        let state = self.state(id, parent.disabled);
        if only.is_none() {
            self.match_rules(id, state, matched);
        }
        let cascade = Cascade {
            rules: matched,
            style: self.declared[slot].as_deref().map(|d| &d.style),
            state,
        };
        let before = &self.inherited[slot];
        let (boxed, mut inherited) = match only {
            None => cascade.resolve(parent, parent_box),
            Some(changed) => {
                let now = self.store.get(self.styles[slot]);
                cascade.resolve_only(
                    changed,
                    (now, before),
                    parent,
                    parent_box,
                )
            }
        };

        let (had, has) = (before.presence, inherited.presence);
        let mut passes_on = if *before == inherited {
            // Kept, so what it already shares with the nodes in it
            // stays shared.
            inherited = before.clone();
            Parent::Same
        } else {
            Parent::Changed
        };

        let mut needs = Flags::NONE;
        if had.visibility != has.visibility {
            needs |= Flags::PAINT;
        }
        let ends_text =
            boxed.has_ellipsis() || ends_text_in_it(parent_box);
        let old = self.styles[slot];
        let was = self.store.get(old);
        if *was != boxed {
            if ends_text_in_it(was) != ends_text_in_it(&boxed) {
                // Its text nodes are styled by it, so they must look.
                passes_on = Parent::Changed;
            }
            needs |= Flags::STYLE | Flags::PAINT;
            if was.z_index != boxed.z_index
                || was.position != boxed.position
                || was.overflow != boxed.overflow
                || was.opacity != boxed.opacity
            {
                needs |= Flags::PAINT_BELOW;
            }
            self.styles[slot] = self.store.intern(&boxed);
            self.store.release(old);
        }
        // Kept on the parent even if it already has it, as a node may
        // have moved here in the style it had.
        if (boxed.position != Position::Static
            || boxed.z_index.is_some())
            && let Some(parent) = self.parent(id)
            && let Some(parent) = self.nodes.get(parent.0)
        {
            parent.insert_flags(Flags::LAYERED);
        }
        if let Some(Kind::Text(key)) =
            self.nodes.get(id.0).map(|n| n.kind)
            && let Some(text) = self.texts.get_mut(key)
        {
            if text.set_ellipsis(ends_text) {
                needs |= Flags::PAINT;
            }
            match text.set_style(&inherited.text) {
                Some(true) => needs |= Flags::LAYOUT | Flags::PAINT,
                Some(false) => needs |= Flags::PAINT,
                None => {}
            }
        }
        self.inherited[slot] = inherited;
        if had.is_found() != has.is_found() {
            self.find_again();
        }
        (passes_on, needs)
    }
}
