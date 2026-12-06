//! [`Lines`]: lines and areas through data, drawn with a [`Curve`], as
//! d3-shape's line and area generators draw them.

use kurbo::{BezPath, Point};

/// How a line passes through its points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Curve {
    /// Straight segments from point to point. d3-shape's `curveLinear`.
    #[default]
    Linear,
    /// A smooth curve through every point that never rises above or dips
    /// below its neighbours between them (Steffen's method), so smoothing
    /// doesn't invent peaks or troughs in data. Meant for points in order
    /// of x. d3-shape's `curveMonotoneX`.
    MonotoneX,
    /// The smoothest curve through every point, a natural cubic spline;
    /// it may overshoot between points. d3-shape's `curveNatural`.
    Natural,
    /// Steps that change value halfway between points. d3-shape's
    /// `curveStep`.
    Step,
    /// Steps that change value at each point, holding the next value
    /// before it. d3-shape's `curveStepBefore`.
    StepBefore,
    /// Steps that change value at each point, holding the previous value
    /// after it. d3-shape's `curveStepAfter`.
    StepAfter,
}

/// One sample of an area: the point on its top edge and the point on its
/// base. They usually share an x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaPoint {
    /// The point on the top edge.
    pub top: Point,
    /// The point on the base.
    pub base: Point,
}

impl AreaPoint {
    /// The sample from `top` down (or up) to `base`.
    #[must_use]
    pub fn new(
        top: impl Into<Point>,
        base: impl Into<Point>,
    ) -> Self {
        Self {
            top: top.into(),
            base: base.into(),
        }
    }

    /// The vertical sample at `x` from `top` to `base`.
    #[must_use]
    pub fn vertical(x: f64, top: f64, base: f64) -> Self {
        Self::new((x, top), (x, base))
    }
}

/// Builds lines and areas through data into a [`BezPath`], with a
/// [`Curve`]. A missing point (`None`) breaks the line, so gaps in data
/// show as gaps. Each build replaces the path's contents, and the builder
/// keeps its working buffers, so rebuilding every frame reuses both and
/// allocates nothing once they've grown. As d3-shape's `line` and `area`.
///
/// ```
/// use kurbo::{BezPath, Point};
/// use scenery_chart::{AreaPoint, Curve, Lines};
///
/// let mut lines = Lines::new(Curve::MonotoneX);
/// let mut path = BezPath::new();
/// let prices = [(0.0, 3.0), (1.0, 5.0), (2.0, 4.0)];
/// lines.line(prices.map(Point::from), &mut path);
/// assert_eq!(path.elements().len(), 3); // A move and two curves.
///
/// // The area under it, down to 0, with a gap at the second sample.
/// let samples = [Some((0.0, 3.0)), None, Some((2.0, 4.0)), Some((3.0, 1.0))];
/// lines.area(
///     samples.map(|s| s.map(|(x, y)| AreaPoint::vertical(x, y, 0.0))),
///     &mut path,
/// );
/// ```
#[derive(Clone, Debug, Default)]
pub struct Lines {
    curve: Curve,
    /// The current run of points: a line's, or an area's top.
    top: Vec<Point>,
    /// The current run of an area's base.
    base: Vec<Point>,
    /// The natural spline's working arrays.
    spline: Spline,
}

/// Which part of a figure a run of points draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// A line: starts with a move, closes only a lone point (so it can be
    /// drawn as a dot).
    Line,
    /// An area's top: starts with a move.
    Top,
    /// An area's base, from its end back to its start: continues from
    /// the top and closes the area.
    Base,
}

impl Lines {
    /// A builder drawing with `curve`.
    #[must_use]
    pub fn new(curve: Curve) -> Self {
        Self {
            curve,
            ..Self::default()
        }
    }

    /// The curve it draws with.
    #[must_use]
    pub fn curve(&self) -> Curve {
        self.curve
    }

    /// Replaces `path`'s contents with the line through `points`, broken
    /// where a point is `None`. A lone point between gaps is a move closed
    /// on itself, which a stroke with round caps draws as a dot.
    pub fn line<P: Into<Option<Point>>>(
        &mut self,
        points: impl IntoIterator<Item = P>,
        path: &mut BezPath,
    ) {
        path.truncate(0);
        for point in points {
            match point.into() {
                Some(point) => self.top.push(point),
                None => self.end_line(path),
            }
        }
        self.end_line(path);
    }

    /// Replaces `path`'s contents with the area between the tops and bases
    /// of `points`: along the top, back along the base, closed. A `None`
    /// breaks it, so each run of samples is its own closed figure.
    pub fn area<P: Into<Option<AreaPoint>>>(
        &mut self,
        points: impl IntoIterator<Item = P>,
        path: &mut BezPath,
    ) {
        path.truncate(0);
        for point in points {
            match point.into() {
                Some(AreaPoint { top, base }) => {
                    self.top.push(top);
                    self.base.push(base);
                }
                None => self.end_area(path),
            }
        }
        self.end_area(path);
    }

    fn end_line(&mut self, path: &mut BezPath) {
        if !self.top.is_empty() {
            self.trace(Part::Line, path);
            self.top.clear();
        }
    }

    fn end_area(&mut self, path: &mut BezPath) {
        if !self.top.is_empty() {
            self.trace(Part::Top, path);
            self.base.reverse();
            std::mem::swap(&mut self.top, &mut self.base);
            self.trace(Part::Base, path);
            self.top.clear();
            self.base.clear();
        }
    }

    /// Draws the run in `self.top` as `part`.
    fn trace(&mut self, part: Part, path: &mut BezPath) {
        let points = &self.top[..];
        let start = points[0];
        if part == Part::Base {
            path.line_to(start);
        } else {
            path.move_to(start);
        }
        match self.curve {
            Curve::Linear => {
                for &point in &points[1..] {
                    path.line_to(point);
                }
            }
            Curve::MonotoneX => monotone_x(points, path),
            Curve::Natural => self.spline.trace(points, path),
            // A base runs backwards, so its steps mirror the top's.
            Curve::Step => step(points, 0.5, path),
            Curve::StepBefore if part == Part::Base => {
                step(points, 1.0, path)
            }
            Curve::StepAfter if part == Part::Base => {
                step(points, 0.0, path)
            }
            Curve::StepBefore => step(points, 0.0, path),
            Curve::StepAfter => step(points, 1.0, path),
        }
        if part == Part::Base
            || (part == Part::Line && points.len() == 1)
        {
            path.close_path();
        }
    }
}

/// Steps through `points` after the first, changing value `t` of the way
/// from each point to the next. d3-shape's `curveStep`.
fn step(points: &[Point], t: f64, path: &mut BezPath) {
    let mut previous = points[0];
    for &point in &points[1..] {
        if t <= 0.0 {
            path.line_to((previous.x, point.y));
            path.line_to(point);
        } else {
            let x = previous.x * (1.0 - t) + point.x * t;
            path.line_to((x, previous.y));
            path.line_to((x, point.y));
        }
        previous = point;
    }
    // A step between points stops at the last one's x; finish the run.
    if 0.0 < t && t < 1.0 && points.len() > 1 {
        path.line_to(previous);
    }
}

/// Monotone cubic segments through `points` after the first.
/// d3-shape's `curveMonotoneX`, which skips repeated points.
fn monotone_x(points: &[Point], path: &mut BezPath) {
    let mut drawn = 1;
    // The two points before the next one, and the tangent at the later.
    let (mut p0, mut p1) =
        (Point::new(f64::NAN, f64::NAN), points[0]);
    let mut t0 = f64::NAN;
    for &point in &points[1..] {
        if point == p1 {
            continue;
        }
        let mut t1 = f64::NAN;
        match drawn {
            1 => drawn = 2,
            2 => {
                drawn = 3;
                t1 = steffen_slope(p0, p1, point);
                hermite(
                    p0,
                    p1,
                    one_sided_slope(p0, p1, t1),
                    t1,
                    path,
                );
            }
            _ => {
                t1 = steffen_slope(p0, p1, point);
                hermite(p0, p1, t0, t1, path);
            }
        }
        (p0, p1, t0) = (p1, point, t1);
    }
    match drawn {
        2 => path.line_to(p1),
        3 => hermite(p0, p1, t0, one_sided_slope(p0, p1, t0), path),
        _ => {}
    }
}

/// The cubic from `p0` to `p1` with tangent slopes `t0` and `t1`, as a
/// Bézier: controls a third of the way along each tangent.
fn hermite(
    p0: Point,
    p1: Point,
    t0: f64,
    t1: f64,
    path: &mut BezPath,
) {
    let third = (p1.x - p0.x) / 3.0;
    path.curve_to(
        Point::new(p0.x + third, p0.y + third * t0),
        Point::new(p1.x - third, p1.y - third * t1),
        p1,
    );
}

/// The slope at `p1` between `p0` and `p2` that keeps the curve monotone
/// (Steffen 1990): the parabola's slope through the three, limited by
/// twice the smaller secant, and flat at a peak or trough.
fn steffen_slope(p0: Point, p1: Point, p2: Point) -> f64 {
    let (h0, h1) = (p1.x - p0.x, p2.x - p1.x);
    // Points at the same x give an infinite secant, signed by the other
    // interval's direction.
    let width = |h: f64, other: f64| {
        if h != 0.0 {
            h
        } else if other < 0.0 {
            -0.0
        } else {
            0.0
        }
    };
    let s0 = (p1.y - p0.y) / width(h0, h1);
    let s1 = (p2.y - p1.y) / width(h1, h0);
    let parabola = (s0 * h1 + s1 * h0) / (h0 + h1);
    let sign = |s: f64| if s < 0.0 { -1.0 } else { 1.0 };
    let slope = (sign(s0) + sign(s1))
        * s0.abs().min(s1.abs()).min(0.5 * parabola.abs());
    if slope.is_nan() { 0.0 } else { slope }
}

/// The slope at an end of a line, from the slope `t` at the other end of
/// its segment: the parabola through the segment with that tangent.
fn one_sided_slope(p0: Point, p1: Point, t: f64) -> f64 {
    let h = p1.x - p0.x;
    if h == 0.0 {
        t
    } else {
        (3.0 * (p1.y - p0.y) / h - t) / 2.0
    }
}

/// A natural cubic spline's working arrays, kept between runs.
#[derive(Clone, Debug, Default)]
struct Spline {
    /// Per segment, the first and second control's x, then y.
    controls: [Vec<f64>; 4],
    /// The tridiagonal system's right-hand side.
    rhs: Vec<f64>,
}

impl Spline {
    /// The spline through `points` after the first. d3-shape's
    /// `curveNatural`.
    fn trace(&mut self, points: &[Point], path: &mut BezPath) {
        if points.len() == 2 {
            path.line_to(points[1]);
            return;
        }
        if points.len() < 2 {
            return;
        }
        let [x1, x2, y1, y2] = &mut self.controls;
        control_points(points, |p| p.x, x1, x2, &mut self.rhs);
        control_points(points, |p| p.y, y1, y2, &mut self.rhs);
        for (segment, &end) in points[1..].iter().enumerate() {
            path.curve_to(
                Point::new(x1[segment], y1[segment]),
                Point::new(x2[segment], y2[segment]),
                end,
            );
        }
    }
}

/// The Bézier controls of the natural cubic spline through one coordinate
/// of `points` (`coordinate` picks it): per segment, the first into
/// `first` and the second into `second`. Solves the tridiagonal system
/// for the first controls (Thomas's algorithm), then derives the second.
fn control_points(
    points: &[Point],
    coordinate: impl Fn(Point) -> f64,
    first: &mut Vec<f64>,
    second: &mut Vec<f64>,
    rhs: &mut Vec<f64>,
) {
    let x = |i: usize| coordinate(points[i]);
    let n = points.len() - 1;
    let (a, b, r) = (first, second, rhs);
    a.clear();
    b.clear();
    r.clear();
    a.push(0.0);
    b.push(2.0);
    r.push(x(0) + 2.0 * x(1));
    for i in 1..n - 1 {
        a.push(1.0);
        b.push(4.0);
        r.push(4.0 * x(i) + 2.0 * x(i + 1));
    }
    // At least two segments (a single one is drawn straight).
    a.push(2.0);
    b.push(7.0);
    r.push(8.0 * x(n - 1) + x(n));
    for i in 1..n {
        let m = a[i] / b[i - 1];
        b[i] -= m;
        r[i] -= m * r[i - 1];
    }
    a[n - 1] = r[n - 1] / b[n - 1];
    for i in (0..n - 1).rev() {
        a[i] = (r[i] - a[i + 1]) / b[i];
    }
    b[n - 1] = (x(n) + a[n - 1]) / 2.0;
    for i in 0..n - 1 {
        b[i] = 2.0 * x(i + 1) - a[i + 1];
    }
}

#[cfg(test)]
mod tests {
    use kurbo::PathEl;

    use super::*;

    #[derive(Clone, Copy)]
    enum Kind {
        Line,
        Area,
    }

    /// Samples for a test, `None` for a gap.
    type Data = &'static [Option<(f64, f64)>];

    const DATA: Data = &[
        Some((0.0, 3.0)),
        Some((1.0, 5.0)),
        Some((2.0, 4.0)),
        Some((3.0, 4.0)),
        Some((5.0, 0.0)),
    ];
    const GAPS: Data = &[
        Some((0.0, 1.0)),
        None,
        Some((2.0, 3.0)),
        Some((3.0, 1.0)),
        None,
        Some((5.0, 2.0)),
    ];
    const REPEATS: Data = &[
        Some((0.0, 0.0)),
        Some((1.0, 1.0)),
        Some((1.0, 1.0)),
        Some((1.0, 3.0)),
        Some((2.0, 2.0)),
    ];
    const TWO: Data = &[Some((0.0, 0.0)), Some((2.0, 1.0))];

    /// `path` as SVG commands and their numbers, to compare with D3's.
    fn commands(path: &BezPath) -> Vec<(char, Vec<f64>)> {
        let xy = |p: Point| [p.x, p.y];
        path.elements()
            .iter()
            .map(|element| match *element {
                PathEl::MoveTo(p) => ('M', xy(p).to_vec()),
                PathEl::LineTo(p) => ('L', xy(p).to_vec()),
                PathEl::QuadTo(a, p) => {
                    ('Q', [xy(a), xy(p)].concat())
                }
                PathEl::CurveTo(a, b, p) => {
                    ('C', [xy(a), xy(b), xy(p)].concat())
                }
                PathEl::ClosePath => ('Z', Vec::new()),
            })
            .collect()
    }

    /// D3's path string as commands and their numbers.
    fn parse(d3: &str) -> Vec<(char, Vec<f64>)> {
        let mut out: Vec<(char, Vec<f64>)> = Vec::new();
        let mut number = String::new();
        let flush =
            |number: &mut String, out: &mut Vec<(char, Vec<f64>)>| {
                if !number.is_empty() {
                    let value = number.parse().expect("a number");
                    out.last_mut().expect("a command").1.push(value);
                    number.clear();
                }
            };
        for c in d3.chars() {
            if c.is_ascii_alphabetic() && c != 'e' {
                flush(&mut number, &mut out);
                out.push((c, Vec::new()));
            } else if c == ',' {
                flush(&mut number, &mut out);
            } else {
                number.push(c);
            }
        }
        flush(&mut number, &mut out);
        out
    }

    /// Expected paths from d3-shape 3.2, digits off:
    /// `d3.line().curve(curve).defined(d => d !== null)(data)` and
    /// `d3.area()…y0(0).y1(d => d[1])(data)`.
    #[test]
    fn lines_and_areas_match_d3() {
        let cases: &[(Kind, Curve, Data, &str)] = &[
            (Kind::Line, Curve::Linear, DATA, "M0,3L1,5L2,4L3,4L5,0"),
            (
                Kind::Area,
                Curve::Linear,
                DATA,
                "M0,3L1,5L2,4L3,4L5,0L5,0L3,0L2,0L1,0L0,0Z",
            ),
            (
                Kind::Line,
                Curve::MonotoneX,
                DATA,
                "M0,3C0.3333333333333333,4,0.6666666666666667,5,1,5C1.3333333333333333,5,1.6666666666666667,4,2,4C2.3333333333333335,4,2.6666666666666665,4,3,4C3.6666666666666665,4,4.333333333333333,2,5,0",
            ),
            (
                Kind::Area,
                Curve::MonotoneX,
                DATA,
                "M0,3C0.3333333333333333,4,0.6666666666666667,5,1,5C1.3333333333333333,5,1.6666666666666667,4,2,4C2.3333333333333335,4,2.6666666666666665,4,3,4C3.6666666666666665,4,4.333333333333333,2,5,0L5,0C4.333333333333333,0,3.6666666666666665,0,3,0C2.6666666666666665,0,2.3333333333333335,0,2,0C1.6666666666666667,0,1.3333333333333333,0,1,0C0.6666666666666667,0,0.3333333333333333,0,0,0Z",
            ),
            (
                Kind::Line,
                Curve::Natural,
                DATA,
                "M0,3C0.32738095238095244,3.982142857142857,0.6547619047619049,4.964285714285714,1,5C1.3452380952380951,5.035714285714286,1.708333333333333,4.125,2,4C2.291666666666667,3.8749999999999996,2.511904761904762,4.535714285714286,3,4C3.488095238095238,3.4642857142857144,4.244047619047619,1.7321428571428572,5,0",
            ),
            (
                Kind::Area,
                Curve::Natural,
                DATA,
                "M0,3C0.32738095238095244,3.982142857142857,0.6547619047619049,4.964285714285714,1,5C1.3452380952380951,5.035714285714286,1.708333333333333,4.125,2,4C2.291666666666667,3.8749999999999996,2.511904761904762,4.535714285714286,3,4C3.488095238095238,3.4642857142857144,4.244047619047619,1.7321428571428572,5,0L5,0C4.244047619047619,0,3.488095238095238,0,3,0C2.511904761904762,0,2.291666666666667,0,2,0C1.7083333333333333,0,1.3452380952380953,0,1,0C0.6547619047619048,0,0.3273809523809524,0,0,0Z",
            ),
            (
                Kind::Line,
                Curve::Step,
                DATA,
                "M0,3L0.5,3L0.5,5L1.5,5L1.5,4L2.5,4L2.5,4L4,4L4,0L5,0",
            ),
            (
                Kind::Area,
                Curve::Step,
                DATA,
                "M0,3L0.5,3L0.5,5L1.5,5L1.5,4L2.5,4L2.5,4L4,4L4,0L5,0L5,0L4,0L4,0L2.5,0L2.5,0L1.5,0L1.5,0L0.5,0L0.5,0L0,0Z",
            ),
            (
                Kind::Line,
                Curve::StepBefore,
                DATA,
                "M0,3L0,5L1,5L1,4L2,4L2,4L3,4L3,0L5,0",
            ),
            (
                Kind::Area,
                Curve::StepBefore,
                DATA,
                "M0,3L0,5L1,5L1,4L2,4L2,4L3,4L3,0L5,0L5,0L3,0L3,0L2,0L2,0L1,0L1,0L0,0L0,0Z",
            ),
            (
                Kind::Line,
                Curve::StepAfter,
                DATA,
                "M0,3L1,3L1,5L2,5L2,4L3,4L3,4L5,4L5,0",
            ),
            (
                Kind::Area,
                Curve::StepAfter,
                DATA,
                "M0,3L1,3L1,5L2,5L2,4L3,4L3,4L5,4L5,0L5,0L5,0L3,0L3,0L2,0L2,0L1,0L1,0L0,0Z",
            ),
            (Kind::Line, Curve::Linear, GAPS, "M0,1ZM2,3L3,1M5,2Z"),
            (
                Kind::Area,
                Curve::Linear,
                GAPS,
                "M0,1L0,0ZM2,3L3,1L3,0L2,0ZM5,2L5,0Z",
            ),
            (
                Kind::Line,
                Curve::MonotoneX,
                GAPS,
                "M0,1ZM2,3L3,1M5,2Z",
            ),
            (
                Kind::Area,
                Curve::MonotoneX,
                GAPS,
                "M0,1L0,0ZM2,3L3,1L3,0L2,0ZM5,2L5,0Z",
            ),
            (
                Kind::Line,
                Curve::Step,
                GAPS,
                "M0,1ZM2,3L2.5,3L2.5,1L3,1M5,2Z",
            ),
            (
                Kind::Area,
                Curve::Step,
                GAPS,
                "M0,1L0,0ZM2,3L2.5,3L2.5,1L3,1L3,0L2.5,0L2.5,0L2,0ZM5,2L5,0Z",
            ),
            (
                Kind::Line,
                Curve::MonotoneX,
                REPEATS,
                "M0,0C0.3333333333333333,0.16666666666666666,0.6666666666666667,0.33333333333333337,1,1C1,1,1,3,1,3C1.3333333333333333,3,1.6666666666666667,2.5,2,2",
            ),
            (Kind::Line, Curve::MonotoneX, TWO, "M0,0L2,1"),
            (Kind::Line, Curve::Natural, TWO, "M0,0L2,1"),
        ];
        // One builder and path for every case, as an animation reuses them.
        let mut lines = Lines::default();
        let mut path = BezPath::new();
        for &(kind, curve, data, d3) in cases {
            lines.curve = curve;
            let points = data.iter().map(|d| d.map(Point::from));
            match kind {
                Kind::Line => lines.line(points, &mut path),
                Kind::Area => lines.area(
                    points.map(|p| {
                        p.map(|p| AreaPoint::vertical(p.x, p.y, 0.0))
                    }),
                    &mut path,
                ),
            }
            let (ours, theirs) = (commands(&path), parse(d3));
            let same = ours.len() == theirs.len()
                && ours.iter().zip(&theirs).all(
                    |((a, x), (b, y))| {
                        a == b
                            && x.len() == y.len()
                            && x.iter()
                                .zip(y)
                                .all(|(x, y)| (x - y).abs() < 1e-9)
                    },
                );
            assert!(
                same,
                "{curve:?} through {data:?}:\n ours {ours:?}\n d3   {theirs:?}"
            );
        }
    }

    #[test]
    fn a_monotone_line_never_overshoots_its_data() {
        let data: [(f64, f64); 5] = [
            (0.0, 0.0),
            (1.0, 10.0),
            (2.0, 10.5),
            (3.0, 2.0),
            (4.0, 2.2),
        ];
        let mut path = BezPath::new();
        Lines::new(Curve::MonotoneX)
            .line(data.map(Point::from), &mut path);
        for (segment, pair) in data.windows(2).enumerate() {
            let (low, high) =
                (pair[0].1.min(pair[1].1), pair[0].1.max(pair[1].1));
            let PathEl::CurveTo(a, b, _) =
                path.elements()[segment + 1]
            else {
                panic!("a curve per segment");
            };
            // A Bézier stays within its controls' hull.
            for y in [a.y, b.y] {
                assert!(
                    (low - 1e-9..=high + 1e-9).contains(&y),
                    "segment {segment}: {y}"
                );
            }
        }
    }

    #[test]
    fn rebuilding_reuses_the_path() {
        let mut lines = Lines::new(Curve::Natural);
        let mut path = BezPath::new();
        let wave = |phase: f64| {
            (0..50).map(move |i| {
                Point::new(f64::from(i), (f64::from(i) + phase).sin())
            })
        };
        lines.line(wave(0.0), &mut path);
        let (elements, capacity) =
            (path.elements().len(), path.elements().as_ptr());
        lines.line(wave(1.0), &mut path);
        assert_eq!(path.elements().len(), elements);
        assert_eq!(
            path.elements().as_ptr(),
            capacity,
            "the same allocation"
        );
    }
}
