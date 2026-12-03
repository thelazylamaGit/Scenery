//! [`Slots`]: stable handles over dense storage.

/// Maps stable slot indices, checked by generation, to rows of dense
/// storage that move when other rows are removed. Freed slots are reused,
/// with their generation bumped so old handles no longer match.
#[derive(Debug, Default, Clone)]
pub(crate) struct Slots {
    entries: Vec<Entry>,
    free: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    generation: u32,
    /// The dense row, or [`VACANT`] while the slot is free.
    row: u32,
}

const VACANT: u32 = u32::MAX;

impl Slots {
    /// A slot for `row`, as `(index, generation)`.
    pub fn insert(&mut self, row: u32) -> (u32, u32) {
        if let Some(index) = self.free.pop() {
            let entry = &mut self.entries[index as usize];
            entry.row = row;
            (index, entry.generation)
        } else {
            let index = u32::try_from(self.entries.len())
                .expect("a world holds fewer than 2^32 objects");
            self.entries.push(Entry { generation: 0, row });
            (index, 0)
        }
    }

    /// The row `(index, generation)` names, if it is still in use.
    #[inline]
    pub fn row(&self, index: u32, generation: u32) -> Option<u32> {
        let entry = self.entries.get(index as usize)?;
        (entry.generation == generation && entry.row != VACANT)
            .then_some(entry.row)
    }

    /// The row of slot `index`, which the caller knows is in use.
    #[inline]
    pub fn row_of(&self, index: u32) -> u32 {
        let row = self.entries[index as usize].row;
        debug_assert_ne!(row, VACANT, "slot {index} is in use");
        row
    }

    /// The generation slot `index` is on now.
    pub fn generation(&self, index: u32) -> u32 {
        self.entries[index as usize].generation
    }

    /// Records that slot `index`'s data moved to `row`.
    pub fn moved(&mut self, index: u32, row: u32) {
        self.entries[index as usize].row = row;
    }

    /// Frees slot `index` for reuse, so handles to it stop matching.
    pub fn remove(&mut self, index: u32) {
        let entry = &mut self.entries[index as usize];
        entry.row = VACANT;
        entry.generation = entry.generation.wrapping_add(1);
        self.free.push(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_slot_is_reused_under_a_new_generation() {
        let mut slots = Slots::default();
        let (a, a_gen) = slots.insert(0);
        let (b, _) = slots.insert(1);
        slots.remove(a);
        assert_eq!(slots.row(a, a_gen), None);
        let (c, c_gen) = slots.insert(5);
        assert_eq!(c, a);
        assert_ne!(c_gen, a_gen);
        assert_eq!(slots.row(c, c_gen), Some(5));
        assert_eq!(slots.row_of(b), 1);
    }

    #[test]
    fn rows_follow_moves() {
        let mut slots = Slots::default();
        let (a, generation) = slots.insert(3);
        slots.moved(a, 0);
        assert_eq!(slots.row(a, generation), Some(0));
        assert_eq!(slots.row(a + 1, 0), None);
    }
}
