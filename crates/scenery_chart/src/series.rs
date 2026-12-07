//! [`Series`]: samples in order of x, and the parts of them a plot shows.

use kurbo::Point;

/// A piecewise-linear upper bound over several ordered series.
///
/// Uses their union of x coordinates and includes vertical peaks at duplicate
/// x values. Crossings between knots are bounded conservatively. Empty inputs
/// contribute nothing. This does not bound spline overshoot.
pub fn upper_envelope(series: &[Series<'_>]) -> Vec<Point> {
    let mut knots: Vec<_> = series
        .iter()
        .flat_map(|s| s.points.iter().copied())
        .collect();
    knots.sort_by(|a, b| {
        a.x.total_cmp(&b.x).then(b.y.total_cmp(&a.y))
    });
    knots.dedup_by(|a, b| a.x == b.x);
    for point in &mut knots {
        point.y = series
            .iter()
            .filter(|s| {
                s.span().is_some_and(|(a, b)| {
                    point.x >= a && point.x <= b
                })
            })
            .filter_map(|s| s.y_at(point.x))
            .fold(point.y, f64::max);
    }
    // Between union knots the inputs are linear. Connecting endpoint maxima
    // bounds the interior even where the highest series changes identity.
    knots
}

/// Samples in increasing order of x, such as prices over time, and what a
/// plot of part of them needs: the samples in an x range with exact ends,
/// the extent of their values, and fewer samples for a plot narrower than
/// the data is long. Borrows the samples, so making one per frame is free
/// beyond checking their order.
///
/// ```
/// use kurbo::{BezPath, Point};
/// use scenery_chart::{Curve, Lines, Series};
///
/// let prices = [(0.0, 10.0), (1.0, 14.0), (2.0, 12.0), (3.0, 20.0)].map(Point::from);
/// let series = Series::new(&prices);
/// // The window from 0.5 to 2.5: interpolated ends, the samples between.
/// let shown: Vec<Point> = series.window((0.5, 2.5)).collect();
/// assert_eq!(shown, [(0.5, 12.0), (1.0, 14.0), (2.0, 12.0), (2.5, 16.0)].map(Point::from));
/// assert_eq!(series.extent((0.5, 2.5)), Some((12.0, 16.0)));
///
/// let mut path = BezPath::new();
/// Lines::new(Curve::Linear).line(series.window((0.5, 2.5)), &mut path);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Series<'a> {
    points: &'a [Point],
}

impl<'a> Series<'a> {
    /// The series of `points`.
    ///
    /// # Panics
    ///
    /// If an x is lower than the one before it.
    #[must_use]
    #[track_caller]
    pub fn new(points: &'a [Point]) -> Self {
        assert!(
            points.is_sorted_by(|a, b| a.x <= b.x),
            "a series' samples must be in increasing order of x"
        );
        Self { points }
    }

    /// The samples.
    #[must_use]
    pub fn points(&self) -> &'a [Point] {
        self.points
    }

    /// The x range the samples span, or `None` if there are none.
    #[must_use]
    pub fn span(&self) -> Option<(f64, f64)> {
        let (first, last) =
            (self.points.first()?, self.points.last()?);
        Some((first.x, last.x))
    }

    /// The value at `x`, interpolated linearly between the samples around
    /// it; the nearest end's beyond them, and `None` with no samples.
    #[must_use]
    pub fn y_at(&self, x: f64) -> Option<f64> {
        let after = self.points.partition_point(|p| p.x < x);
        let b =
            self.points.get(after).or_else(|| self.points.last())?;
        let a = self.points[after.saturating_sub(1)];
        Some(if a.x == b.x || x >= b.x {
            b.y
        } else if x <= a.x {
            a.y
        } else {
            a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)
        })
    }

    /// The samples from `range.0` to `range.1` (in increasing x), with an
    /// interpolated sample exactly at each end, so a line through them
    /// reaches the window's edges. The range is limited to the samples'
    /// span; outside it, the window is empty.
    pub fn window(
        &self,
        range: (f64, f64),
    ) -> impl Iterator<Item = Point> + 'a {
        let ends = self.ends(range);
        let points = self.points;
        let (inside, ends) = match ends {
            Some((start, end)) => {
                let first = points.partition_point(|p| p.x <= start);
                let last = points.partition_point(|p| p.x < end);
                (&points[first..last.max(first)], Some((start, end)))
            }
            None => (&points[..0], None),
        };
        let series = *self;
        let end = move |x: f64| {
            Point::new(x, series.y_at(x).unwrap_or(f64::NAN))
        };
        ends.map(|(start, _)| end(start))
            .into_iter()
            .chain(inside.iter().copied())
            .chain(ends.map(|(_, stop)| end(stop)))
    }

    /// The window's ends: `range` limited to the span, or `None` if
    /// nothing is left.
    fn ends(&self, (start, end): (f64, f64)) -> Option<(f64, f64)> {
        let (first, last) = self.span()?;
        let (start, end) = (start.max(first), end.min(last));
        (start <= end).then_some((start, end))
    }

    /// The lowest and highest values in the [`window`](Self::window) over
    /// `range`, or `None` if it's empty: what a y axis fitted to the
    /// visible data spans.
    #[must_use]
    pub fn extent(&self, range: (f64, f64)) -> Option<(f64, f64)> {
        self.window(range).fold(None, |extent, p| {
            let (low, high) = extent.unwrap_or((p.y, p.y));
            Some((low.min(p.y), high.max(p.y)))
        })
    }

    /// The [`window`](Self::window) over `range` reduced to at most four
    /// samples per column, for a plot `columns` pixels wide: each
    /// column's first, lowest, highest and last, in order (M4, Jugel et
    /// al. 2014). A line through them rasterises as a line through every
    /// sample would, with straight segments. Written into `out`, cleared
    /// first.
    pub fn decimate(
        &self,
        range: (f64, f64),
        columns: usize,
        out: &mut Vec<Point>,
    ) {
        out.clear();
        let Some((start, end)) = self.ends(range) else {
            return;
        };
        let columns = columns.max(1);
        let scale = columns as f64 / (end - start);
        let column_of = |x: f64| {
            if scale.is_finite() {
                (((x - start) * scale) as usize).min(columns - 1)
            } else {
                0
            }
        };
        let mut current: Option<(usize, Column)> = None;
        for (index, point) in self.window(range).enumerate() {
            let column = column_of(point.x);
            match &mut current {
                Some((at, samples)) if *at == column => {
                    samples.add(index, point)
                }
                _ => {
                    if let Some((_, samples)) = current.take() {
                        samples.write(out);
                    }
                    current =
                        Some((column, Column::new(index, point)));
                }
            }
        }
        if let Some((_, samples)) = current {
            samples.write(out);
        }
    }
}

/// One column's samples for [`Series::decimate`]: its first, lowest,
/// highest and last, each with its index in the window, to keep them in
/// order.
#[derive(Clone, Copy, Debug)]
struct Column {
    first: (usize, Point),
    low: (usize, Point),
    high: (usize, Point),
    last: (usize, Point),
}

impl Column {
    fn new(index: usize, point: Point) -> Self {
        let sample = (index, point);
        Self {
            first: sample,
            low: sample,
            high: sample,
            last: sample,
        }
    }

    fn add(&mut self, index: usize, point: Point) {
        if point.y < self.low.1.y {
            self.low = (index, point);
        }
        if point.y > self.high.1.y {
            self.high = (index, point);
        }
        self.last = (index, point);
    }

    /// The column's distinct samples, in order, appended to `out`.
    fn write(self, out: &mut Vec<Point>) {
        let mut samples =
            [self.first, self.low, self.high, self.last];
        samples.sort_unstable_by_key(|&(index, _)| index);
        let mut previous = None;
        for (index, point) in samples {
            if previous != Some(index) {
                out.push(point);
                previous = Some(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(xy: &[(f64, f64)]) -> Vec<Point> {
        xy.iter().copied().map(Point::from).collect()
    }

    #[test]
    fn a_window_has_exact_ends_and_the_samples_between() {
        let data = points(&[
            (0.0, 0.0),
            (1.0, 10.0),
            (2.0, 20.0),
            (4.0, 0.0),
        ]);
        let series = Series::new(&data);
        let window = |range| series.window(range).collect::<Vec<_>>();
        assert_eq!(
            window((0.5, 3.0)),
            points(&[
                (0.5, 5.0),
                (1.0, 10.0),
                (2.0, 20.0),
                (3.0, 10.0)
            ])
        );
        // On samples: each once, at the ends.
        assert_eq!(
            window((1.0, 2.0)),
            points(&[(1.0, 10.0), (2.0, 20.0)])
        );
        // Limited to the span, and empty beyond it.
        assert_eq!(
            window((-5.0, 0.5)),
            points(&[(0.0, 0.0), (0.5, 5.0)])
        );
        assert_eq!(window((5.0, 9.0)), []);
        assert_eq!(window((3.0, 1.0)), []);
        assert_eq!(Series::new(&[]).window((0.0, 1.0)).count(), 0);
    }

    #[test]
    fn values_between_samples_are_interpolated() {
        let data =
            points(&[(0.0, 0.0), (2.0, 4.0), (2.0, 8.0), (4.0, 0.0)]);
        let series = Series::new(&data);
        assert_eq!(series.y_at(1.0), Some(2.0));
        assert_eq!(series.y_at(3.0), Some(4.0));
        assert_eq!(series.y_at(-1.0), Some(0.0));
        assert_eq!(series.y_at(9.0), Some(0.0));
        assert_eq!(Series::new(&[]).y_at(0.0), None);
        assert_eq!(series.extent((1.0, 3.0)), Some((2.0, 8.0)));
        assert_eq!(series.extent((5.0, 6.0)), None);
    }

    #[test]
    #[should_panic(expected = "increasing order of x")]
    fn unordered_samples_are_refused() {
        let _ = Series::new(&points(&[(1.0, 0.0), (0.0, 0.0)]));
    }

    #[test]
    fn decimating_keeps_each_columns_extremes_in_order() {
        // Ten samples per column over two columns, a spike in each.
        let data: Vec<Point> = (0..20)
            .map(|i| {
                let y = match i {
                    3 => 9.0,
                    7 => -9.0,
                    14 => 5.0,
                    _ => f64::from(i % 2),
                };
                Point::new(f64::from(i), y)
            })
            .collect();
        let series = Series::new(&data);
        let mut out = Vec::new();
        series.decimate((0.0, 19.0), 2, &mut out);
        assert_eq!(
            out,
            points(&[
                (0.0, 0.0),
                (3.0, 9.0),
                (7.0, -9.0),
                (9.0, 1.0),
                (10.0, 0.0),
                (14.0, 5.0),
                (19.0, 1.0),
            ])
        );
        // As many columns as samples: nothing to drop.
        series.decimate((0.0, 19.0), 40, &mut out);
        assert_eq!(out, data);
    }
}
