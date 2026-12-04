//! [`RowSet`]: a set of rows that follows them through swap removal.

/// A bitset of rows with a count, for work pending on a few rows of a
/// large table: adding is a load, an OR and a store, and draining scans
/// one bit per row.
#[derive(Debug, Default, Clone)]
pub(crate) struct RowSet {
    words: Vec<u64>,
    len: u32,
}

impl RowSet {
    /// Makes room for new row `row` and adds it. Growing only here keeps
    /// [`insert`](Self::insert), which every sampled write calls, small
    /// enough to inline.
    pub fn add_row(&mut self, row: u32) {
        let words = (row / 64) as usize + 1;
        if words > self.words.len() {
            self.words.resize(words, 0);
        }
        self.insert(row);
    }

    /// Adds `row`.
    ///
    /// # Panics
    ///
    /// If `row` was never added with [`add_row`](Self::add_row).
    #[inline]
    pub fn insert(&mut self, row: u32) {
        let word = &mut self.words[(row / 64) as usize];
        let bit = 1 << (row % 64);
        // Branchless: writes repeat on the same rows every frame.
        self.len += u32::from(*word & bit == 0);
        *word |= bit;
    }

    fn take(&mut self, row: u32) -> bool {
        let Some(word) = self.words.get_mut((row / 64) as usize)
        else {
            return false;
        };
        let bit = 1 << (row % 64);
        let had = *word & bit != 0;
        if had {
            *word &= !bit;
            self.len -= 1;
        }
        had
    }

    /// Mirrors a table's `swap_remove(row)`, where `last` was its last
    /// row: `row` leaves the set, and `last` becomes `row` if it was in it.
    #[inline]
    pub fn swap_remove(&mut self, row: u32, last: u32) {
        let moved = self.take(last);
        self.take(row);
        if moved && row != last {
            self.insert(row);
        }
    }

    /// How many rows the set holds.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether the set is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Empties the set.
    pub fn clear(&mut self) {
        if self.len > 0 {
            self.words.fill(0);
            self.len = 0;
        }
    }

    /// Moves every row into `out` (cleared first), lowest first.
    pub fn drain_into(&mut self, out: &mut Vec<u32>) {
        out.clear();
        if self.len == 0 {
            return;
        }
        for (index, word) in self.words.iter_mut().enumerate() {
            let mut bits = std::mem::take(word);
            while bits != 0 {
                out.push(index as u32 * 64 + bits.trailing_zeros());
                bits &= bits - 1;
            }
        }
        self.len = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drained(set: &mut RowSet) -> Vec<u32> {
        let mut out = Vec::new();
        set.drain_into(&mut out);
        out
    }

    #[test]
    fn counts_and_drains_in_order() {
        let mut set = RowSet::default();
        set.add_row(130);
        set.add_row(3);
        set.insert(3);
        assert_eq!(set.len(), 2);
        assert_eq!(drained(&mut set), [3, 130]);
        assert!(set.is_empty());
        assert!(drained(&mut set).is_empty());
    }

    #[test]
    fn follows_rows_through_swap_removal() {
        let mut set = RowSet::default();
        set.add_row(2);
        set.add_row(9);
        // Row 2 goes and row 9 (the last) takes its place.
        set.swap_remove(2, 9);
        assert_eq!(drained(&mut set), [2]);
        set.insert(9);
        // Removing the last row itself.
        set.swap_remove(9, 9);
        assert!(set.is_empty());
        // A row that wasn't in the set moving onto one that was.
        set.insert(1);
        set.swap_remove(1, 5);
        assert!(set.is_empty());
    }
}
