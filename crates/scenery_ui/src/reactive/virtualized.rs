//! `each` over more rows than are made: only those near what can be seen
//! are nodes, and an empty box stands in for each run of the rest.
//!
//! Which are made is settled after layout, in the frame that needs them:
//! [`Contents::fill`] measures the rows made, holds what is seen in place
//! as the heights guessed at turn out otherwise, and makes what is
//! missing, until nothing is.

use std::hash::Hash;
use std::ops::Range;

use super::heights::Heights;
use super::region::{Contents, RegionName, longest_increasing, same};
use super::tracked::Tracked;
use crate::element::{Child, IntoNode, div};
use crate::node::NodeId;
use crate::style::{Styled, px};
use crate::ui::{Placed, Seen, Ui};

/// How many rows on each side of the focused one are made though they
/// can't be seen, for Tab to go to: more than one, as a heading between
/// rows takes no focus.
const NEAR_FOCUS: usize = 4;

/// Less than this, in pixels, isn't a movement.
const STILL: f64 = 0.01;

/// A row that is made.
struct Made {
    index: usize,
    node: NodeId,
    /// Stands for the rows between the one before and this, if they
    /// aren't made.
    gap: Option<Gap>,
    /// The pixel its top showed at when last placed, in what scrolls it:
    /// held to that, it stays exactly where it was, though rows guessed at
    /// had heights of a fraction.
    top: Option<f64>,
}

struct Gap {
    node: NodeId,
    height: f64,
    /// What comes between it and the row after it.
    spacing: f64,
}

/// Where the list was scrolled when last looked at.
#[derive(Clone, Copy, Default)]
struct Scrolled {
    offset: f64,
    end: f64,
    /// The offset that shows what the last frame did, now that rows have
    /// moved since.
    settled: f64,
}

/// A virtualized [`Each`](super::Each) in the tree.
pub(super) struct Virtualized<T, K, I, F, R> {
    items: I,
    key: F,
    row: R,
    list: Vec<T>,
    keys: Vec<K>,
    heights: Heights,
    /// In order. The first and last rows are always among them.
    made: Vec<Made>,
    /// What can be seen, measured from the top of the first row.
    view: Range<f64>,
    scrolled: Scrolled,
    /// The row to bring into view.
    going_to: Option<usize>,
    /// Whether it scrolled to its end, and is to stay there while what
    /// is near that is measured.
    ending: bool,
}

impl<T, K, I, F, R> Virtualized<T, K, I, F, R> {
    pub(super) fn new(items: I, key: F, row: R) -> Self {
        Self {
            items,
            key,
            row,
            list: Vec::new(),
            keys: Vec::new(),
            heights: Heights::default(),
            made: Vec::new(),
            view: 0.0..0.0,
            scrolled: Scrolled::default(),
            going_to: None,
            ending: false,
        }
    }
}

impl<T, K, I, F, R> Virtualized<T, K, I, F, R>
where
    T: Clone,
    R: Fn(T) -> Child,
{
    /// The rows wanted whatever can be seen, in no order, some twice.
    fn kept(&self, ui: &Ui, parent: NodeId) -> Vec<usize> {
        let last = self.keys.len() - 1;
        let mut kept = vec![0, last];
        kept.extend(self.going_to.map(|row| row.min(last)));
        for (id, focused) in ui.held_in(parent) {
            let Some(row) = self.row_of(ui, id) else {
                continue;
            };
            let near = if focused { NEAR_FOCUS } else { 0 };
            kept.extend(
                row.saturating_sub(near)..=(row + near).min(last),
            );
        }
        kept
    }

    /// The row `id`, a child of what the list is in, is in.
    fn row_of(&self, ui: &Ui, id: NodeId) -> Option<usize> {
        let row = self.made.iter().find(|made| {
            made.node == id || ui.stands_for(made.node, id)
        })?;
        Some(row.index)
    }

    /// The rows in `view`, `beside` it on each side, and one more each
    /// way; `None` if it shows nothing.
    fn rows_in(&self, beside: f64) -> Option<Range<usize>> {
        let Range { start, end } = self.view;
        if end <= start {
            return None;
        }
        let first = self.heights.at(start - beside);
        let last = self.heights.at(end + beside);
        let count = self.keys.len();
        Some(first.saturating_sub(1)..(last + 2).min(count))
    }

    /// Whether each of `rows` is made.
    fn has(&self, rows: impl IntoIterator<Item = usize>) -> bool {
        rows.into_iter().all(|row| {
            self.made.binary_search_by_key(&row, |m| m.index).is_ok()
        })
    }

    /// How tall the box for the rows after `before` and up to `row` is.
    fn gap(&self, before: usize, row: usize, spacing: f64) -> f64 {
        let rows = self.heights.before(row)
            - self.heights.before(before + 1);
        (rows - spacing).max(0.0)
    }

    /// Makes the rows near the view and those kept, takes out the rest,
    /// and puts all in order before the marker `at`. `self.made` may be
    /// out of order, as in the tree.
    fn arrange(&mut self, ui: &mut Ui, at: NodeId) {
        let parent = ui.parent(at).expect("a marker has a parent");
        let mut wanted = Vec::new();
        if !self.keys.is_empty() {
            let half = (self.view.end - self.view.start) / 2.0;
            wanted = self.kept(ui, parent);
            wanted.extend(self.rows_in(half).unwrap_or_default());
            wanted.sort_unstable();
            wanted.dedup();
        }

        let mut kept = std::mem::take(&mut self.made);
        kept.retain(|made| {
            let keep = wanted.binary_search(&made.index).is_ok();
            if !keep {
                if let Some(gap) = &made.gap {
                    ui.take_out(gap.node);
                }
                ui.take_out(made.node);
            }
            keep
        });
        let order: Vec<_> =
            kept.iter().map(|made| Some(made.index)).collect();
        let stays = longest_increasing(&order);
        let mut kept: Vec<_> = kept.into_iter().zip(stays).collect();
        kept.sort_unstable_by_key(|(made, _)| made.index);

        // From the last to the first, each going before the one after.
        let mut next = at;
        for (place, &index) in wanted.iter().enumerate().rev() {
            let old = kept.pop_if(|(made, _)| made.index == index);
            let mut made = if let Some((mut made, stays)) = old {
                if !stays {
                    if let Some(gap) = made.gap.take() {
                        ui.take_out(gap.node);
                    }
                    ui.shift(made.node, next);
                }
                made
            } else {
                let item = self.list[index].clone();
                let node = ui.put_in(at, next, || (self.row)(item));
                Made {
                    index,
                    node,
                    gap: None,
                    top: None,
                }
            };
            next = ui.start_of(made.node, next);
            let before = place.checked_sub(1).map(|i| wanted[i]);
            match before.filter(|before| before + 1 < index) {
                None => {
                    if let Some(gap) = made.gap.take() {
                        ui.take_out(gap.node);
                    }
                }
                Some(before) => {
                    let gap = made.gap.take();
                    let spacing =
                        gap.as_ref().map_or(0.0, |gap| gap.spacing);
                    let height = self.gap(before, index, spacing);
                    let node = match gap {
                        Some(gap) => {
                            set_height(ui, gap.node, height);
                            gap.node
                        }
                        None => {
                            let gap = div()
                                .height(px(height))
                                .flex_shrink(0.0);
                            ui.insert_child(
                                parent,
                                gap.into_element().into(),
                                Some(next),
                            )
                        }
                    };
                    made.gap = Some(Gap {
                        node,
                        height,
                        spacing,
                    });
                    next = node;
                }
            }
            self.made.push(made);
        }
        self.made.reverse();
    }

    /// Reads where the last layout put the rows. Returns that of each.
    fn measure(&mut self, ui: &Ui) -> Vec<Placed> {
        let nowhere = Placed {
            top: 0.0,
            bottom: 0.0,
            shown: 0.0,
        };
        let mut all = vec![nowhere; self.made.len()];
        // What comes after.
        let mut after: Option<Placed> = None;
        for (at, made) in self.made.iter_mut().enumerate().rev() {
            let placed = ui.placed(made.node);
            // A row that shows nothing takes no room.
            let here = placed.or(after).unwrap_or(nowhere);
            let bottom = match (after, placed) {
                (Some(after), _) => after.top,
                (None, Some(placed)) => placed.bottom,
                (None, None) => here.top,
            };
            all[at] = here;
            self.heights.measure(
                made.index,
                (bottom - here.top).max(0.0),
                noise(here.top),
            );
            after = Some(here);
            if let Some(gap) = &mut made.gap
                && let Some(stand_in) = ui.placed(gap.node)
            {
                if placed.is_some() {
                    gap.spacing = here.top - stand_in.bottom;
                }
                after = Some(stand_in);
            }
        }
        self.heights.settle();
        all
    }

    /// How far what is seen has moved since it was last placed, but for
    /// the scroll: the first row in view then and now, which is to stay
    /// where it was.
    fn drift(&self, now: &[Placed], seen: &Seen) -> Option<f64> {
        let scrolled = seen.offset - self.scrolled.settled;
        // By more than a pixel, as a fraction of one may not show.
        let start =
            seen.view.start.max(seen.view.start - scrolled) + 1.0;
        let end = seen.view.end.min(seen.view.end - scrolled);
        self.made.iter().zip(now).find_map(|(made, now)| {
            let top = made.top?;
            let bottom = top + self.heights.of(made.index);
            (bottom > start && top < end).then_some(now.shown - top)
        })
    }
}

/// How much of a difference in places at `at` may be `f32`'s alone.
fn noise(at: f64) -> f64 {
    (at.abs() * 2.0 * f64::from(f32::EPSILON)).max(STILL)
}

fn set_height(ui: &mut Ui, id: NodeId, height: f64) {
    ui.set_style(id, |style| style.height(px(height)));
}

impl<T, K, I, F, R> Contents for Virtualized<T, K, I, F, R>
where
    T: Clone,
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
        let Some(list) = tracked.run(&self.items) else {
            return;
        };
        let keys: Vec<K> = list.iter().map(&self.key).collect();
        let from = same(&self.keys, &keys);
        let mut to = vec![None; self.keys.len()];
        for (new, old) in from.iter().enumerate() {
            if let Some(old) = *old {
                to[old] = Some(new);
            }
        }

        // The row held in place, and where the one that is now in its
        // place was; the next that is left, if it went itself.
        let held = self.made.iter().find_map(|made| {
            let top = made.top?;
            let before = self.heights.before(made.index);
            let bottom = before + self.heights.of(made.index);
            (bottom > self.view.start && before < self.view.end)
                .then_some((made.index, before, top))
        });
        let held = held.and_then(|(index, before, top)| {
            let next = to[index..].iter().flatten().next();
            let previous =
                || to[..index].iter().rev().flatten().next();
            Some((*next.or_else(previous)?, before, top))
        });

        self.heights.follow(&from);
        self.list = list;
        self.keys = keys;
        self.made.retain_mut(|made| {
            made.top = None;
            if let Some(index) = to[made.index] {
                made.index = index;
                return true;
            }
            if let Some(gap) = &made.gap {
                ui.take_out(gap.node);
            }
            ui.take_out(made.node);
            false
        });
        // Scrolled with what is held, so that the rows there are made at
        // once. How far is right once they are measured.
        let held = held.filter(|_| self.scrolled.offset > 0.0);
        let held = held.map(|(index, before, top)| {
            let by = self.heights.before(index) - before;
            self.view.start += by;
            self.view.end += by;
            let parent =
                ui.parent(at).expect("a marker has a parent");
            ui.hold_scroll(parent, by, None);
            self.scrolled.offset += by;
            self.scrolled.settled += by;
            (index, top + by)
        });
        self.arrange(ui, at);
        if let Some((index, top)) = held
            && let Ok(made) =
                self.made.binary_search_by_key(&index, |m| m.index)
        {
            self.made[made].top = Some(top);
        }
        if ui.is_described() {
            // Their places, and how many there are.
            let parent =
                ui.parent(at).expect("a marker has a parent");
            ui.describe_again(parent);
            for id in
                self.made.iter().flat_map(|m| ui.spanned(m.node))
            {
                ui.describe_again(id);
            }
        }
    }

    fn list(&self, into: &mut Vec<NodeId>) {
        for made in &self.made {
            into.extend(made.gap.as_ref().map(|gap| gap.node));
            into.push(made.node);
        }
    }

    fn fills(&self) -> bool {
        true
    }

    fn fill(&mut self, ui: &mut Ui, at: NodeId) -> bool {
        let parent = ui.parent(at).expect("a marker has a parent");
        if self.keys.is_empty() {
            return false;
        }
        let Some(mut seen) = ui.seen_in(parent) else {
            // Not laid out: nothing of it can be measured.
            return false;
        };
        let placed = self.measure(ui);
        let mut changed = false;
        let last = self.keys.len() - 1;
        self.going_to = self.going_to.map(|row| row.min(last));

        // Where it is scrolled.
        let arrived = seen.offset >= seen.end - STILL
            && self.scrolled.end > 0.0
            && (seen.offset - self.scrolled.offset).abs() > STILL;
        self.ending |= arrived && self.going_to.is_none();
        let first = placed[0].top;
        let mut by = 0.0;
        if let Some(row) = self.going_to {
            let top = match self
                .made
                .binary_search_by_key(&row, |m| m.index)
            {
                Ok(made) => placed[made].top,
                Err(_) => first + self.heights.before(row),
            };
            let bottom = top + self.heights.of(row);
            changed |= ui.show_down(at, top..bottom);
            seen = ui.seen_in(parent).unwrap_or(seen);
        } else if self.ending {
            by = seen.end - seen.offset;
        } else if seen.offset > 0.0
            && let Some(drift) = self.drift(&placed, &seen)
        {
            by = drift;
            if by.abs() > STILL {
                // With what layout took off it to stay in reach, before
                // it was known to have moved.
                by = (seen.offset + seen.cut + by)
                    .clamp(0.0, seen.end)
                    - seen.offset;
            }
        }
        let ends = (self.scrolled.end, seen.end);
        if by.abs() > STILL || ends.0 != ends.1 {
            ui.hold_scroll(parent, by, Some(ends));
        }
        if by.abs() > STILL {
            seen.offset += by;
            seen.view.start += by;
            seen.view.end += by;
            changed = true;
        }
        // Where row 0 would be, going by the row the view starts in and
        // the heights as they are now: the boxes are still laid out by
        // what they were.
        let from = placed
            .iter()
            .position(|row| row.top > seen.view.start)
            .unwrap_or(placed.len())
            .saturating_sub(1);
        let origin = placed[from].top
            - self.heights.before(self.made[from].index);
        for (made, placed) in self.made.iter_mut().zip(placed) {
            made.top = Some(placed.shown);
        }
        self.scrolled = Scrolled {
            offset: seen.offset,
            end: seen.end,
            settled: self.scrolled.settled + by,
        };
        self.view = seen.view.start - origin..seen.view.end - origin;

        // What is missing there.
        let shown = self.rows_in(0.0).unwrap_or_default();
        if !self.has(shown) || !self.has(self.kept(ui, parent)) {
            self.arrange(ui, at);
            changed = true;
        } else {
            for i in 1..self.made.len() {
                let (before, index) =
                    (self.made[i - 1].index, self.made[i].index);
                let Some(gap) = &self.made[i].gap else {
                    continue;
                };
                let height = self.gap(before, index, gap.spacing);
                if (height - gap.height).abs() > noise(height) {
                    let gap = self.made[i].gap.as_mut();
                    let gap = gap.expect("it has one");
                    gap.height = height;
                    set_height(ui, gap.node, height);
                    changed = true;
                }
            }
        }
        if !changed {
            self.going_to = None;
            self.ending = false;
            self.scrolled.settled = seen.offset;
        }
        changed
    }

    fn go_to(&mut self, row: usize) {
        self.going_to = Some(row);
    }

    fn place_of(&self, ui: &Ui, id: NodeId) -> Option<usize> {
        self.row_of(ui, id)
    }

    fn count(&self) -> Option<usize> {
        Some(self.keys.len())
    }
}

impl Ui {
    /// Whether `id` is one of the nodes the marker `region` stands for.
    fn stands_for(&self, region: NodeId, id: NodeId) -> bool {
        self.is_region(region) && self.spanned(region).contains(&id)
    }
}
