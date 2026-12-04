//! [`Changes`]: which rows of a table changed since they were last read.

/// One bit per row, set when the row is written, plus a flag for "any".
/// Setting a bit is a load, an OR and a store, cheap enough for every
/// sampled write.
#[derive(Debug, Default, Clone)]
pub struct Changes {
    words: Vec<u64>,
    any: bool,
}

impl Changes {
    /// Makes room for new row `row` and marks it changed. Growing only
    /// here keeps [`set`](Self::set), which every sampled write calls,
    /// small enough to inline.
    pub fn add_row(&mut self, row: u32) {
        let words = (row / 64) as usize + 1;
        if words > self.words.len() {
            self.words.resize(words, 0);
        }
        self.set(row);
    }

    /// Marks `row` changed.
    ///
    /// # Panics
    ///
    /// If `row` was never added with [`add_row`](Self::add_row).
    #[inline]
    pub fn set(&mut self, row: u32) {
        self.words[(row / 64) as usize] |= 1 << (row % 64);
        self.any = true;
    }

    /// Whether anything changed.
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether `row` changed.
    #[cfg(test)]
    pub fn contains(&self, row: u32) -> bool {
        self.words
            .get((row / 64) as usize)
            .is_some_and(|word| word & (1 << (row % 64)) != 0)
    }

    /// Forgets every change, once they have been read.
    pub fn clear(&mut self) {
        if self.any {
            self.words.fill(0);
            self.any = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_rows_until_cleared() {
        let mut changes = Changes::default();
        assert!(!changes.any());
        changes.add_row(3);
        changes.add_row(130);
        assert!(changes.any());
        assert!(changes.contains(3) && changes.contains(130));
        assert!(!changes.contains(4) && !changes.contains(1000));
        changes.clear();
        assert!(!changes.any() && !changes.contains(3));
    }
}
