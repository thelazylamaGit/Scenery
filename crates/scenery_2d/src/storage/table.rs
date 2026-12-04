//! [`Table`]: every object of one kind, densely.

use super::Changes;

/// The objects of one kind, one plain struct per row with no gaps, each
/// row knowing the node (slot index) it belongs to. Rows move when others
/// are removed; nodes record their row, and the world patches it.
#[derive(Debug, Clone)]
pub struct Table<T> {
    rows: Vec<T>,
    /// The node slot of each row.
    nodes: Vec<u32>,
    changes: Changes,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            nodes: Vec::new(),
            changes: Changes::default(),
        }
    }
}

impl<T> Table<T> {
    /// Adds `value` for node slot `node`, returning its row.
    pub fn push(&mut self, node: u32, value: T) -> u32 {
        let row = u32::try_from(self.rows.len())
            .expect("a table holds fewer than 2^32 rows");
        self.rows.push(value);
        self.nodes.push(node);
        self.changes.add_row(row);
        row
    }

    /// Removes `row`, moving the last row into its place. Returns the
    /// value and, when a row moved, the node slot whose row is now `row`.
    #[inline]
    pub fn swap_remove(&mut self, row: u32) -> (T, Option<u32>) {
        let value = self.rows.swap_remove(row as usize);
        self.nodes.swap_remove(row as usize);
        let moved = self.nodes.get(row as usize).copied();
        if moved.is_some() {
            self.changes.set(row);
        }
        (value, moved)
    }

    #[inline]
    pub fn get(&self, row: u32) -> &T {
        &self.rows[row as usize]
    }

    /// The row, marked changed.
    #[inline]
    pub fn get_mut(&mut self, row: u32) -> &mut T {
        self.changes.set(row);
        &mut self.rows[row as usize]
    }

    /// Every row, without marking any changed: for derived data kept in
    /// a row, such as a text's layout, whose cause was already recorded.
    pub fn rows_mut_untracked(&mut self) -> &mut [T] {
        &mut self.rows
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn changes(&self) -> &Changes {
        &self.changes
    }

    pub fn clear_changes(&mut self) {
        self.changes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_moves_the_last_row_and_names_its_node() {
        let mut table = Table::default();
        table.push(10, 'a');
        table.push(11, 'b');
        table.push(12, 'c');
        table.clear_changes();
        assert_eq!(table.swap_remove(0), ('a', Some(12)));
        assert_eq!(*table.get(0), 'c');
        assert!(table.changes().contains(0));
        assert_eq!(table.swap_remove(1), ('b', None));
        assert_eq!(table.len(), 1);
    }

    #[test]
    fn writes_are_recorded() {
        let mut table = Table::default();
        table.push(0, 1);
        table.clear_changes();
        *table.get_mut(0) += 1;
        assert!(table.changes().contains(0));
    }
}
