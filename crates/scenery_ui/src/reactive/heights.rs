//! How tall the rows of a list are, most of them not yet laid out.

/// Each row's height, and their sums.
///
/// A row not yet measured is taken to be the average of those that were.
/// That is worked out again only once twice as many are measured, so the
/// total settles, and all rows are walked for it a few times in all.
#[derive(Debug)]
pub(super) struct Heights {
    /// What was measured of each row.
    known: Vec<Option<f32>>,
    /// A Fenwick tree of the heights: the entry before row `i` sums the
    /// rows up to it, as many as the lowest bit of `i` says.
    sums: Vec<f64>,
    /// How tall a row that wasn't measured is taken to be.
    typical: f64,
    /// How many are measured, and their sum.
    measured: (usize, f64),
    /// How many were when `typical` was worked out.
    sampled: usize,
}

/// How tall rows are taken to be before any is measured.
const UNSEEN: f64 = 24.0;

impl Default for Heights {
    fn default() -> Self {
        Self {
            known: Vec::new(),
            sums: Vec::new(),
            typical: UNSEEN,
            measured: (0, 0.0),
            sampled: 0,
        }
    }
}

impl Heights {
    /// How tall row `at` is.
    pub(super) fn of(&self, at: usize) -> f64 {
        self.known[at].map_or(self.typical, f64::from)
    }

    /// The heights of the rows before `at` together.
    pub(super) fn before(&self, at: usize) -> f64 {
        let mut sum = 0.0;
        let mut i = at;
        while i > 0 {
            sum += self.sums[i - 1];
            i &= i - 1;
        }
        sum
    }

    /// The row `offset` is in, or the nearest; there must be one.
    pub(super) fn at(&self, offset: f64) -> usize {
        let count = self.known.len();
        let mut left = offset;
        let mut at = 0;
        let mut step = (count + 1).next_power_of_two();
        while step > 0 {
            let next = at + step;
            if next <= count && self.sums[next - 1] <= left {
                left -= self.sums[next - 1];
                at = next;
            }
            step /= 2;
        }
        at.min(count.saturating_sub(1))
    }

    /// Takes in that row `at` is `height` tall. Returns whether that is
    /// news: it differs by more than `noise`.
    pub(super) fn measure(
        &mut self,
        at: usize,
        height: f64,
        noise: f64,
    ) -> bool {
        let before = self.of(at);
        let was = self.known[at];
        if was.is_some() && (height - before).abs() <= noise {
            return false;
        }
        self.known[at] = Some(height as f32);
        match was {
            Some(was) => self.measured.1 -= f64::from(was),
            None => self.measured.0 += 1,
        }
        let height = self.of(at);
        self.measured.1 += height;
        let mut i = at + 1;
        while i <= self.sums.len() {
            self.sums[i - 1] += height - before;
            i += i.isolate_lowest_one();
        }
        height != before
    }

    /// Works out how tall the rest are again, if enough more were
    /// measured.
    pub(super) fn settle(&mut self) {
        let (count, sum) = self.measured;
        if count == 0 || count < 2 * self.sampled {
            return;
        }
        self.sampled = count;
        // Whole, so that whole rows are placed at whole pixels; and not
        // nothing, as a view would then hold any number of them.
        let typical = (sum / count as f64).round().max(1.0);
        if typical != self.typical {
            self.typical = typical;
            self.sum();
        }
    }

    /// Changes the rows to others, each the one it was at in `from`, if
    /// it was there.
    pub(super) fn follow(&mut self, from: &[Option<usize>]) {
        self.known = from
            .iter()
            .map(|from| from.and_then(|from| self.known[from]))
            .collect();
        let known = self.known.iter().flatten();
        self.measured = known.fold((0, 0.0), |(count, sum), &h| {
            (count + 1, sum + f64::from(h))
        });
        self.sum();
    }

    /// Sums all of them again.
    fn sum(&mut self) {
        let count = self.known.len();
        self.sums.clear();
        self.sums.extend(
            self.known
                .iter()
                .map(|h| h.map_or(self.typical, f64::from)),
        );
        for i in 1..=count {
            let above = i + i.isolate_lowest_one();
            if above <= count {
                self.sums[above - 1] += self.sums[i - 1];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heights(count: usize) -> Heights {
        let mut heights = Heights::default();
        heights.follow(&vec![None; count]);
        heights
    }

    #[test]
    fn sums_are_those_of_the_rows_before() {
        for count in [1, 2, 7, 8, 9, 100] {
            let mut heights = heights(count);
            for at in 0..count {
                let height = ((at * 7) % 5) as f64 * 10.0;
                heights.measure(at, height, 0.01);
            }
            let mut sum = 0.0;
            for at in 0..count {
                assert_eq!(
                    heights.before(at),
                    sum,
                    "{at} of {count}"
                );
                let height = heights.of(at);
                if height > 0.0 {
                    assert_eq!(heights.at(sum), at);
                    assert_eq!(heights.at(sum + height - 0.5), at);
                }
                sum += height;
            }
            assert_eq!(heights.before(count), sum);
            assert_eq!(heights.at(sum + 1e9), count - 1);
            assert_eq!(heights.at(f64::INFINITY), count - 1);
            assert_eq!(heights.at(-5.0), 0);
        }
    }

    #[test]
    fn the_rest_are_taken_to_be_as_those_measured() {
        let mut heights = heights(100);
        assert_eq!(heights.before(100), 100.0 * UNSEEN);
        heights.measure(0, 50.0, 0.01);
        heights.measure(9, 30.0, 0.01);
        heights.settle();
        assert_eq!(heights.before(100), 4_000.0);
        // Two more would move the total only by themselves.
        heights.measure(5, 10.0, 0.01);
        heights.settle();
        assert_eq!(heights.before(100), 3_970.0);
        assert!(!heights.measure(5, 10.005, 0.01), "no news");
    }

    #[test]
    fn a_height_follows_its_row() {
        let mut heights = heights(3);
        heights.measure(1, 70.0, 0.01);
        heights.follow(&[Some(1), None, Some(0), Some(2)]);
        assert_eq!(heights.of(0), 70.0);
        assert_eq!(heights.before(4), 70.0 + 3.0 * UNSEEN);
    }
}
