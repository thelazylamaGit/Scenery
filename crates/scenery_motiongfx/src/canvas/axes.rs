//! [`Axes`]: a coordinate system for plotting functions and data.
use super::{
    BezPath, Model2d, Object, Path, Point, Size, Trim, Vec2,
};
use kurbo::{CurveFitSample, ParamCurveFit, fit_to_bezpath};
use std::ops::Range;

/// A coordinate system for plots: maps graph coordinates to canvas points
/// and builds the paths that draw a graph, all in the same coordinates.
/// The ranges' start corner is at [`position`](Self::position), the
/// origin by default; x grows right and y up.
///
/// `Axes` is a description, not an object in the scene: add the parts you
/// want, wherever you want them. To move, scale or fade the whole graph
/// as one, add them under a [`Group`](super::Group) and animate that.
///
/// Plots and data lines measure their `start` and `end` along x
/// ([`Trim::X`]), so animating `end` from 0 to 1 draws them left to right
/// with the drawn end level with x: a fitted plot's segments are uneven,
/// and data is often sampled unevenly, so an equal share per segment
/// would run ahead in some places and lag in others. `trim_by` changes it.
///
/// ```
/// use scenery_motiongfx::canvas::{Axes, colors::WHITE, prelude::*};
///
/// let axes = Axes::new(0.0..1.0, 0.0..1.0, (400.0, 200.0))
///     .position((-200.0, -100.0))
///     .ticks(0.25, 0.5);
/// let mut scene = Scene::new();
/// scene.add((
///     axes.grid().stroke(Color::from_rgb8(48, 53, 67), 1.0),
///     axes.lines().stroke(WHITE, 2.0),
///     axes.plot(|x| x * x).stroke(Color::from_rgb8(255, 190, 110), 3.0),
///     Circle::new(5.0).position(axes.point(0.5, 0.25)),
/// ));
/// assert_eq!(axes.point(1.0, 1.0), Point::new(200.0, 100.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    x: (f64, f64),
    y: (f64, f64),
    size: Size,
    /// Where the ranges' start corner is.
    position: Point,
    ticks: Option<Vec2>,
    tolerance: f64,
}

impl Axes {
    /// Axes spanning `x` and `y` across `size` canvas units.
    ///
    /// # Panics
    ///
    /// If a range is empty or not finite, or the size isn't finite and
    /// positive.
    #[must_use]
    pub fn new(
        x: Range<f64>,
        y: Range<f64>,
        size: impl Into<Size>,
    ) -> Self {
        let size = size.into();
        for (name, range) in [("x", &x), ("y", &y)] {
            assert!(
                range.start.is_finite()
                    && range.end.is_finite()
                    && range.start < range.end,
                "the {name} range must be finite and increasing, got {range:?}"
            );
        }
        assert!(
            size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0,
            "the axes' size must be finite and positive, got {size:?}"
        );
        Self {
            x: (x.start, x.end),
            y: (y.start, y.end),
            size,
            position: Point::ORIGIN,
            ticks: None,
            tolerance: 0.1,
        }
    }

    /// Place the axes with the ranges' start corner at `position`, in the
    /// coordinates of whatever the parts are added to. Every point and
    /// path the axes make is placed with them.
    #[must_use]
    pub fn position(mut self, position: impl Into<Point>) -> Self {
        self.position = position.into();
        self
    }

    /// Tick marks every `x` and `y` graph units, counted from 0, on the
    /// axis lines and as the spacing of [`grid`](Self::grid).
    ///
    /// # Panics
    ///
    /// If a spacing isn't finite and positive, or would put more than
    /// 10,000 ticks across its range.
    #[must_use]
    pub fn ticks(mut self, x: f64, y: f64) -> Self {
        assert!(
            x.is_finite() && y.is_finite() && x > 0.0 && y > 0.0,
            "tick spacing must be finite and positive, got ({x}, {y})"
        );
        // A spacing far below the range's would otherwise build a path
        // too large to hold.
        const MAX_TICKS: f64 = 10_000.0;
        for (name, range, spacing) in
            [("x", self.x, x), ("y", self.y, y)]
        {
            assert!(
                (range.1 - range.0) / spacing <= MAX_TICKS,
                "a {name} tick spacing of {spacing} puts more than \
                 {MAX_TICKS} ticks across {}..{}",
                range.0,
                range.1
            );
        }
        self.ticks = Some(Vec2::new(x, y));
        self
    }

    /// How far, in canvas units, a [`plot`](Self::plot) may stray from
    /// its function. Default 0.1: closer than a pixel at any ordinary
    /// zoom.
    ///
    /// # Panics
    ///
    /// If `tolerance` isn't finite and positive.
    #[must_use]
    pub fn tolerance(mut self, tolerance: f64) -> Self {
        assert!(
            tolerance.is_finite() && tolerance > 0.0,
            "plot tolerance must be finite and positive, got {tolerance}"
        );
        self.tolerance = tolerance;
        self
    }

    /// The axes' size in canvas units.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// Where the graph point (`x`, `y`) is, placed at the axes'
    /// [`position`](Self::position). Points outside the ranges map
    /// outside the axes.
    #[must_use]
    pub fn point(&self, x: f64, y: f64) -> Point {
        self.position
            + Vec2::new(
                (x - self.x.0) / (self.x.1 - self.x.0)
                    * self.size.width,
                (y - self.y.0) / (self.y.1 - self.y.0)
                    * self.size.height,
            )
    }

    /// The two axis lines, through 0 where the other range includes it
    /// and along the range's start otherwise, with tick marks if set.
    pub fn lines<M: Model2d>(&self) -> Object<Path, M> {
        let mut path = BezPath::new();
        let at_y = self.y.0.max(0.0).min(self.y.1);
        let at_x = self.x.0.max(0.0).min(self.x.1);
        path.move_to(self.point(self.x.0, at_y));
        path.line_to(self.point(self.x.1, at_y));
        path.move_to(self.point(at_x, self.y.0));
        path.line_to(self.point(at_x, self.y.1));
        if let Some(ticks) = self.ticks {
            // Tick marks are a fixed length in canvas units, centred on
            // their axis.
            const HALF: f64 = 4.0;
            for x in steps(self.x, ticks.x) {
                let p = self.point(x, at_y);
                path.move_to((p.x, p.y - HALF));
                path.line_to((p.x, p.y + HALF));
            }
            for y in steps(self.y, ticks.y) {
                let p = self.point(at_x, y);
                path.move_to((p.x - HALF, p.y));
                path.line_to((p.x + HALF, p.y));
            }
        }
        Path::from_bez_path(path)
    }

    /// Grid lines at every tick, edge to edge, and the axes' border,
    /// each drawn once. Without [`ticks`](Self::ticks), just the border.
    pub fn grid<M: Model2d>(&self) -> Object<Path, M> {
        let mut path = BezPath::new();
        let ticks = self
            .ticks
            .map_or((None, None), |t| (Some(t.x), Some(t.y)));
        for x in lines_across(self.x, ticks.0) {
            path.move_to(self.point(x, self.y.0));
            path.line_to(self.point(x, self.y.1));
        }
        for y in lines_across(self.y, ticks.1) {
            path.move_to(self.point(self.x.0, y));
            path.line_to(self.point(self.x.1, y));
        }
        Path::from_bez_path(path)
    }

    /// The graph of `f` across the x range, as smooth curves within the
    /// [`tolerance`](Self::tolerance) of it, so it stays smooth when
    /// zoomed. Values outside the y range are drawn outside the axes.
    ///
    /// # Panics
    ///
    /// If `f` returns a value that isn't finite.
    pub fn plot<M: Model2d>(
        &self,
        f: impl Fn(f64) -> f64,
    ) -> Object<Path, M> {
        self.plot_over(self.x.0..self.x.1, f)
    }

    /// The graph of `f` from `x.start` to `x.end` only, which may reach
    /// past the axes' x range: for a curve that starts or stops partway
    /// across. Otherwise as [`plot`](Self::plot).
    ///
    /// # Panics
    ///
    /// If `x` is empty or not finite, or `f` returns a value that isn't
    /// finite.
    pub fn plot_over<M: Model2d>(
        &self,
        x: Range<f64>,
        f: impl Fn(f64) -> f64,
    ) -> Object<Path, M> {
        assert!(
            x.start.is_finite()
                && x.end.is_finite()
                && x.start < x.end,
            "the plotted x range must be finite and increasing, got {x:?}"
        );
        let source = Plotted {
            axes: *self,
            x: (x.start, x.end),
            f,
        };
        Path::from_bez_path(fit_to_bezpath(&source, self.tolerance))
            .trim_by(Trim::X)
    }

    /// Straight segments through `points`, given as (x, y) in graph
    /// units, in order: data drawn exactly as it is, one segment per
    /// point, for any amount of data.
    pub fn line<M: Model2d>(
        &self,
        points: impl IntoIterator<Item = (f64, f64)>,
    ) -> Object<Path, M> {
        Path::new(points.into_iter().map(|(x, y)| self.point(x, y)))
            .trim_by(Trim::X)
    }

    /// A smooth curve through every one of `points`, given as (x, y) in
    /// graph units, that never rises above or dips below its neighbouring
    /// points between them: monotone cubic interpolation (Steffen's
    /// method), so smoothing doesn't invent peaks or troughs in data.
    ///
    /// # Panics
    ///
    /// If the points' x values aren't strictly increasing.
    pub fn smooth_line<M: Model2d>(
        &self,
        points: impl IntoIterator<Item = (f64, f64)>,
    ) -> Object<Path, M> {
        let points: Vec<(f64, f64)> = points.into_iter().collect();
        assert!(
            points.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "smooth_line needs strictly increasing x values"
        );
        let slopes = monotone_slopes(&points);
        let mut path = BezPath::new();
        if let Some(&(x, y)) = points.first() {
            path.move_to(self.point(x, y));
        }
        // A cubic Hermite segment as a Bézier: controls a third of the
        // way along each end's tangent. The axes' map is affine, so the
        // controls map like any point.
        for (index, pair) in points.windows(2).enumerate() {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let third = (x1 - x0) / 3.0;
            path.curve_to(
                self.point(x0 + third, y0 + slopes[index] * third),
                self.point(
                    x1 - third,
                    y1 - slopes[index + 1] * third,
                ),
                self.point(x1, y1),
            );
        }
        Path::from_bez_path(path).trim_by(Trim::X)
    }
}

/// Where grid lines cross `range`: both ends, and every multiple of
/// `step` between them, each once.
fn lines_across(range: (f64, f64), step: Option<f64>) -> Vec<f64> {
    let mut at: Vec<f64> = [range.0, range.1]
        .into_iter()
        .chain(step.into_iter().flat_map(|step| steps(range, step)))
        .collect();
    at.sort_by(f64::total_cmp);
    // A tick on an end lands within rounding of it.
    let tolerance = (range.1 - range.0) * 1e-9;
    at.dedup_by(|a, b| (*a - *b).abs() <= tolerance);
    at
}

/// Multiples of `step` within `range`, ends included.
fn steps(range: (f64, f64), step: f64) -> impl Iterator<Item = f64> {
    let first = (range.0 / step).ceil() as i64;
    let last = (range.1 / step).floor() as i64;
    (first..=last).map(move |index| index as f64 * step)
}

/// Each point's slope for monotone cubic interpolation, by Steffen's
/// method ("A simple method for monotonic interpolation in one
/// dimension", 1990): a slope no steeper than either neighbouring secant
/// allows, and zero at a local peak or trough, so every segment stays
/// between its end values.
fn monotone_slopes(points: &[(f64, f64)]) -> Vec<f64> {
    let secants: Vec<f64> = points
        .windows(2)
        .map(|pair| (pair[1].1 - pair[0].1) / (pair[1].0 - pair[0].0))
        .collect();
    let Some((&first, &last)) = secants.first().zip(secants.last())
    else {
        return vec![0.0; points.len()];
    };
    let mut slopes = Vec::with_capacity(points.len());
    slopes.push(first);
    for index in 1..secants.len() {
        let (before, after) = (secants[index - 1], secants[index]);
        let (h0, h1) = (
            points[index].0 - points[index - 1].0,
            points[index + 1].0 - points[index].0,
        );
        let parabola = (before * h1 + after * h0) / (h0 + h1);
        let slope = (before.signum() + after.signum())
            * before.abs().min(after.abs()).min(0.5 * parabola.abs());
        slopes.push(slope);
    }
    slopes.push(last);
    slopes
}

/// A function's graph as a curve for kurbo's fitting, with the
/// parameter running across the x range.
struct Plotted<F> {
    axes: Axes,
    /// The span plotted, in graph units.
    x: (f64, f64),
    f: F,
}

impl<F: Fn(f64) -> f64> Plotted<F> {
    fn x(&self, t: f64) -> f64 {
        self.x.0 + t * (self.x.1 - self.x.0)
    }

    fn at(&self, t: f64) -> Point {
        let x = self.x(t);
        let y = (self.f)(x);
        assert!(
            y.is_finite(),
            "plotted function returned {y} at x = {x}"
        );
        self.axes.point(x, y)
    }
}

impl<F: Fn(f64) -> f64> ParamCurveFit for Plotted<F> {
    fn sample_pt_deriv(&self, t: f64) -> (Point, Vec2) {
        // The function is a black box: differentiate numerically, one
        // sided at the ends so `f` is only called inside the range.
        const H: f64 = 1e-6;
        let (a, b) = if t < H {
            (t, t + H)
        } else if t > 1.0 - H {
            (t - H, t)
        } else {
            (t - H, t + H)
        };
        (self.at(t), (self.at(b) - self.at(a)) / (b - a))
    }

    fn sample_pt_tangent(
        &self,
        t: f64,
        _sign: f64,
    ) -> CurveFitSample {
        let (p, tangent) = self.sample_pt_deriv(t);
        CurveFitSample { p, tangent }
    }

    fn break_cusp(&self, _range: Range<f64>) -> Option<f64> {
        // A function of x has no cusps; discontinuities aren't supported.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{ParamCurve, Shape};

    fn geometry(path: &Object<Path, scenery_2d::World>) -> BezPath {
        (*path.state().kind.geometry).clone()
    }

    fn axes() -> Axes {
        Axes::new(-1.0..3.0, 0.0..2.0, (400.0, 100.0))
    }

    #[test]
    fn points_map_from_the_ranges_onto_the_size() {
        let axes = axes();
        assert_eq!(axes.point(-1.0, 0.0), Point::new(0.0, 0.0));
        assert_eq!(axes.point(3.0, 2.0), Point::new(400.0, 100.0));
        assert_eq!(axes.point(1.0, 1.0), Point::new(200.0, 50.0));
        assert_eq!(axes.point(5.0, -2.0), Point::new(600.0, -100.0));
    }

    #[test]
    fn a_plot_stays_within_its_tolerance_of_the_function() {
        let f = |x: f64| 1.0 + (3.0 * x).sin() * 0.8;
        for tolerance in [0.1, 0.01] {
            let axes = axes().tolerance(tolerance);
            let path = geometry(&axes.plot(f));
            assert!(path.segments().count() > 1);
            for segment in path.segments() {
                for step in 0..=20 {
                    let p = segment.eval(f64::from(step) / 20.0);
                    let x = p.x / 400.0 * 4.0 - 1.0;
                    let expected = axes.point(x, f(x)).y;
                    // Vertical error exceeds the distance from the curve
                    // by at most sqrt(1 + slope²), about 1.6 for this
                    // graph's steepest canvas slope of 1.2.
                    assert!(
                        (p.y - expected).abs() < tolerance * 2.0,
                        "{} off at x = {x}",
                        (p.y - expected).abs(),
                    );
                }
            }
            let bounds = path.bounding_box();
            assert!(
                bounds.x0.abs() < 1e-9
                    && (bounds.x1 - 400.0).abs() < 1e-9
            );
        }
    }

    #[test]
    fn data_paths_reveal_along_x_and_the_frame_by_segment() {
        let axes = axes().ticks(1.0, 1.0);
        let points = [(0.0, 0.0), (0.5, 1.0), (2.0, 0.5)];
        let trim_by = |path: Object<Path, scenery_2d::World>| {
            path.state().kind.trim_by
        };
        assert_eq!(trim_by(axes.plot(|x| x)), Trim::X);
        assert_eq!(trim_by(axes.line(points)), Trim::X);
        assert_eq!(trim_by(axes.smooth_line(points)), Trim::X);
        assert_eq!(trim_by(axes.lines()), Trim::Segments);
        assert_eq!(trim_by(axes.grid()), Trim::Segments);
        assert_eq!(
            trim_by(axes.plot(|x| x).trim_by(Trim::Length)),
            Trim::Length
        );
    }

    #[test]
    fn a_plot_over_part_of_the_range_starts_and_ends_there() {
        let path = geometry(&axes().plot_over(0.5..2.0, |x| x));
        let start = path.segments().next().expect("a curve").start();
        let end = path.segments().last().expect("a curve").end();
        assert!((start - axes().point(0.5, 0.5)).hypot() < 1e-9);
        assert!((end - axes().point(2.0, 2.0)).hypot() < 1e-9);
    }

    #[test]
    #[should_panic(expected = "plotted x range must be finite")]
    fn an_empty_plotted_range_panics() {
        let _: Object<Path, scenery_2d::World> =
            axes().plot_over(1.0..1.0, |x| x);
    }

    #[test]
    fn placed_axes_place_every_part() {
        let offset = Vec2::new(-50.0, 30.0);
        let base = axes().ticks(1.0, 1.0);
        let placed = base.position(offset.to_point());
        assert_eq!(
            placed.point(1.0, 1.0),
            base.point(1.0, 1.0) + offset
        );
        let parts = |axes: Axes| {
            [
                axes.lines(),
                axes.grid(),
                axes.plot(|x| x),
                axes.line([(0.0, 0.0), (2.0, 1.0)]),
                axes.smooth_line([(0.0, 0.0), (2.0, 1.0)]),
            ]
            .map(|part| geometry(&part))
        };
        for (moved, origin) in parts(placed).iter().zip(parts(base)) {
            assert_eq!(
                moved.bounding_box(),
                origin.bounding_box() + offset
            );
        }
    }

    #[test]
    fn a_tighter_tolerance_fits_more_curves() {
        let f = |x: f64| (4.0 * x).sin() + 1.0;
        let loose = geometry(&axes().tolerance(1.0).plot(f));
        let tight = geometry(&axes().tolerance(0.001).plot(f));
        assert!(tight.segments().count() > loose.segments().count());
    }

    #[test]
    #[should_panic(expected = "plotted function returned NaN")]
    fn a_non_finite_value_panics_with_where() {
        let _: Object<Path, scenery_2d::World> =
            axes().plot(|x| if x > 1.0 { f64::NAN } else { x });
    }

    #[test]
    fn a_line_passes_through_its_points_exactly() {
        let points =
            [(-1.0, 0.0), (0.0, 2.0), (2.0, 0.5), (3.0, 1.0)];
        let path = geometry(&axes().line(points));
        let vertices: Vec<Point> = path
            .segments()
            .map(|segment| segment.start())
            .chain(
                path.segments().last().map(|segment| segment.end()),
            )
            .collect();
        let expected: Vec<Point> =
            points.iter().map(|&(x, y)| axes().point(x, y)).collect();
        assert_eq!(vertices, expected);
    }

    #[test]
    fn a_smooth_line_never_overshoots_its_data() {
        // Prices with a flat stretch, a spike and a reversal: an
        // ordinary spline would overshoot around each.
        let points = [
            (-1.0, 1.0),
            (-0.5, 1.0),
            (0.0, 1.0),
            (0.2, 1.9),
            (0.4, 0.3),
            (1.5, 0.4),
            (3.0, 2.0),
        ];
        let axes = axes();
        let path = geometry(&axes.smooth_line(points));
        assert_eq!(path.segments().count(), points.len() - 1);
        for (segment, pair) in path.segments().zip(points.windows(2))
        {
            let (a, b) = (
                axes.point(pair[0].0, pair[0].1),
                axes.point(pair[1].0, pair[1].1),
            );
            assert_eq!((segment.start(), segment.end()), (a, b));
            let (low, high) = (a.y.min(b.y), a.y.max(b.y));
            for step in 0..=50 {
                let y = segment.eval(f64::from(step) / 50.0).y;
                assert!(
                    (low - 1e-9..=high + 1e-9).contains(&y),
                    "{y} outside {low}..={high}"
                );
            }
        }
    }

    #[test]
    #[should_panic(expected = "strictly increasing x")]
    fn a_smooth_line_needs_increasing_x() {
        let _: Object<Path, scenery_2d::World> =
            axes().smooth_line([(0.0, 0.0), (0.0, 1.0)]);
    }

    #[test]
    #[should_panic(expected = "more than 10000 ticks")]
    fn a_tick_spacing_far_below_the_range_is_refused() {
        // Would otherwise build about 10^15 tick marks.
        let _ = axes().ticks(1e-15, 1.0);
    }

    #[test]
    fn ticks_and_grid_lines_fall_on_multiples_of_the_spacing() {
        let axes = axes().ticks(1.0, 0.5);
        // x: -1, 0, 1, 2, 3; y: 0, 0.5, 1, 1.5, 2.
        let lines = geometry(&axes.lines());
        assert_eq!(lines.segments().count(), 2 + 5 + 5);
        // Ticks along the x axis sit on y = 0, the y axis on x = 0.
        let y_axis_x = axes.point(0.0, 0.0).x;
        assert!(lines.segments().any(|segment| {
            segment.start() == Point::new(y_axis_x, 0.0)
                && segment.end() == Point::new(y_axis_x, 100.0)
        }));
        // Every tick, and the border, which here falls on ticks: each
        // line drawn once.
        let grid = geometry(&axes.grid());
        assert_eq!(grid.segments().count(), 5 + 5);
        assert_eq!(
            geometry(&self::axes().grid()).segments().count(),
            4
        );
    }

    #[test]
    fn a_standalone_grid_spans_its_size() {
        // 0, 25, 50, 75, 100 across; 0, 30, 60 and the edge at 80 up.
        let grid: Object<Path, scenery_2d::World> =
            Path::grid((100.0, 80.0), (25.0, 30.0));
        let grid = geometry(&grid);
        assert_eq!(grid.segments().count(), 5 + 4);
        assert_eq!(
            grid.bounding_box(),
            kurbo::Rect::new(0.0, 0.0, 100.0, 80.0)
        );
    }

    #[test]
    #[should_panic(
        expected = "the x range must be finite and increasing"
    )]
    fn an_empty_range_panics() {
        let _ = Axes::new(1.0..1.0, 0.0..1.0, (10.0, 10.0));
    }
}
