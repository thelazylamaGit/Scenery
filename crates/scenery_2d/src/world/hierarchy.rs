//! Which object is under which, and the order they are drawn in.

use super::{NodeId, World};
use crate::storage::Id;

impl World {
    /// `id`'s parent, if it has one.
    pub fn parent(&self, id: impl Into<NodeId>) -> Option<NodeId> {
        let row = self.row(id.into())?;
        let parent = self.tree.parent(row)?;
        Some(Id::new(parent, self.tree.generation(parent)))
    }

    /// `id`'s children, in drawing order; none once removed.
    #[cfg(feature = "layout")]
    pub fn children(
        &self,
        id: impl Into<NodeId>,
    ) -> impl Iterator<Item = NodeId> + '_ {
        let id = id.into();
        let first = self
            .row(id)
            .and_then(|_| self.tree.first_child(id.index));
        core::iter::successors(first, |&child| {
            self.tree.next_sibling(child)
        })
        .map(|slot| Id::new(slot, self.tree.generation(slot)))
    }

    /// Moves `id` under `parent` (or to the top level for `None`), drawn
    /// after its new siblings. Its own transform is kept, so it jumps to
    /// where that puts it under the new parent.
    ///
    /// # Panics
    ///
    /// If either has been removed, or `parent` is `id` or below it.
    #[track_caller]
    pub fn set_parent(
        &mut self,
        id: impl Into<NodeId>,
        parent: Option<NodeId>,
    ) {
        let id = id.into();
        let row = self.existing_row(id, "reparenting");
        if let Some(parent) = parent {
            let parent_row = self.row(parent).unwrap_or_else(|| {
                panic!("moving {id:?} under {parent:?}, which has been removed")
            });
            assert!(
                !self.tree.is_within(parent_row, id.index),
                "moving {id:?} under {parent:?} would make it its own ancestor"
            );
        }
        #[cfg(feature = "layout")]
        {
            self.layout.children_changed(self.tree.parent(row));
            self.layout.added(
                parent.map(|parent| parent.index),
                id.index,
                id.generation,
            );
        }
        self.tree.set_parent(row, parent.map(|parent| parent.index));
        self.nodes.touch(row);
    }

    /// Draws `id` after its siblings.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn raise(&mut self, id: impl Into<NodeId>) {
        let row = self.existing_row(id.into(), "raising");
        #[cfg(feature = "layout")]
        self.layout.children_changed(self.tree.parent(row));
        self.tree.raise(row);
        // The order changed but no transform: changed, not moved.
        self.nodes.changed = true;
    }
}
