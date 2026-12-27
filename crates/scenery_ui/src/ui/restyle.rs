//! The style pass: resolving the styles that changed, and passing on what
//! nodes inherit.

use std::mem;

use scenery_ui_style::{
    Cascade, Inherited, Properties, Resolved, Uses,
};

use super::Ui;
use super::cascade::Matched;
#[cfg(feature = "text-input")]
use super::transition::set_field;
use super::transition::{box_needs, recolours_scrollbars, set_text};
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{BoxStyle, Display, Position, TextBoxTrim};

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
    /// [`STYLE`](Flags::STYLE) and those that use what that passes on,
    /// and the [`PROPERTIES`](Flags::PROPERTIES) alone of those marked so,
    /// and lists what their new styles need redone.
    pub(super) fn restyle(
        &mut self,
        stack: &mut Vec<(NodeId, Uses)>,
        dirty: &mut Vec<(NodeId, Flags)>,
        matched: &mut Vec<Matched>,
    ) {
        dirty.clear();
        stack.clear();
        self.has.begin();
        stack.extend(self.roots().map(|root| (root, Uses::NONE)));
        while let Some((id, passed)) = stack.pop() {
            let slot = id.slot();
            let flags = self
                .nodes
                .get(id.0)
                .expect("linked nodes are live")
                .remove_flags(Flags::DIRTY | Flags::DIRTY_BELOW);
            let mut needs = flags & Flags::DIRTY;
            let mut passes_on = Uses::NONE;
            let mut only = None;
            if flags.contains(Flags::PROPERTIES)
                && let Some(declared) = &mut self.declared[slot]
            {
                only = Some(mem::take(&mut declared.changed));
            }
            let whole = flags.contains(Flags::STYLE)
                || passed.intersects(self.uses[slot])
                || (passed != Uses::NONE && only.is_some());
            #[cfg(feature = "devtools")]
            if (whole || only.is_some() || passed != Uses::NONE)
                && let Some(reporter) = &mut self.reporter
            {
                reporter.report.restyled.push(id);
            }
            if whole || only.is_some() {
                let only = if whole { None } else { only };
                let (changed, more) =
                    self.resolve_node(id, only, matched);
                passes_on = changed;
                needs |= more;
            } else if passed != Uses::NONE {
                let parent = match self.parent(id) {
                    Some(parent) => &self.inherited[parent.slot()],
                    None => &self.initial,
                };
                let mut inherited = self.inherited[slot]
                    .kept_in(self.uses[slot], parent);
                // What it sets itself is as it was.
                if !self.uses[slot].intersects(Uses::PRESENCE) {
                    self.turn_visibility(id, None, &mut inherited);
                }
                if passed.intersects(Uses::TEXT)
                    && (self.shown.has(slot) || {
                        let boxed = self.store.get(self.styles[slot]);
                        boxed.transition.is_some()
                    })
                {
                    let text = &inherited.text;
                    self.transition_to(id, None, text, None);
                }
                needs |= self.pass_on(id, inherited);
                // It sets none of it, or it would use it. Its own box is
                // as it was.
                passes_on = passed.without(Uses::BOX);
            }

            if needs != Flags::NONE {
                dirty.push((id, needs));
            }
            if passes_on != Uses::NONE {
                stack.extend(
                    self.children(id).map(|child| (child, passes_on)),
                );
            } else if (flags | needs).contains(Flags::DIRTY_BELOW) {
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
        self.has.end();
    }

    /// Resolves `id`'s style, or `only` the properties of it that
    /// changed. Returns whether what it passes on changed, and what the
    /// new style needs redone.
    fn resolve_node(
        &mut self,
        id: NodeId,
        only: Option<Properties>,
        matched: &mut Vec<Matched>,
    ) -> (Uses, Flags) {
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
            moving: &[],
        };
        let before = &self.inherited[slot];
        let resolved = match only {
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

        let Resolved {
            mut boxed,
            mut inherited,
            uses,
        } = resolved;
        #[cfg(feature = "text-input")]
        if let Some(field) = self.field(id) {
            field.keep_inside(&mut boxed);
        }
        let ends_text =
            boxed.has_ellipsis() || ends_text_in_it(parent_box);
        let trim = match boxed.text_box_trim {
            TextBoxTrim::None => parent_box.text_box_trim,
            own => own,
        };
        // Without a transition, only one that ran has anything to stop.
        if boxed.transition.is_some()
            || !self.motions.is_idle()
            || self.shown.has(slot)
        {
            let styles = (&mut boxed, &mut inherited);
            self.start_transitions(id, only, styles, matched);
        }
        let mut needs = Flags::NONE;
        if self.is_on_top(id) {
            needs |= self.turn_overlay(id, &mut boxed);
        }
        let before = &self.inherited[slot];
        let mut passes_on = before.changes(&inherited);
        if passes_on == Uses::NONE {
            // Kept, so what it already shares with the nodes in it
            // stays shared.
            inherited = before.clone();
        }
        if only.is_some() {
            // Added to, as what the rest of it uses isn't known here.
            self.uses[slot] |= uses;
        } else {
            self.uses[slot] = uses;
        }

        let old = self.styles[slot];
        let was = self.store.get(old);
        if boxed.overflow_x.user_scrolls()
            || boxed.overflow_y.user_scrolls()
            || was.overflow_x.user_scrolls()
            || was.overflow_y.user_scrolls()
        {
            self.bars.refresh(id);
        }
        if *was != boxed {
            let lends = self.nodes.get(id.0).is_some_and(|node| {
                node.flags().contains(Flags::BOX_INHERITED)
            });
            if lends
                || ends_text_in_it(was) != ends_text_in_it(&boxed)
                || was.text_box_trim != boxed.text_box_trim
            {
                passes_on |= Uses::BOX;
            }
            needs |= box_needs(was, &boxed);
            self.anchors.note(id, was, &boxed);
            if was.display == Display::None
                && self.uses_starting
                && self.restyle_appearing(id)
            {
                needs |= Flags::DIRTY_BELOW;
            }
            self.styles[slot] = self.store.intern(&boxed);
            self.store.release(old);
        }
        // Kept on the parent even if it already has it, as a node may
        // have moved here in the style it had.
        let mut on_parent = Flags::NONE;
        if boxed.position != Position::Static
            || boxed.z_index.is_some()
            || boxed.translate.is_some()
        {
            on_parent |= Flags::LAYERED;
        }
        if uses.intersects(Uses::BOX) {
            on_parent |= Flags::BOX_INHERITED;
        }
        if on_parent != Flags::NONE
            && let Some(parent) = self.parent(id)
            && let Some(parent) = self.nodes.get(parent.0)
        {
            parent.insert_flags(on_parent);
        }
        if let Some(Kind::Text(key)) =
            self.nodes.get(id.0).map(|n| n.kind)
            && let Some(text) = self.texts.get_mut(key)
        {
            // Its parent's box says whether it ends in an ellipsis, and
            // what is trimmed off it.
            self.uses[slot] |= Uses::BOX;
            if text.set_ellipsis(ends_text) {
                needs |= Flags::PAINT;
            }
            if text.set_trim(trim) {
                needs |= Flags::LAYOUT | Flags::PAINT;
            }
        }
        needs |= self.pass_on(id, inherited);
        (passes_on, needs)
    }

    /// Has `id` pass `inherited` on, and show text in it if it is text.
    /// Returns what that needs redone.
    fn pass_on(&mut self, id: NodeId, inherited: Inherited) -> Flags {
        let slot = id.slot();
        let before =
            mem::replace(&mut self.inherited[slot], inherited);
        let inherited = &self.inherited[slot];
        let (was, text) = (&before.text, &inherited.text);
        let mut needs = Flags::NONE;
        if before.disabled != inherited.disabled {
            needs |= Flags::ACCESSIBILITY;
        }
        let (had, has) = (before.presence, inherited.presence);
        let recolours = recolours_scrollbars(was, text);
        let kind = self.nodes.get(id.0).map(|n| n.kind);
        needs |= match kind {
            Some(Kind::Text(key)) => {
                set_text(self.texts.get_mut(key), text)
            }
            #[cfg(feature = "text-input")]
            Some(Kind::Field(key)) => {
                set_field(self.typing.fields.get_mut(key), was, text)
            }
            Some(Kind::Custom(key)) => {
                let reads = self.reads(key);
                if reads != Uses::NONE
                    && reads.intersects(before.changes(inherited))
                {
                    Flags::PAINT
                } else {
                    Flags::NONE
                }
            }
            _ => Flags::NONE,
        };
        if recolours {
            self.damage_scrollbars(id);
        }
        if had.visibility != has.visibility {
            needs |= Flags::PAINT | Flags::ACCESSIBILITY;
            if !self.bars.is_empty() {
                self.bars.refresh(id);
            }
        }
        if had.is_found() != has.is_found() {
            self.find_again();
        }
        needs
    }
}
