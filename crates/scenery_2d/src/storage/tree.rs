//! [`Tree`]: which node is whose parent, and the order nodes are drawn in.

use super::Slots;

/// The hierarchy of a world's nodes, kept dense: row `r` of every node
/// column belongs to the same node. Owners of other columns mirror
/// [`insert`](Self::insert) and [`swap_remove`](Self::swap_remove).
///
/// Each node's children are a doubly linked list by slot, in drawing
/// order, so adding, removing, raising and reparenting are O(1) and a
/// subtree is walked without searching. Nodes are drawn depth first: a
/// parent, then its children. The flat drawing order is derived and only
/// rebuilt after the hierarchy changes, which a timeline does rarely.
#[derive(Debug, Default, Clone)]
pub(crate) struct Tree {
    slots: Slots,
    /// Per row: the node's slot.
    slot: Vec<u32>,
    /// Per row: the parent's slot.
    parent: Vec<Option<u32>>,
    /// Per slot: the node's place among its siblings and its children.
    links: Vec<Links>,
    /// The top-level nodes, as a list like any node's children.
    roots: Ends,
    /// Rows in drawing order, parents before children, so every subtree
    /// is a run of it.
    order: Vec<u32>,
    /// Per row, built with `order`: where the node's subtree starts in
    /// `order`, and how many nodes it holds.
    runs: Vec<Run>,
    /// Whether the hierarchy changed since `order` was built.
    stale: bool,
    stack: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Run {
    start: u32,
    len: u32,
}

#[derive(Debug, Clone, Copy)]
struct Ends {
    first: u32,
    last: u32,
}

impl Default for Ends {
    fn default() -> Self {
        Self {
            first: NONE,
            last: NONE,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Links {
    children: Ends,
    previous: u32,
    next: u32,
}

const NONE: u32 = u32::MAX;

impl Tree {
    /// A new node under `parent` (a slot in use, or none), after its
    /// siblings. Returns its slot, generation and row.
    pub fn insert(&mut self, parent: Option<u32>) -> (u32, u32, u32) {
        let row = u32::try_from(self.slot.len())
            .expect("a world holds fewer than 2^32 nodes");
        let (slot, generation) = self.slots.insert(row);
        if slot as usize == self.links.len() {
            self.links.push(Links::default());
        }
        self.links[slot as usize].children = Ends::default();
        self.slot.push(slot);
        self.parent.push(parent);
        self.append(slot, parent);
        self.stale = true;
        (slot, generation, row)
    }

    /// Removes the node in `row`, moving the last row into its place;
    /// owners of other columns do the same. Its children must already be
    /// gone. Returns the slot of the node that moved, if one did.
    #[inline]
    pub fn swap_remove(&mut self, row: u32) -> Option<u32> {
        let r = row as usize;
        let slot = self.slot[r];
        debug_assert_eq!(
            self.links[slot as usize].children.first, NONE,
            "a node is removed after its children"
        );
        self.unlink(slot, self.parent(row));
        self.slots.remove(slot);
        self.slot.swap_remove(r);
        self.parent.swap_remove(r);
        self.stale = true;
        let moved = self.slot.get(r).copied()?;
        self.slots.moved(moved, row);
        Some(moved)
    }

    #[inline]
    pub fn row(&self, slot: u32, generation: u32) -> Option<u32> {
        self.slots.row(slot, generation)
    }

    #[inline]
    pub fn row_of(&self, slot: u32) -> u32 {
        self.slots.row_of(slot)
    }

    /// The slot of the node in `row`.
    #[inline]
    pub fn slot(&self, row: u32) -> u32 {
        self.slot[row as usize]
    }

    pub fn generation(&self, slot: u32) -> u32 {
        self.slots.generation(slot)
    }

    #[inline]
    pub fn parent(&self, row: u32) -> Option<u32> {
        self.parent[row as usize]
    }

    pub fn len(&self) -> usize {
        self.slot.len()
    }

    /// Whether `ancestor` (a slot) is `row`'s node or above it.
    pub fn is_within(&self, row: u32, ancestor: u32) -> bool {
        let mut current = Some(self.slot[row as usize]);
        while let Some(slot) = current {
            if slot == ancestor {
                return true;
            }
            current = self.parent(self.row_of(slot));
        }
        false
    }

    /// Moves the node in `row` under `parent`, last among its new
    /// siblings. The caller has checked this makes no cycle.
    pub fn set_parent(&mut self, row: u32, parent: Option<u32>) {
        let slot = self.slot[row as usize];
        self.unlink(slot, self.parent(row));
        self.parent[row as usize] = parent;
        self.append(slot, parent);
        self.stale = true;
    }

    /// Draws the node in `row` after its current siblings.
    pub fn raise(&mut self, row: u32) {
        self.set_parent(row, self.parent(row));
    }

    /// The first child of the node in `slot`, if it has any.
    #[cfg(feature = "layout")]
    #[inline]
    pub fn first_child(&self, slot: u32) -> Option<u32> {
        some(self.links[slot as usize].children.first)
    }

    /// The node after the one in `slot` among its siblings, if any.
    #[cfg(feature = "layout")]
    #[inline]
    pub fn next_sibling(&self, slot: u32) -> Option<u32> {
        some(self.links[slot as usize].next)
    }

    /// The children of the node in `slot`, first to last, by slot.
    #[cfg(feature = "layout")]
    pub fn children(
        &self,
        slot: u32,
    ) -> impl Iterator<Item = u32> + '_ {
        core::iter::successors(self.first_child(slot), |&child| {
            self.next_sibling(child)
        })
    }

    /// Whether the node in `row` has children.
    #[cfg(test)]
    pub fn has_children(&self, row: u32) -> bool {
        self.links[self.slot[row as usize] as usize].children.first
            != NONE
    }

    /// The rows of `row`'s subtree in drawing order, parents first: a run
    /// of [`order`](Self::order), so only while that is current.
    #[inline]
    pub fn subtree_rows(&self, row: u32) -> &[u32] {
        debug_assert!(!self.stale, "the order is current");
        let Run { start, len } = self.runs[row as usize];
        &self.order[start as usize..(start + len) as usize]
    }

    /// Where `row` is in [`order`](Self::order), so only while that is
    /// current.
    #[inline]
    pub fn position(&self, row: u32) -> usize {
        debug_assert!(!self.stale, "the order is current");
        self.runs[row as usize].start as usize
    }

    /// How many nodes `row`'s subtree holds, itself included: how far to
    /// jump in [`order`](Self::order) to skip it.
    #[inline]
    pub fn subtree_len(&self, row: u32) -> usize {
        debug_assert!(!self.stale, "the order is current");
        self.runs[row as usize].len as usize
    }

    /// The rows of `row`'s subtree, parents before children, into `out`,
    /// whether or not the order is current.
    pub fn subtree(&mut self, row: u32, out: &mut Vec<u32>) {
        out.clear();
        let mut stack = std::mem::take(&mut self.stack);
        stack.clear();
        stack.push(self.slot[row as usize]);
        while let Some(slot) = stack.pop() {
            out.push(self.row_of(slot));
            self.push_children(slot, &mut stack);
        }
        self.stack = stack;
    }

    /// Whether the hierarchy changed since the order was last built.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Rows in drawing order: built by [`update`](Self::update).
    pub fn order(&self) -> &[u32] {
        debug_assert!(!self.stale, "the order is current");
        &self.order
    }

    /// Rebuilds the drawing order if the hierarchy changed. Returns
    /// whether it did.
    pub fn update(&mut self) -> bool {
        if !self.stale {
            return false;
        }
        self.stale = false;
        self.order.clear();
        let mut stack = std::mem::take(&mut self.stack);
        stack.clear();
        push_list(&self.links, self.roots, &mut stack);
        self.runs.resize(self.slot.len(), Run::default());
        while let Some(slot) = stack.pop() {
            let row = self.slots.row_of(slot);
            self.runs[row as usize] = Run {
                start: self.order.len() as u32,
                len: 1,
            };
            self.order.push(row);
            self.push_children(slot, &mut stack);
        }
        self.stack = stack;
        // Children come after their parent, so walking backwards adds
        // each finished subtree to its parent's.
        for &row in self.order.iter().rev() {
            if let Some(parent) = self.parent(row) {
                let len = self.runs[row as usize].len;
                self.runs[self.slots.row_of(parent) as usize].len +=
                    len;
            }
        }
        true
    }

    /// Pushes `slot`'s children so they pop first to last.
    fn push_children(&self, slot: u32, stack: &mut Vec<u32>) {
        push_list(
            &self.links,
            self.links[slot as usize].children,
            stack,
        );
    }

    fn list(&mut self, parent: Option<u32>) -> &mut Ends {
        match parent {
            Some(parent) => &mut self.links[parent as usize].children,
            None => &mut self.roots,
        }
    }

    fn append(&mut self, slot: u32, parent: Option<u32>) {
        let last = self.list(parent).last;
        let links = &mut self.links[slot as usize];
        links.previous = last;
        links.next = NONE;
        match last {
            NONE => self.list(parent).first = slot,
            last => self.links[last as usize].next = slot,
        }
        self.list(parent).last = slot;
    }

    fn unlink(&mut self, slot: u32, parent: Option<u32>) {
        let Links { previous, next, .. } = self.links[slot as usize];
        match previous {
            NONE => self.list(parent).first = next,
            previous => self.links[previous as usize].next = next,
        }
        match next {
            NONE => self.list(parent).last = previous,
            next => self.links[next as usize].previous = previous,
        }
    }
}

/// `slot`, unless it is [`NONE`].
#[cfg(feature = "layout")]
#[inline]
fn some(slot: u32) -> Option<u32> {
    (slot != NONE).then_some(slot)
}

/// Pushes the nodes of `list` so they pop first to last.
fn push_list(links: &[Links], list: Ends, stack: &mut Vec<u32>) {
    let mut node = list.last;
    while node != NONE {
        stack.push(node);
        node = links[node as usize].previous;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(tree: &Tree, slots: &[u32]) -> Vec<u32> {
        slots.iter().map(|&slot| tree.row_of(slot)).collect()
    }

    #[test]
    fn draws_children_after_their_parent_and_before_later_roots() {
        let mut tree = Tree::default();
        let (a, _, _) = tree.insert(None);
        let (b, _, _) = tree.insert(None);
        let (a1, _, _) = tree.insert(Some(a));
        let (a1x, _, _) = tree.insert(Some(a1));
        let (a2, _, _) = tree.insert(Some(a));
        tree.update();
        assert_eq!(tree.order(), rows(&tree, &[a, a1, a1x, a2, b]));
        let mut subtree = Vec::new();
        tree.subtree(tree.row_of(a), &mut subtree);
        assert_eq!(subtree, rows(&tree, &[a, a1, a1x, a2]));
        assert_eq!(tree.subtree_rows(tree.row_of(a)), subtree);
        assert_eq!(
            tree.subtree_rows(tree.row_of(a1)),
            rows(&tree, &[a1, a1x])
        );
        assert_eq!(
            tree.subtree_rows(tree.row_of(b)),
            rows(&tree, &[b])
        );
        assert!(tree.has_children(tree.row_of(a1)));
        assert!(!tree.has_children(tree.row_of(b)));
    }

    #[test]
    fn raising_and_reparenting_reorder() {
        let mut tree = Tree::default();
        let (a, _, _) = tree.insert(None);
        let (b, _, _) = tree.insert(None);
        let (c, _, _) = tree.insert(None);
        tree.raise(tree.row_of(a));
        tree.update();
        assert_eq!(tree.order(), rows(&tree, &[b, c, a]));
        tree.set_parent(tree.row_of(b), Some(c));
        tree.update();
        assert_eq!(tree.order(), rows(&tree, &[c, b, a]));
        assert!(tree.is_within(tree.row_of(b), c));
        assert!(!tree.is_within(tree.row_of(c), b));
    }

    #[test]
    fn removal_unlinks_and_moves_the_last_node() {
        let mut tree = Tree::default();
        let (a, a_gen, _) = tree.insert(None);
        let (b, _, _) = tree.insert(None);
        let (c, c_gen, _) = tree.insert(None);
        assert_eq!(tree.swap_remove(tree.row_of(a)), Some(c));
        assert_eq!(tree.row(a, a_gen), None);
        assert_eq!(tree.row(c, c_gen), Some(0));
        tree.update();
        assert_eq!(tree.order(), rows(&tree, &[b, c]));
        // A reused slot starts with no children of its own.
        let (d, _, _) = tree.insert(Some(b));
        assert_eq!(d, a);
        tree.update();
        assert_eq!(tree.order(), rows(&tree, &[b, d, c]));
    }

    /// Per slot: its parent and when it last joined a sibling list (later
    /// is drawn later); `None` once removed.
    type Model = Vec<Option<(Option<u32>, u64)>>;

    /// The drawing order rebuilt from scratch out of each node's parent
    /// and age.
    fn order_from(
        model: &Model,
        parent: Option<u32>,
        out: &mut Vec<u32>,
    ) {
        let mut children: Vec<(u64, u32)> = (0..model.len() as u32)
            .filter_map(|slot| match model[slot as usize] {
                Some((p, age)) if p == parent => Some((age, slot)),
                _ => None,
            })
            .collect();
        children.sort_unstable();
        for (_, slot) in children {
            out.push(slot);
            order_from(model, Some(slot), out);
        }
    }

    /// Random inserts, leaf removals, raises and moves, checked against
    /// the order rebuilt from each node's parent and age.
    #[test]
    fn matches_a_rebuild_from_parents_after_random_edits() {
        let mut tree = Tree::default();
        let mut model: Model = Vec::new();
        let mut age = 0u64;
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut random = |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound.max(1) as u64) as usize
        };
        for _ in 0..3000 {
            let alive: Vec<u32> = (0..model.len() as u32)
                .filter(|&slot| model[slot as usize].is_some())
                .collect();
            let any =
                |r: usize| alive.get(r % alive.len().max(1)).copied();
            match random(4) {
                0 | 1 => {
                    let parent = if random(3) == 0 {
                        None
                    } else {
                        any(random(1000))
                    };
                    let (slot, _, _) = tree.insert(parent);
                    if slot as usize >= model.len() {
                        model.resize(slot as usize + 1, None);
                    }
                    model[slot as usize] = Some((parent, age));
                    age += 1;
                }
                2 => {
                    let leaves: Vec<u32> = alive
                        .iter()
                        .copied()
                        .filter(|&slot| {
                            !tree.has_children(tree.row_of(slot))
                        })
                        .collect();
                    if let Some(&slot) =
                        leaves.get(random(leaves.len()))
                    {
                        tree.swap_remove(tree.row_of(slot));
                        model[slot as usize] = None;
                    }
                }
                _ => {
                    let (Some(slot), Some(target)) =
                        (any(random(1000)), any(random(1000)))
                    else {
                        continue;
                    };
                    let parent = (random(4) != 0).then_some(target);
                    if parent.is_none_or(|p| {
                        !tree.is_within(tree.row_of(p), slot)
                    }) {
                        tree.set_parent(tree.row_of(slot), parent);
                        model[slot as usize] = Some((parent, age));
                        age += 1;
                    }
                }
            }
        }
        tree.update();
        let mut expected = Vec::new();
        order_from(&model, None, &mut expected);
        assert!(expected.len() > 100, "the tree grew");
        assert_eq!(tree.order(), rows(&tree, &expected));
        let mut subtree = Vec::new();
        for row in 0..tree.len() as u32 {
            tree.subtree(row, &mut subtree);
            assert_eq!(tree.subtree_rows(row), subtree);
        }
    }
}
