//! Tooltips: what shows while a node with a
//! [`tooltip`](crate::NodeBuilder::tooltip) has interest.
//!
//! Each is a popover that [interest](super::interest) opens, made when it
//! does and removed once it is out of sight. It goes beside its node, so
//! that a click in it isn't one on that, and is a part of it, so that a
//! stylesheet reaches it from there.

use std::collections::HashMap;

use scenery_ui_style::{Part, Tag};

use super::Ui;
use crate::element::{NodeBuilder, ParentBuilder, Tooltip, div};
use crate::node::NodeId;
use crate::popup::Popover;

/// The tooltips nodes have.
#[derive(Default)]
pub(super) struct Tooltips {
    /// What each node's shows.
    contents: HashMap<NodeId, Tooltip>,
    /// The nodes whose tooltip is there, with it: few, as opening one closes
    /// the last.
    made: Vec<(NodeId, NodeId)>,
}

impl Ui {
    /// Has interest in `id` show `tooltip`.
    pub(super) fn add_tooltip(
        &mut self,
        id: NodeId,
        tooltip: Tooltip,
    ) {
        self.tooltips.contents.insert(id, tooltip);
        self.interests.sources_changed();
    }

    pub(super) fn has_tooltip(&self, id: NodeId) -> bool {
        self.tooltips.contents.contains_key(&id)
    }

    /// What the tooltip of `id` says, if that is known without making it.
    pub(super) fn tooltip_text(&self, id: NodeId) -> Option<&str> {
        self.tooltips.contents.get(&id)?.text()
    }

    /// Makes the tooltip of `id`, if it has one, and has it be what interest
    /// in `id` shows.
    pub(super) fn make_tooltip(
        &mut self,
        id: NodeId,
    ) -> Option<NodeId> {
        let tooltip = div()
            .tag(Tag::Tooltip)
            .popover(Popover::Hint)
            .child(self.tooltips.contents.get(&id)?.make());
        let made = self.mount(self.parent(id)?, tooltip).ok()?;
        self.set_part(made, id, Part::Tooltip);
        self.tooltips.made.push((id, made));
        self.set_access(id, |access| access.interest_for(Some(made)));
        Some(made)
    }

    /// Removes the tooltips that are out of sight.
    pub(super) fn remove_hidden_tooltips(&mut self) {
        while let Some(at) = self
            .tooltips
            .made
            .iter()
            .position(|&(_, tooltip)| !self.is_on_top(tooltip))
        {
            self.remove_tooltip_at(at);
        }
    }

    /// Removes the tooltip of `id`, which is about to go elsewhere.
    pub(super) fn remove_tooltip(&mut self, id: NodeId) {
        let mut made = self.tooltips.made.iter();
        if let Some(at) = made.position(|&(of, _)| of == id) {
            self.remove_tooltip_at(at);
        }
    }

    fn remove_tooltip_at(&mut self, at: usize) {
        let (id, tooltip) = self.tooltips.made.swap_remove(at);
        if self.interest_of(id) == Some(tooltip) {
            self.set_access(id, |access| access.interest_for(None));
        }
        // Refused if it went with what it was in.
        let _ = self.remove(tooltip);
    }

    /// Lets go of what the tooltips of nodes that were removed show.
    pub(super) fn forget_tooltips(&mut self) {
        let nodes = &self.nodes;
        self.tooltips.contents.retain(|id, _| nodes.contains(id.0));
    }
}
