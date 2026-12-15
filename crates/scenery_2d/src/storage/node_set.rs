//! [`NodeSet`]: data only some nodes have, keyed by node slot.

/// Marks a slot with no value in [`NodeSet::index`].
const ABSENT: u32 = u32::MAX;

/// A value for each node that has one, such as a clip: the values packed
/// densely, found through an index by node slot (a sparse set, as EnTT
/// keeps optional components). Nodes without a value cost nothing until
/// the set holds its first value, then four bytes of index each.
///
/// Slots are stable while rows move, so only removing a node has to be
/// mirrored here, by its owner.
#[derive(Debug, Clone)]
pub(crate) struct NodeSet<T> {
    /// Per node slot, where its value is in `values`, or [`ABSENT`].
    index: Vec<u32>,
    values: Vec<T>,
    /// The slot of each value.
    slots: Vec<u32>,
    /// Whether any value was added, written, moved or removed since the
    /// last `clear_changes`.
    changed: bool,
}

impl<T> Default for NodeSet<T> {
    fn default() -> Self {
        Self {
            index: Vec::new(),
            values: Vec::new(),
            slots: Vec::new(),
            changed: false,
        }
    }
}

impl<T> NodeSet<T> {
    /// Where `slot`'s value is, if it has one.
    #[inline]
    fn at(&self, slot: u32) -> Option<usize> {
        match self.index.get(slot as usize) {
            Some(&at) if at != ABSENT => Some(at as usize),
            _ => None,
        }
    }

    #[inline]
    pub fn get(&self, slot: u32) -> Option<&T> {
        self.at(slot).map(|at| &self.values[at])
    }

    /// `slot`'s value, marked changed.
    #[inline]
    pub fn get_mut(&mut self, slot: u32) -> Option<&mut T> {
        let at = self.at(slot)?;
        self.changed = true;
        Some(&mut self.values[at])
    }

    /// `slot`'s value, mutably, given the default value first if it has
    /// none. Marks it changed.
    pub fn get_or_default(&mut self, slot: u32) -> &mut T
    where
        T: Default,
    {
        let at = match self.at(slot) {
            Some(at) => at,
            None => {
                self.insert(slot, T::default());
                self.values.len() - 1
            }
        };
        self.changed = true;
        &mut self.values[at]
    }

    /// Gives `slot` `value`, returning the one it replaces.
    pub fn insert(&mut self, slot: u32, value: T) -> Option<T> {
        self.changed = true;
        if let Some(at) = self.at(slot) {
            return Some(std::mem::replace(
                &mut self.values[at],
                value,
            ));
        }
        let s = slot as usize;
        if s >= self.index.len() {
            self.index.resize(s + 1, ABSENT);
        }
        self.index[s] = u32::try_from(self.values.len())
            .expect("a node set holds fewer than 2^32 values");
        self.values.push(value);
        self.slots.push(slot);
        None
    }

    /// Takes `slot`'s value, moving the last value into its place.
    pub fn remove(&mut self, slot: u32) -> Option<T> {
        let at = self.at(slot)?;
        self.changed = true;
        self.index[slot as usize] = ABSENT;
        self.slots.swap_remove(at);
        if let Some(&moved) = self.slots.get(at) {
            self.index[moved as usize] = at as u32;
        }
        Some(self.values.swap_remove(at))
    }

    /// Whether no node has a value.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Every value with its slot, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.slots.iter().copied().zip(&self.values)
    }

    /// Every value with its slot, mutably, in no particular order. Marks
    /// the set changed.
    #[cfg(feature = "layout")]
    pub fn iter_mut(
        &mut self,
    ) -> impl Iterator<Item = (u32, &mut T)> {
        self.changed = true;
        self.slots.iter().copied().zip(&mut self.values)
    }

    /// Whether any value was added, written, moved or removed since the
    /// last [`clear_changes`](Self::clear_changes).
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    pub fn clear_changes(&mut self) {
        self.changed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_their_slots_through_removal() {
        let mut set = NodeSet::default();
        assert!(set.is_empty());
        assert_eq!(set.insert(7, 'a'), None);
        assert_eq!(set.insert(2, 'b'), None);
        assert_eq!(set.insert(9, 'c'), None);
        assert_eq!(set.insert(2, 'B'), Some('b'));
        assert_eq!(set.remove(7), Some('a'));
        assert_eq!(set.remove(7), None);
        assert_eq!(
            (set.get(2), set.get(9), set.get(7)),
            (Some(&'B'), Some(&'c'), None)
        );
        assert_eq!(set.get(1_000), None);
        let mut all: Vec<_> = set.iter().collect();
        all.sort_unstable();
        assert_eq!(all, [(2, &'B'), (9, &'c')]);
    }

    #[test]
    fn changes_are_recorded_until_cleared() {
        let mut set = NodeSet::default();
        set.insert(0, 1);
        assert!(set.is_changed());
        set.clear_changes();
        assert!(set.get(0).is_some() && !set.is_changed());
        *set.get_mut(0).expect("a value") += 1;
        assert!(set.is_changed());
        set.clear_changes();
        assert_eq!(set.get_mut(5), None);
        assert!(!set.is_changed(), "no value, no change");
        assert_eq!(*set.get_or_default(5), 0);
        assert!(set.is_changed());
        assert_eq!(*set.get_or_default(0), 2);
    }
}
