//! The nodes that [`show`] and [`each`] put in and take out.
//!
//! Each leaves a marker among its parent's children, which nothing but
//! this and the links between nodes sees, as web frameworks leave a
//! comment. Its nodes go just before it. So it makes no box, and what is
//! around it can come and go.

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::rc::Rc;

use reactive_graph::owner::Owner;

use super::tracked::Tracked;
use super::virtualized::Virtualized;
use crate::element::{Child, Condition, IntoChild};
use crate::node::NodeId;
use crate::ui::Ui;

/// Names a region: when it was made, then its marker. One is always made
/// before those in it, so in this order they run from the outside in, and
/// what is taken out never runs with a value it wasn't meant to see.
pub(crate) type RegionName = (u64, NodeId);

/// What decides which nodes are before a marker.
pub(crate) trait Contents {
    /// Asks its closure again if what that read changed, and puts in and
    /// takes out nodes before the marker `at`.
    fn update(
        &mut self,
        tracked: &Tracked<RegionName>,
        ui: &mut Ui,
        at: NodeId,
    );

    /// Adds what it put in to `into`, in order: nodes, and the markers of
    /// regions directly in it.
    fn list(&self, into: &mut Vec<NodeId>);

    /// Whether [`fill`](Self::fill) is to be called after layout.
    fn fills(&self) -> bool {
        false
    }

    /// Brings what is before the marker `at` in line with where layout
    /// put it and what of it can be seen. Returns whether that changed
    /// anything, so that it is to be laid out and asked again.
    fn fill(&mut self, _ui: &mut Ui, _at: NodeId) -> bool {
        false
    }

    /// Has row `row` brought into view by the next [`fill`](Self::fill).
    fn go_to(&mut self, _row: usize) {}

    /// Which row `id` is in, if it is told to assistive technology.
    fn place_of(&self, _ui: &Ui, _id: NodeId) -> Option<usize> {
        None
    }

    /// How many rows there are, made or not, if that is told.
    fn count(&self) -> Option<usize> {
        None
    }
}

pub(crate) struct Region {
    tracked: Tracked<RegionName>,
    contents: Box<dyn Contents>,
}

impl Region {
    /// Which row `id` is in, if that is told to assistive technology.
    pub(crate) fn place_of(
        &self,
        ui: &Ui,
        id: NodeId,
    ) -> Option<usize> {
        self.contents.place_of(ui, id)
    }

    /// Has row `row` brought into view after the next layout.
    pub(crate) fn go_to(&mut self, row: usize) {
        self.contents.go_to(row);
    }

    /// How many rows there are, if that is told.
    pub(crate) fn count(&self) -> Option<usize> {
        self.contents.count()
    }
}

type Make = Box<dyn Fn() -> Child>;

/// Nodes that are there only while a condition holds; made with [`show`].
#[must_use]
pub struct Show {
    holds: Box<dyn Fn() -> bool>,
    what: Make,
    fallback: Option<Make>,
}

/// What `what` makes, in the tree only while `condition` holds: a `bool`,
/// or a closure, called again when a signal it read changes.
///
/// `what` is called each time the condition comes to hold, and what it
/// makes goes when it no longer does, signals and effects included. No
/// closure in it runs once the condition doesn't hold, so one can rely on
/// it. To keep nodes and their state while they can't be seen, set
/// [`display`](crate::style::Styled::display) from a closure instead.
///
/// It makes no box: its nodes are children of the one it is in.
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, div, show};
///
/// let user = RwSignal::new(None::<String>);
/// let header = div().child("Scenery").child(
///     show(
///         move || user.with(Option::is_some),
///         move || div().child(move || user.get().unwrap_or_default()),
///     )
///     .fallback(|| "Signed out"),
/// );
/// # let _ = header;
/// ```
pub fn show<C: IntoChild>(
    condition: impl Into<Condition>,
    what: impl Fn() -> C + 'static,
) -> Show {
    Show {
        holds: condition.into().into_closure(),
        what: Box::new(move || what().into_child()),
        fallback: None,
    }
}

impl Show {
    /// This, with what `fallback` makes while the condition doesn't hold.
    pub fn fallback<C: IntoChild>(
        mut self,
        fallback: impl Fn() -> C + 'static,
    ) -> Self {
        self.fallback =
            Some(Box::new(move || fallback().into_child()));
        self
    }
}

impl IntoChild for Show {
    fn into_child(self) -> Child {
        Child::region(Box::new(Shown {
            show: self,
            held: None,
            node: None,
        }))
    }
}

impl fmt::Debug for Show {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Show").finish_non_exhaustive()
    }
}

/// A [`Show`] in the tree.
struct Shown {
    show: Show,
    /// What the condition last was.
    held: Option<bool>,
    node: Option<NodeId>,
}

impl Contents for Shown {
    fn update(
        &mut self,
        tracked: &Tracked<RegionName>,
        ui: &mut Ui,
        at: NodeId,
    ) {
        let holds = tracked.run(&self.show.holds);
        if holds.is_none() || holds == self.held {
            return;
        }
        self.held = holds;
        if let Some(node) = self.node.take() {
            ui.take_out(node);
        }
        let make = match holds {
            Some(true) => Some(&self.show.what),
            _ => self.show.fallback.as_ref(),
        };
        self.node = make.map(|make| ui.put_in(at, at, make));
    }

    fn list(&self, into: &mut Vec<NodeId>) {
        into.extend(self.node);
    }
}

/// What `make` makes, made again when a signal it read changes.
pub(crate) fn remade(make: Rc<dyn Fn() -> Child>) -> Child {
    Child::region(Box::new(Remade { make, node: None }))
}

/// What [`remade`] puts in the tree.
struct Remade {
    make: Rc<dyn Fn() -> Child>,
    node: Option<NodeId>,
}

impl Contents for Remade {
    fn update(
        &mut self,
        tracked: &Tracked<RegionName>,
        ui: &mut Ui,
        at: NodeId,
    ) {
        let owner = Owner::default();
        let Some(child) = owner.with(|| tracked.run(&*self.make))
        else {
            return;
        };
        if let Some(node) = self.node.take() {
            ui.take_out(node);
        }
        self.node = Some(ui.put_in_owned(at, at, owner, child));
    }

    fn list(&self, into: &mut Vec<NodeId>) {
        into.extend(self.node);
    }
}

/// A row for each item of a list; made with [`each`].
#[must_use]
pub struct Each<I, F, R> {
    items: I,
    key: F,
    row: R,
}

/// What `row` makes for each of `items`, a closure called again when a
/// signal it read changes.
///
/// `key` says which item is which. An item whose key was there keeps the
/// row it has, with its state, and the row is moved if the item was; `row`
/// is called only for keys that are new, and what it made goes with its
/// item. So give a row signals for what changes about its item, as it
/// isn't made again. Items with the same key are told apart by their
/// order.
///
/// It makes no box: the rows are children of the one it is in.
///
/// ```
/// use scenery_ui::{ArcRwSignal, ParentBuilder, RwSignal, div, each};
///
/// #[derive(Clone)]
/// struct Track {
///     id: u32,
///     name: ArcRwSignal<String>,
/// }
///
/// let tracks = RwSignal::new(Vec::<Track>::new());
/// let list = div().child(each(
///     move || tracks.get(),
///     |track| track.id,
///     |track| div().child(move || track.name.get()),
/// ));
/// # let _ = list;
/// ```
pub fn each<L, K, C, I, F, R>(
    items: I,
    key: F,
    row: R,
) -> Each<I, F, R>
where
    L: IntoIterator + 'static,
    K: Eq + Hash + 'static,
    C: IntoChild,
    I: Fn() -> L + 'static,
    F: Fn(&L::Item) -> K + 'static,
    R: Fn(L::Item) -> C + 'static,
{
    Each { items, key, row }
}

impl<I, F, R> Each<I, F, R> {
    /// This, making only the rows near what can be seen, for a list of
    /// many: an empty box stands in for each run of the others.
    ///
    /// Rows may be of any height. It scrolls with the nearest container
    /// that does, which must be of a limited height, and goes down: in a
    /// block, or a flex column. What is in view stays where it is as
    /// others are made and measured, and as items come and go above.
    ///
    /// A row goes when it is scrolled well out of view and is made again
    /// when it comes back, so what it is to remember belongs in its item.
    /// The first and last rows stay, as do the one with keyboard focus
    /// and those next to it, for Tab to reach.
    ///
    /// ```
    /// use scenery_ui::style::{Overflow, Styled, px};
    /// use scenery_ui::{ParentBuilder, RwSignal, div, each};
    ///
    /// let lines = RwSignal::new((0..100_000).collect::<Vec<u32>>());
    /// let log = div().height(px(400.0)).overflow_y(Overflow::Auto).child(
    ///     each(
    ///         move || lines.get(),
    ///         |line| *line,
    ///         |line| div().child(format!("Line {line}")),
    ///     )
    ///     .virtualized(),
    /// );
    /// # let _ = log;
    /// ```
    #[must_use]
    pub fn virtualized<L, K, C>(self) -> impl IntoChild
    where
        L: IntoIterator + 'static,
        L::Item: Clone,
        K: Eq + Hash + 'static,
        C: IntoChild,
        I: Fn() -> L + 'static,
        F: Fn(&L::Item) -> K + 'static,
        R: Fn(L::Item) -> C + 'static,
    {
        let Self { items, key, row } = self;
        Child::region(Box::new(Virtualized::new(
            move || items().into_iter().collect(),
            key,
            move |item| row(item).into_child(),
        )))
    }
}

impl<L, K, C, I, F, R> IntoChild for Each<I, F, R>
where
    L: IntoIterator + 'static,
    K: Eq + Hash + 'static,
    C: IntoChild,
    I: Fn() -> L + 'static,
    F: Fn(&L::Item) -> K + 'static,
    R: Fn(L::Item) -> C + 'static,
{
    fn into_child(self) -> Child {
        let Self { items, key, row } = self;
        Child::region(Box::new(Rows {
            items: move || items().into_iter().collect(),
            key,
            row: move |item| row(item).into_child(),
            rows: Vec::new(),
        }))
    }
}

impl<I, F, R> fmt::Debug for Each<I, F, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Each").finish_non_exhaustive()
    }
}

struct Row<K> {
    key: K,
    node: NodeId,
}

/// An [`Each`] in the tree.
struct Rows<I, F, R, K> {
    items: I,
    key: F,
    row: R,
    rows: Vec<Row<K>>,
}

impl<T, K, I, F, R> Contents for Rows<I, F, R, K>
where
    K: Eq + Hash,
    I: Fn() -> Vec<T>,
    F: Fn(&T) -> K,
    R: Fn(T) -> Child,
{
    fn update(
        &mut self,
        tracked: &Tracked<RegionName>,
        ui: &mut Ui,
        at: NodeId,
    ) {
        let Some(items) = tracked.run(&self.items) else {
            return;
        };
        let keys: Vec<K> = items.iter().map(&self.key).collect();

        // Most changes are to a few rows, so those before and after them
        // are matched without a map.
        let same = |(row, key): &(&Row<K>, &K)| row.key == **key;
        let before =
            self.rows.iter().zip(&keys).take_while(same).count();
        let after = self.rows[before..]
            .iter()
            .rev()
            .zip(keys[before..].iter().rev())
            .take_while(same)
            .count();
        let count = keys.len() - before - after;
        let rest = self.rows.split_off(self.rows.len() - after);
        let old = self.rows.split_off(before);

        let from = match_up(
            old.iter().map(|row| &row.key),
            &keys[before..before + count],
        );
        let mut kept = vec![false; old.len()];
        for &from in from.iter().flatten() {
            kept[from] = true;
        }
        let mut old: Vec<_> = old.into_iter().map(Some).collect();
        for (row, kept) in old.iter_mut().zip(kept) {
            if !kept && let Some(row) = row.take() {
                ui.take_out(row.node);
            }
        }

        // What each row goes before if it isn't in place: the next that
        // is.
        let stays = longest_increasing(&from);
        let mut next = match rest.first() {
            Some(row) => ui.start_of(row.node, at),
            None => at,
        };
        let mut goes_before = vec![next; count];
        for place in (0..count).rev() {
            goes_before[place] = next;
            if stays[place]
                && let Some(from) = from[place]
                && let Some(row) = &old[from]
            {
                next = ui.start_of(row.node, next);
            }
        }

        let new = keys.into_iter().zip(items).skip(before);
        for (place, (key, item)) in new.take(count).enumerate() {
            let next = goes_before[place];
            let row = from[place].and_then(|from| old[from].take());
            let row = if let Some(row) = row {
                if !stays[place] {
                    ui.shift(row.node, next);
                }
                row
            } else {
                let node = ui.put_in(at, next, || (self.row)(item));
                Row { key, node }
            };
            self.rows.push(row);
        }
        self.rows.extend(rest);
    }

    fn list(&self, into: &mut Vec<NodeId>) {
        into.extend(self.rows.iter().map(|row| row.node));
    }
}

/// Where in `old` each of `keys` is, each of `old` once. Those before and
/// after a change are matched without a map.
pub(super) fn same<K: Eq + Hash>(
    old: &[K],
    keys: &[K],
) -> Vec<Option<usize>> {
    let same = |(old, key): &(&K, &K)| old == key;
    let before = old.iter().zip(keys).take_while(same).count();
    let (rest, new) = (&old[before..], &keys[before..]);
    let after = rest
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(same)
        .count();
    let changed = match_up(
        rest[..rest.len() - after].iter(),
        &new[..new.len() - after],
    );
    (0..before)
        .map(Some)
        .chain(changed.into_iter().map(|at| Some(at? + before)))
        .chain((old.len() - after..old.len()).map(Some))
        .collect()
}

/// Where in `old` the row for each of `keys` is, each row once.
fn match_up<'a, K: Eq + Hash + 'a>(
    old: impl DoubleEndedIterator<Item = &'a K> + ExactSizeIterator,
    keys: &[K],
) -> Vec<Option<usize>> {
    let count = old.len();
    if count == 0 {
        return vec![None; keys.len()];
    }
    // The first row with each key, and after each row the next with its.
    let mut first = HashMap::with_capacity(count);
    let mut next = vec![None; count];
    for (at, key) in old.enumerate().rev() {
        next[at] = first.insert(key, Some(at)).flatten();
    }
    keys.iter()
        .map(|key| {
            let first = first.get_mut(key)?;
            let at = (*first)?;
            *first = next[at];
            Some(at)
        })
        .collect()
}

/// Which of `from` are in the longest run that only increases, gaps
/// allowed: the rows to leave in place, so that the fewest move.
pub(super) fn longest_increasing(
    from: &[Option<usize>],
) -> Vec<bool> {
    // For each length, where the run of it with the least end ends.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous = vec![None; from.len()];
    for (at, value) in from.iter().enumerate() {
        if value.is_none() {
            continue;
        }
        let longest = match ends.last() {
            Some(&last) if from[last] < *value => ends.len(),
            _ => ends.partition_point(|&end| from[end] < *value),
        };
        previous[at] =
            longest.checked_sub(1).map(|shorter| ends[shorter]);
        if longest == ends.len() {
            ends.push(at);
        } else {
            ends[longest] = at;
        }
    }
    let mut stays = vec![false; from.len()];
    let mut at = ends.last().copied();
    while let Some(here) = at {
        stays[here] = true;
        at = previous[here];
    }
    stays
}

impl Ui {
    /// Has `contents` keep the nodes before `at`, a marker just linked.
    pub(crate) fn start_region(
        &mut self,
        at: NodeId,
        contents: Box<dyn Contents>,
    ) {
        let name = (self.bindings.regions_made, at);
        self.bindings.regions_made += 1;
        if contents.fills() {
            self.bindings.lists.push(at);
        }
        let tracked = Tracked::new(name, &self.bindings.regions);
        self.update_region(at, Region { tracked, contents });
    }

    fn update_region(&mut self, at: NodeId, mut region: Region) {
        region.contents.update(&region.tracked, self, at);
        self.bindings.of(at).region = Some(region);
    }

    /// Updates the regions whose signals changed, from the outside in.
    pub(crate) fn run_regions(&mut self) {
        if self.bindings.regions.is_empty() {
            return;
        }
        let mut running = Vec::new();
        self.bindings.regions.take(&mut running);
        running.sort_unstable_by_key(|&(made, _)| made);
        for (_, at) in running {
            if !self.contains(at) {
                continue;
            }
            // Taken out while it runs, as it changes the tree.
            if let Some(region) = self.bindings.of(at).region.take() {
                let owner = self.owner_of(at);
                owner.with(|| self.update_region(at, region));
            }
        }
    }

    /// Has each region that is asked after layout look at what can be
    /// seen of it. Returns whether any changed the tree.
    pub(crate) fn fill_regions(&mut self) -> bool {
        let mut lists = std::mem::take(&mut self.bindings.lists);
        lists.retain(|&at| self.contains(at));
        let mut changed = false;
        for &at in &lists {
            // Making the rows of another could take it out.
            if self.contains(at)
                && let Some(mut region) =
                    self.bindings.of(at).region.take()
            {
                let owner = self.owner_of(at);
                changed |=
                    owner.with(|| region.contents.fill(self, at));
                self.bindings.of(at).region = Some(region);
            }
        }
        // Those in the rows just made.
        lists.append(&mut self.bindings.lists);
        self.bindings.lists = lists;
        changed
    }

    /// Whether `id` is a region's marker.
    pub(crate) fn is_region(&self, id: NodeId) -> bool {
        self.bindings.region(id).is_some()
    }

    /// Puts what `make` makes before `next`, beside the marker `at`. The
    /// signals and effects it makes go with it.
    pub(super) fn put_in(
        &mut self,
        at: NodeId,
        next: NodeId,
        make: impl FnOnce() -> Child,
    ) -> NodeId {
        let owner = Owner::default();
        let child = owner.with(make);
        self.put_in_owned(at, next, owner, child)
    }

    /// As [`put_in`](Self::put_in), what is already made, in `owner`.
    fn put_in_owned(
        &mut self,
        at: NodeId,
        next: NodeId,
        owner: Owner,
        child: Child,
    ) -> NodeId {
        let parent = self.parent(at).expect("a marker has a parent");
        let id = owner
            .with(|| self.insert_child(parent, child, Some(next)));
        self.bindings.of(id).owner = Some(owner);
        id
    }

    /// Adds the nodes `id` stands for to `into`, in order: itself, after
    /// what is in its region if it is a marker.
    fn span(&self, id: NodeId, into: &mut Vec<NodeId>) {
        if let Some(region) = self.bindings.region(id) {
            let mut contents = Vec::new();
            region.contents.list(&mut contents);
            for id in contents {
                self.span(id, into);
            }
        }
        into.push(id);
    }

    pub(crate) fn spanned(&self, id: NodeId) -> Vec<NodeId> {
        let mut span = Vec::new();
        self.span(id, &mut span);
        span
    }

    /// Removes what `id` stands for.
    pub(super) fn take_out(&mut self, id: NodeId) {
        for id in self.spanned(id) {
            // Refused if the application removed it itself.
            let _ = self.remove(id);
        }
    }

    /// Moves what `id` stands for to before `next`.
    pub(super) fn shift(&mut self, id: NodeId, next: NodeId) {
        for id in self.spanned(id) {
            // Refused if the application removed it itself.
            let _ = self.insert_before(next, id);
        }
    }

    /// The first node of what `id` stands for, or `next`, which comes
    /// after it, if the application moved or removed them all.
    pub(super) fn start_of(
        &self,
        id: NodeId,
        next: NodeId,
    ) -> NodeId {
        let parent = self.parent(next);
        let is_beside = |&id: &NodeId| self.parent(id) == parent;
        // Asked of every row, and most are a node.
        if self.bindings.region(id).is_none() {
            return Some(id).filter(is_beside).unwrap_or(next);
        }
        let mut span = self.spanned(id).into_iter();
        span.find(is_beside).unwrap_or(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fewest_rows_move() {
        let moved = |from: &[usize]| {
            let from: Vec<_> =
                from.iter().copied().map(Some).collect();
            let stays = longest_increasing(&from);
            let kept: Vec<_> = (0..from.len())
                .filter(|&at| stays[at])
                .map(|at| from[at])
                .collect();
            assert!(kept.is_sorted(), "{from:?}");
            from.len() - kept.len()
        };
        assert_eq!(moved(&[]), 0);
        assert_eq!(moved(&[0, 1, 2, 3]), 0);
        assert_eq!(moved(&[0, 2, 5]), 0, "some went");
        assert_eq!(moved(&[3, 0, 1, 2]), 1, "last to first");
        assert_eq!(moved(&[1, 2, 3, 0]), 1, "first to last");
        assert_eq!(moved(&[0, 3, 2, 1, 4]), 2, "two swapped");
        assert_eq!(moved(&[3, 2, 1, 0]), 3, "reversed");
        let new = [Some(1), None, Some(0), None, Some(2)];
        let stays = longest_increasing(&new);
        assert!(!stays[1] && !stays[3] && stays[4]);
    }

    #[test]
    fn the_same_key_matches_each_row_once() {
        assert_eq!(
            match_up([7, 8, 7].iter(), &[7, 7, 9, 7, 8]),
            [Some(0), Some(2), None, None, Some(1)]
        );
        assert_eq!(
            same(&[1, 7, 8, 7, 2], &[1, 7, 7, 9, 7, 2]),
            [Some(0), Some(1), None, None, Some(3), Some(4)]
        );
    }
}
