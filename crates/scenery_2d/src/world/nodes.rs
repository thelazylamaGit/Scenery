//! [`Nodes`]: what every object has, one column per field.

use kurbo::Affine;

use crate::Transform;
use crate::kinds::Draws;
use crate::storage::{RowSet, Tree};

/// The columns every node has, indexed by the tree's rows. Columns rather
/// than one struct per node, because `update` walks every node reading a
/// few of them.
#[derive(Debug, Default, Clone)]
pub(super) struct Nodes {
    /// Which kind table, and which row of it, draws the node.
    pub draws: Vec<Draws>,
    /// The transform relative to the parent, as written.
    pub local: Vec<Transform>,
    /// The opacity relative to the parent, as written.
    pub opacity: Vec<f64>,
    /// Whether the node, and so its subtree, is drawn.
    pub shown: Vec<bool>,
    /// The parent's world transform times `local`. Computed.
    pub world: Vec<Affine>,
    /// The node's opacity times its ancestors': what it draws with.
    /// Computed.
    pub total_opacity: Vec<f64>,
    /// What is painted, in drawing order: the drawing order without hidden
    /// subtrees or groups.
    pub drawn: Vec<u32>,
    /// Whether `drawn` is behind `shown`.
    pub drawn_stale: bool,
    /// Whether any node was added, written, moved, shown or hidden since
    /// consumers last caught up. One flag, not a bit per row: consumers
    /// only ask whether anything changed.
    pub changed: bool,
    /// Rows whose computed columns, and their descendants', are behind
    /// what was written. Unlike `changes`, only `update` clears it.
    pub moved: RowSet,
    /// Scratch for `update` and `remove`.
    pub rows: Vec<u32>,
}

impl Nodes {
    /// Adds a row for a new node drawn by `draws`, to be computed at the
    /// next update.
    pub fn push(
        &mut self,
        draws: Draws,
        local: Transform,
        opacity: f64,
    ) {
        let row = self.draws.len() as u32;
        self.draws.push(draws);
        self.local.push(local);
        self.opacity.push(opacity);
        self.shown.push(true);
        self.world.push(Affine::IDENTITY);
        self.total_opacity.push(1.0);
        self.changed = true;
        self.moved.add_row(row);
    }

    /// Marks `row` written: changed for consumers, and for `update` to
    /// recompute with its descendants.
    #[inline]
    pub fn touch(&mut self, row: u32) {
        self.changed = true;
        self.moved.insert(row);
    }

    /// Records that a node was shown or hidden: changed for consumers,
    /// and `drawn` to be rebuilt. Nothing moved, so nothing to recompute.
    #[inline]
    pub fn shown_changed(&mut self) {
        self.changed = true;
        self.drawn_stale = true;
    }

    /// Removes `row`, moving the last row into its place, as the tree
    /// does.
    #[inline]
    pub fn swap_remove(&mut self, row: u32) {
        let r = row as usize;
        let last = (self.draws.len() - 1) as u32;
        // The last row's computed values move with it, so only a pending
        // recompute has to follow.
        self.moved.swap_remove(row, last);
        self.draws.swap_remove(r);
        self.local.swap_remove(r);
        self.opacity.swap_remove(r);
        self.shown.swap_remove(r);
        self.world.swap_remove(r);
        self.total_opacity.swap_remove(r);
        self.changed = true;
    }

    /// Rebuilds `drawn` from the drawing order, stepping over hidden
    /// subtrees and groups: paid when objects come or go, so painting a
    /// frame pays only for what is drawn.
    pub fn collect_drawn(&mut self, tree: &Tree) {
        self.drawn_stale = false;
        self.drawn.clear();
        let order = tree.order();
        let mut at = 0;
        while let Some(&row) = order.get(at) {
            let r = row as usize;
            if self.shown[r] {
                // Groups and cameras are walked through, never painted.
                if self.draws[r].paints() {
                    self.drawn.push(row);
                }
                at += 1;
            } else {
                at += tree.subtree_len(row);
            }
        }
    }

    /// Recomputes `rows`, in drawing order, from their parents' computed
    /// values.
    pub fn propagate<'r>(
        &mut self,
        tree: &Tree,
        rows: impl IntoIterator<Item = &'r u32>,
    ) {
        for &row in rows {
            let r = row as usize;
            if let Some(parent) = tree.parent(row) {
                let p = tree.row_of(parent) as usize;
                self.total_opacity[r] =
                    self.total_opacity[p] * self.opacity[r];
                self.world[r] =
                    self.world[p] * self.local[r].affine();
            } else {
                self.total_opacity[r] = self.opacity[r];
                // Not `IDENTITY * local`, which can turn -0.0 into 0.0.
                self.world[r] = self.local[r].affine();
            }
        }
    }
}
