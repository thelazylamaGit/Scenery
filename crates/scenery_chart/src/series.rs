//! [`Series`]: samples in order of x, and the parts of them a plot shows.

use crate::Curve;
use kurbo::Point;
use std::sync::Arc;

fn interpolate_y(a: Point, b: Point, x: f64) -> f64 {
    if a.x == b.x || x >= b.x {
        b.y
    } else if x <= a.x {
        a.y
    } else {
        a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)
    }
}

/// Shared ordered samples validated once, for repeated arbitrary-x queries.
#[derive(Clone, Debug)]
pub struct SeriesSampler {
    points: Arc<[Point]>,
}

impl SeriesSampler {
    /// Share `points` and check their order once.
    ///
    /// # Panics
    /// If samples are nonfinite or not in nondecreasing x order.
    #[track_caller]
    pub fn new(points: impl Into<Arc<[Point]>>) -> Self {
        let points = points.into();
        assert!(
            points.iter().all(|p| p.x.is_finite() && p.y.is_finite()),
            "sample coordinates must be finite"
        );
        let _ = Series::new(&points);
        Self { points }
    }

    /// The shared observations, in x order.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Borrow the validated data for window, extent and decimation queries.
    pub fn as_series(&self) -> Series<'_> {
        Series {
            points: &self.points,
        }
    }

    /// The piecewise-linear point at `x`, clamped to the data's ends.
    ///
    /// Returns `None` for empty data or a nonfinite query.
    pub fn point_at(&self, x: f64) -> Option<Point> {
        let (first, last) =
            (self.points.first()?, self.points.last()?);
        if !x.is_finite() {
            return None;
        }
        let x = x.clamp(first.x, last.x);
        Some(Point::new(x, self.as_series().y_at(x)?))
    }

    /// Prepare the highest value revealed through any x, including between samples.
    pub fn prefix_maximum(&self) -> PrefixMaximum {
        let mut maximum = f64::NEG_INFINITY;
        let maxima = self
            .points
            .iter()
            .map(|p| {
                maximum = maximum.max(p.y);
                maximum
            })
            .collect();
        PrefixMaximum {
            series: self.clone(),
            maxima,
        }
    }
}

impl From<SeriesSampler> for Arc<[Point]> {
    fn from(series: SeriesSampler) -> Self {
        series.points
    }
}

/// A prepared running high, queried in either direction without scanning history.
#[derive(Clone, Debug)]
pub struct PrefixMaximum {
    series: SeriesSampler,
    maxima: Box<[f64]>,
}

impl PrefixMaximum {
    /// The maximum at or before `x`, including its interpolated price.
    ///
    /// Returns `None` before the first observation, for empty data or a
    /// nonfinite query. Queries take logarithmic time and allocate nothing.
    pub fn at(&self, x: f64) -> Option<f64> {
        let points = &self.series.points;
        if !x.is_finite() || x < points.first()?.x {
            return None;
        }
        let after = points.partition_point(|p| p.x <= x);
        let a = points[after - 1];
        let b = points.get(after).copied().unwrap_or(a);
        Some(self.maxima[after - 1].max(interpolate_y(a, b, x)))
    }
}

#[cfg(test)]
mod sampler_tests {
    use super::*;

    #[test]
    fn prepared_queries_interpolate_without_anticipating_peaks_and_support_reverse_order()
     {
        let sampler = SeriesSampler::new(
            [(0.0, 2.0), (10.0, 10.0), (20.0, 3.0), (30.0, 20.0)]
                .map(Point::from),
        );
        let maximum = sampler.prefix_maximum();
        for (x, expected) in [
            (30.0, 20.0),
            (22.0, 10.0),
            (5.0, 6.0),
            (25.0, 11.5),
            (0.0, 2.0),
            (100.0, 20.0),
        ] {
            assert_eq!(maximum.at(x), Some(expected));
        }
        assert_eq!(maximum.at(-1.0), None);
        assert_eq!(sampler.point_at(5.0), Some(Point::new(5.0, 6.0)));
        assert_eq!(
            sampler.point_at(100.0),
            Some(Point::new(30.0, 20.0))
        );
        assert_eq!(sampler.point_at(f64::NAN), None);
        let empty = SeriesSampler::new([]);
        assert_eq!(empty.point_at(0.0), None);
        assert_eq!(empty.prefix_maximum().at(0.0), None);
    }

    #[test]
    fn duplicate_x_values_contribute_every_peak() {
        let sampler = SeriesSampler::new(
            [(0.0, 2.0), (10.0, 15.0), (10.0, 3.0), (20.0, 4.0)]
                .map(Point::from),
        );
        let maximum = sampler.prefix_maximum();
        assert_eq!(maximum.at(10.0), Some(15.0));
        assert_eq!(maximum.at(15.0), Some(15.0));
    }
}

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
/// // Drawing it: real samples reaching past the window, clipped by the
/// // caller, so a smooth curve keeps its shape as the window moves.
/// let mut path = BezPath::new();
/// let drawn = series.curve_window((0.5, 2.5), Curve::MonotoneX);
/// assert_eq!(drawn, &prices[..]);
/// Lines::new(Curve::MonotoneX).line(drawn.iter().copied(), &mut path);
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

    /// The series of `points` already known to be in increasing order of
    /// x, for code that checked them once with [`new`](Self::new) and
    /// reads them every frame.
    ///
    /// # Panics
    ///
    /// In debug builds, if an x is lower than the one before it. Release
    /// builds don't check, and such a series gives wrong results.
    #[must_use]
    #[track_caller]
    pub fn from_sorted(points: &'a [Point]) -> Self {
        debug_assert!(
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
        Some(interpolate_y(a, *b, x))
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

    /// The samples `curve` needs to draw `range` exactly as it draws the
    /// whole series: those inside it, and enough neighbours beyond each
    /// end that every visible piece of the curve keeps its shape. Clip
    /// the drawing to `range`, since it reaches past it.
    ///
    /// Unlike [`window`](Self::window), it adds no interpolated samples:
    /// those bend a smooth curve towards the straight line between
    /// samples, and its shape near the edges would change as `range`
    /// moves. A [`Curve::Natural`] spline depends on every sample, so it
    /// gets all of them. Empty if `range` misses the samples' span.
    #[must_use]
    pub fn curve_window(
        &self,
        range: (f64, f64),
        curve: Curve,
    ) -> &'a [Point] {
        let Some((start, end)) = self.ends(range) else {
            return &[];
        };
        if curve == Curve::Natural {
            return self.points;
        }
        // The piece crossing each end runs between the last sample at or
        // before it and the first at or after it. A monotone curve's
        // slope at each of those depends on its other neighbour, so two
        // samples beyond the inside on each side keep the pieces exact.
        let first = self.points.partition_point(|p| p.x <= start);
        let last = self.points.partition_point(|p| p.x < end);
        &self.points[first.saturating_sub(2)
            ..(last + 2).min(self.points.len())]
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

    /// Every piece of a curve drawn through a window that can be seen in
    /// it is the same piece the whole series draws, so the shape can't
    /// change as the window moves, including when an edge reaches a
    /// sample.
    #[test]
    fn a_curve_window_draws_the_visible_curve_exactly() {
        use crate::Lines;
        use kurbo::{BezPath, ParamCurveExtrema};
        let data = points(&[
            (0.0, 10.0),
            (1.0, 12.0),
            (2.0, 16.0),
            (3.0, 18.0),
            (4.0, 22.0),
            (5.0, 28.0),
            (6.0, 32.0),
            (7.0, 31.0),
            (8.0, 26.0),
            (9.0, 19.0),
        ]);
        let series = Series::new(&data);
        for curve in [
            Curve::Linear,
            Curve::MonotoneX,
            Curve::Natural,
            Curve::Step,
            Curve::StepBefore,
            Curve::StepAfter,
        ] {
            let mut lines = Lines::new(curve);
            let mut whole = BezPath::new();
            lines.line(data.iter().copied(), &mut whole);
            let whole: Vec<_> = whole.segments().collect();
            for range in [
                (2.5, 6.5),
                (3.0, 6.0),
                (2.999, 6.001),
                (0.0, 9.0),
                (-3.0, 1.5),
                (7.5, 20.0),
            ] {
                let mut part = BezPath::new();
                lines.line(
                    series.curve_window(range, curve).iter().copied(),
                    &mut part,
                );
                for piece in part.segments() {
                    let bounds = piece.bounding_box();
                    if bounds.x1 > range.0 && bounds.x0 < range.1 {
                        assert!(
                            whole.contains(&piece),
                            "{curve:?} over {range:?} drew {piece:?}"
                        );
                    }
                }
            }
        }
        assert_eq!(
            series.curve_window((20.0, 30.0), Curve::Linear),
            []
        );
        assert_eq!(
            series.curve_window((20.0, 30.0), Curve::Natural),
            []
        );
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
