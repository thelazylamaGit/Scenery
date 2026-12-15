//! [`Nodes`]: what every object has, one column per field.

use core::mem;

use kurbo::Affine;

use crate::Transform;
use crate::kinds::Draws;
use crate::storage::{RowSet, Tree};

/// Subtrees up to this size are walked, checking each row; larger ones
/// find their live rows in `live` instead.
const SMALL_SUBTREE: usize = 64;

/// The columns every node has, indexed by the tree's rows. Columns rather
/// than one struct per node, because `update` walks every node reading a
/// few of them.
#[derive(Debug, Default, Clone)]
pub(super) struct Nodes {
    /// Which kind table, and which row of it, draws the node.
    pub draws: Vec<Draws>,
    /// The transform relative to the parent, as written.
    pub local: Vec<Transform>,
    /// Where layout places the node, added to `local`'s position: zero
    /// outside a layout.
    #[cfg(feature = "layout")]
    pub layout_offset: Vec<kurbo::Vec2>,
    /// The opacity relative to the parent, as written.
    pub opacity: Vec<f64>,
    /// Whether the node, and so its subtree, is active: drawn and kept
    /// up to date.
    pub active: Vec<bool>,
    /// The parent's world transform times `local`. Computed.
    pub world: Vec<Affine>,
    /// The node's opacity times its ancestors': what it draws with.
    /// Computed.
    pub total_opacity: Vec<f64>,
    /// What is painted, in drawing order: the drawing order without
    /// inactive subtrees or groups.
    pub drawn: Vec<u32>,
    /// What is kept up to date, in drawing order: the drawing order
    /// without inactive subtrees.
    pub live: Vec<u32>,
    /// Whether `drawn` and `live` are behind `active`.
    pub drawn_stale: bool,
    /// Whether any node was added, written, moved, activated or
    /// deactivated since consumers last caught up. One flag, not a bit
    /// per row: consumers only ask whether anything changed.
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
        active: bool,
    ) {
        let row = self.draws.len() as u32;
        self.draws.push(draws);
        self.local.push(local);
        #[cfg(feature = "layout")]
        self.layout_offset.push(kurbo::Vec2::ZERO);
        self.opacity.push(opacity);
        self.active.push(active);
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

    /// Records that `row` was activated, or may have been: changed for
    /// consumers, `drawn` and `live` to be rebuilt, and its subtree
    /// recomputed, which `update` skipped while it was inactive.
    #[inline]
    pub fn activated(&mut self, row: u32) {
        self.touch(row);
        self.drawn_stale = true;
    }

    /// Records that a row was deactivated: changed for consumers, and
    /// `drawn` and `live` to be rebuilt. Nothing to recompute.
    #[inline]
    pub fn deactivated(&mut self) {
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
        #[cfg(feature = "layout")]
        self.layout_offset.swap_remove(r);
        self.opacity.swap_remove(r);
        self.active.swap_remove(r);
        self.world.swap_remove(r);
        self.total_opacity.swap_remove(r);
        self.changed = true;
    }

    /// Rebuilds `drawn` and `live` from the drawing order, stepping over
    /// inactive subtrees: paid when objects come or go, so painting and
    /// updating a frame pay only for what is in the scene.
    pub fn collect_drawn(&mut self, tree: &Tree) {
        self.drawn_stale = false;
        self.drawn.clear();
        self.live.clear();
        let order = tree.order();
        let mut at = 0;
        while let Some(&row) = order.get(at) {
            let r = row as usize;
            if self.active[r] {
                self.live.push(row);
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

    /// Recomputes every live row from its parent, in drawing order.
    pub fn propagate_all(&mut self, tree: &Tree) {
        let live = mem::take(&mut self.live);
        for &row in &live {
            self.compute(tree, row);
        }
        self.live = live;
    }

    /// Recomputes `row` and its subtree from `row`'s parent, stepping
    /// over inactive subtrees: they are recomputed when activated.
    ///
    /// A small subtree under an inactive ancestor is still recomputed,
    /// from that ancestor's stale values: harmless, since it isn't drawn
    /// and is recomputed again when the ancestor returns, and cheaper
    /// than checking every written row's ancestors.
    #[inline(always)]
    pub fn propagate_subtree(&mut self, tree: &Tree, row: u32) {
        let len = tree.subtree_len(row);
        // Most written rows are leaves: no run to walk.
        if len == 1 {
            if self.active[row as usize] {
                self.compute(tree, row);
            }
            return;
        }
        if len <= SMALL_SUBTREE {
            self.propagate_run(tree, tree.subtree_rows(row));
            return;
        }
        // `live` holds the subtree's live rows side by side, none if `row`
        // isn't live: two binary searches skip any number of inactive
        // ones.
        let start = tree.position(row);
        let first = self
            .live
            .partition_point(|&live| tree.position(live) < start);
        let count = self.live[first..].partition_point(|&live| {
            tree.position(live) < start + len
        });
        let live = mem::take(&mut self.live);
        for &row in &live[first..first + count] {
            self.compute(tree, row);
        }
        self.live = live;
    }

    /// Recomputes `run`, a stretch of the drawing order whose parents are
    /// current, stepping over its inactive subtrees.
    #[inline(always)]
    fn propagate_run(&mut self, tree: &Tree, run: &[u32]) {
        let mut at = 0;
        while let Some(&row) = run.get(at) {
            if self.active[row as usize] {
                self.compute(tree, row);
                at += 1;
            } else {
                at += tree.subtree_len(row);
            }
        }
    }

    /// Recomputes `row`'s world transform and opacity from its parent's.
    #[inline(always)]
    fn compute(&mut self, tree: &Tree, row: u32) {
        let r = row as usize;
        if let Some(parent) = tree.parent(row) {
            let p = tree.row_of(parent) as usize;
            self.total_opacity[r] =
                self.total_opacity[p] * self.opacity[r];
            self.world[r] = self.world[p] * self.local(r).affine();
        } else {
            self.total_opacity[r] = self.opacity[r];
            // Not `IDENTITY * local`, which can turn -0.0 into 0.0.
            self.world[r] = self.local(r).affine();
        }
    }

    /// Row `r`'s transform relative to its parent, its layout offset
    /// added: the offset is a translation applied before `local`, so it
    /// adds to the position exactly.
    #[inline(always)]
    fn local(&self, r: usize) -> Transform {
        #[cfg(feature = "layout")]
        if self.layout_offset[r] != kurbo::Vec2::ZERO {
            let mut local = self.local[r];
            local.position += self.layout_offset[r];
            return local;
        }
        self.local[r]
    }
}
