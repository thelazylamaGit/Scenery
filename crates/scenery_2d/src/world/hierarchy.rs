//! Which object is under which, and the order they are drawn in.

#[cfg(feature = "layout")]
use std::sync::Arc;

use super::{NodeId, World};
use crate::storage::Id;

/// The order of a node's children, as a value a timeline can set:
/// [`World::child_order_mut`] reorders them to match at the next
/// [`update`](World::update), which moves them in a layout and in drawing
/// order. Cheap to clone.
///
/// ```
/// use scenery_2d::{ChildOrder, Group, World};
///
/// let mut world = World::new();
/// let row = world.add(Group);
/// let [a, b, c] = world.add_to(row, [Group, Group, Group]).map(Into::into);
/// let order = world.child_order_mut(row).unwrap();
/// *order = order.moved(c, 0);
/// world.update();
/// assert!(world.children(row).eq([c, a, b]));
/// ```
#[cfg(feature = "layout")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChildOrder(Arc<[NodeId]>);

#[cfg(feature = "layout")]
impl ChildOrder {
    /// `children`, in this order.
    pub fn new(children: impl IntoIterator<Item = NodeId>) -> Self {
        Self(children.into_iter().collect())
    }

    /// This order with `child` moved to `index` among the others, or
    /// added there if it wasn't in it; last for an index past the end.
    #[must_use]
    pub fn moved(&self, child: NodeId, index: usize) -> Self {
        let mut order: Vec<NodeId> = self
            .0
            .iter()
            .copied()
            .filter(|&other| other != child)
            .collect();
        order.insert(index.min(order.len()), child);
        Self(order.into())
    }
}

#[cfg(feature = "layout")]
impl core::ops::Deref for ChildOrder {
    type Target = [NodeId];

    fn deref(&self) -> &[NodeId] {
        &self.0
    }
}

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
        let before = self.tree.parent(row);
        #[cfg(feature = "layout")]
        {
            self.layout.children_changed(before);
            self.layout.added(
                parent.map(|parent| parent.index),
                id.index,
                id.generation,
            );
        }
        self.tree.set_parent(row, parent.map(|parent| parent.index));
        self.nodes.touch(row);
        #[cfg(feature = "layout")]
        {
            self.refresh_order(before);
            self.refresh_order(parent.map(|parent| parent.index));
        }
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
        #[cfg(feature = "layout")]
        self.refresh_order(self.tree.parent(row));
    }

    /// The order of `id`'s children as last set through
    /// [`child_order_mut`](Self::child_order_mut), kept up to date as
    /// they change since; `None` if it never was, or once removed.
    #[cfg(feature = "layout")]
    pub fn child_order(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&ChildOrder> {
        let id = id.into();
        self.row(id)?;
        self.layout.orders.get(id.index)
    }

    /// The order of `id`'s children, mutably, for a timeline to set:
    /// their current order the first time. Children it doesn't list keep
    /// their places ahead of the ones it does, and listed nodes that
    /// aren't `id`'s children are ignored. Applied at the next
    /// [`update`](Self::update). `None` once removed.
    #[cfg(feature = "layout")]
    pub fn child_order_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut ChildOrder> {
        let id = id.into();
        self.row(id)?;
        if self.layout.orders.get(id.index).is_none() {
            let order = ChildOrder::new(self.children(id));
            self.layout.orders.insert(id.index, order);
        }
        self.layout.reordered.push(id.index);
        self.layout.orders.get_mut(id.index)
    }

    /// Reorders the children of each node whose order was written to
    /// match it.
    #[cfg(feature = "layout")]
    pub(super) fn apply_orders(&mut self) {
        let mut reordered =
            std::mem::take(&mut self.layout.reordered);
        reordered.sort_unstable();
        reordered.dedup();
        for &parent in &reordered {
            let Some(order) = self.layout.orders.get(parent) else {
                continue;
            };
            let current = self.tree.children(parent).map(|slot| {
                Id::new(slot, self.tree.generation(slot))
            });
            if current.eq(order.iter().copied()) {
                continue;
            }
            let order = order.clone();
            for &child in order.iter() {
                if let Some(row) = self.row(child)
                    && self.tree.parent(row) == Some(parent)
                {
                    self.tree.set_parent(row, Some(parent));
                }
            }
            self.layout.children_changed(Some(parent));
            self.nodes.changed = true;
            // Without the nodes that weren't its children.
            self.refresh_order(Some(parent));
        }
        reordered.clear();
        self.layout.reordered = reordered;
    }

    /// Brings the stored order of `parent`'s children (a slot), if it has
    /// one, up to date with the tree.
    #[cfg(feature = "layout")]
    pub(super) fn refresh_order(&mut self, parent: Option<u32>) {
        let Some(parent) = parent else { return };
        if self.layout.orders.is_empty()
            || self.layout.orders.get(parent).is_none()
        {
            return;
        }
        let order =
            ChildOrder::new(self.tree.children(parent).map(|slot| {
                Id::new(slot, self.tree.generation(slot))
            }));
        self.layout.orders.insert(parent, order);
    }
}
