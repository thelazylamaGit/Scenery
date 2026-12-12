//! Trimming a path to part of its length, for paths drawn on gradually.
//! [`Trim::Segments`] gives the same numbers as `peniko_motiongfx`'s
//! `Trace`, so frames match.

use kurbo::{
    self, BezPath, Line, ParamCurve, ParamCurveArclen, PathEl,
    PathSeg, Point, Shape,
};

use crate::Trim;

/// How closely [`Trim::Length`] finds a point on a curve, in the path's
/// units: far below a pixel at any usual scale. Straight segments are
/// exact.
const ARC_ACCURACY: f64 = 1e-3;

/// The part of `path` from `t_start` to `t_end`, each 0 to 1, measured as
/// `trim_by` says.
pub(crate) fn trace_range(
    path: &BezPath,
    t_start: f64,
    t_end: f64,
    trim_by: Trim,
) -> BezPath {
    let t_start = t_start.clamp(0.0, 1.0);
    let t_end = t_end.clamp(0.0, 1.0);

    if t_start >= t_end {
        return BezPath::new();
    }
    if t_start <= 0.0 && t_end >= 1.0 {
        return path.clone();
    }

    let n = path.segments().count();
    if n == 0 {
        return BezPath::new();
    }
    let (start, end) = match trim_by {
        Trim::Segments => (by_share(t_start, n), by_share(t_end, n)),
        Trim::Length => by_length(path, t_start, t_end, n),
        Trim::X => by_x(path, t_start, t_end, n),
    };

    // Split at each `MoveTo` so every segment knows whether it starts
    // a subpath, which `path.segments()` alone would not tell us.
    let segments = path
        .elements()
        .chunk_by(|_, el| !matches!(el, PathEl::MoveTo(_)))
        .flat_map(|subpath| {
            kurbo::segments(subpath.iter().copied()).enumerate()
        });

    let mut result = BezPath::new();
    for (i, (subpath_i, seg)) in segments.enumerate() {
        if i < start.segment {
            continue;
        }
        if i > end.segment {
            break;
        }
        let lo = if i == start.segment { start.t } else { 0.0 };
        let hi = if i == end.segment {
            if end.t == 0.0 {
                break;
            }
            end.t
        } else {
            1.0
        };
        let sub = seg.subsegment(lo..hi);
        if subpath_i == 0 || result.is_empty() {
            result.move_to(sub.start());
        }
        result.push(sub.as_path_el());
    }
    result
}

/// A path's segments with their lengths, for finding points at a
/// distance along it.
pub(crate) struct Measured {
    segments: Vec<PathSeg>,
    lengths: Vec<f64>,
    total: f64,
}

impl Measured {
    /// `path` measured, or `None` if it has no segments.
    pub fn new(path: &BezPath) -> Option<Self> {
        let segments: Vec<PathSeg> = path.segments().collect();
        if segments.is_empty() {
            return None;
        }
        let lengths: Vec<f64> = segments
            .iter()
            .map(|seg| seg.arclen(ARC_ACCURACY))
            .collect();
        let total = lengths.iter().sum();
        Some(Self {
            segments,
            lengths,
            total,
        })
    }

    /// The path's length.
    pub fn total(&self) -> f64 {
        self.total
    }

    /// The path's first point.
    pub fn start(&self) -> Point {
        self.segments[0].start()
    }

    /// The path's last point.
    pub fn end(&self) -> Point {
        self.segments[self.segments.len() - 1].end()
    }

    /// The direction the path leaves its start in, and the one it
    /// arrives at its end in: each first segment's chord, enough for a
    /// tip with no length to face.
    pub fn end_chords(&self) -> (kurbo::Vec2, kurbo::Vec2) {
        let first = self.segments[0];
        let last = self.segments[self.segments.len() - 1];
        (first.end() - first.start(), last.end() - last.start())
    }

    /// The point `distance` along the path, clamped to its ends.
    pub fn point_at(&self, distance: f64) -> Point {
        let mut remaining = distance.max(0.0);
        for (seg, &length) in self.segments.iter().zip(&self.lengths)
        {
            if remaining <= length {
                let t = if length > 0.0 {
                    seg.inv_arclen(remaining, ARC_ACCURACY)
                } else {
                    0.0
                };
                return seg.eval(t);
            }
            remaining -= length;
        }
        self.end()
    }
}

/// A point on a path: a segment's index, and how far along it (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Position {
    segment: usize,
    t: f64,
}

impl Position {
    /// `t` along `segment`, with the end of one segment written as the
    /// start of the next, which the trimming loop expects.
    fn new(segment: usize, t: f64) -> Self {
        if t >= 1.0 {
            Self {
                segment: segment + 1,
                t: 0.0,
            }
        } else {
            Self { segment, t }
        }
    }
}

/// `t` of the way along `n` segments, each an equal share.
fn by_share(t: f64, n: usize) -> Position {
    let scaled = t * n as f64;
    let segment = scaled.floor() as usize;
    Position::new(segment, scaled - segment as f64)
}

/// `t_start` and `t_end` of the way along the path's length. A path with
/// no length falls back to equal shares, which draws it the same.
fn by_length(
    path: &BezPath,
    t_start: f64,
    t_end: f64,
    n: usize,
) -> (Position, Position) {
    // Measured once per trim, not stored: a trim happens only when the
    // range or geometry changes, and the painter keeps its result.
    let lengths: Vec<f64> = path
        .segments()
        .map(|seg| seg.arclen(ARC_ACCURACY))
        .collect();
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return (by_share(t_start, n), by_share(t_end, n));
    }
    let at = |t: f64| {
        let mut remaining = t * total;
        for (index, (seg, &length)) in
            path.segments().zip(&lengths).enumerate()
        {
            if remaining <= length {
                let t = if length > 0.0 {
                    seg.inv_arclen(remaining, ARC_ACCURACY)
                } else {
                    0.0
                };
                return Position::new(index, t);
            }
            remaining -= length;
        }
        Position::new(n, 0.0)
    };
    (at(t_start), at(t_end))
}

/// Where the path first reaches `t_start` and `t_end` of the way from its
/// start's x to its end's. A path that ends at its start's x has no
/// horizontal progress, so falls back to length.
fn by_x(
    path: &BezPath,
    t_start: f64,
    t_end: f64,
    n: usize,
) -> (Position, Position) {
    let mut segments = path.segments();
    let (Some(first), Some(last)) =
        (segments.next(), path.segments().last())
    else {
        return (Position::new(0, 0.0), Position::new(n, 0.0));
    };
    let (from, to) = (first.start().x, last.end().x);
    if from == to {
        return by_length(path, t_start, t_end, n);
    }
    let at = |t: f64| {
        if t <= 0.0 {
            return Position::new(0, 0.0);
        }
        let target = from + t * (to - from);
        path.segments()
            .enumerate()
            .find_map(|(index, seg)| {
                reaches_x(seg, target)
                    .map(|t| Position::new(index, t))
            })
            .unwrap_or(Position::new(n, 0.0))
    };
    (at(t_start), at(t_end))
}

/// The first point along `seg` at horizontal position `x`, if any.
fn reaches_x(seg: PathSeg, x: f64) -> Option<f64> {
    if seg.start().x == x {
        return Some(0.0);
    }
    let bounds = seg.bounding_box();
    if x < bounds.x0 || x > bounds.x1 {
        return None;
    }
    if let PathSeg::Line(line) = seg {
        // Exact for straight segments, which data lines are made of.
        return Some((x - line.p0.x) / (line.p1.x - line.p0.x));
    }
    // A vertical line through the curve's whole height.
    let probe = Line::new((x, bounds.y0 - 1.0), (x, bounds.y1 + 1.0));
    seg.intersect_line(probe)
        .iter()
        .map(|hit| hit.segment_t)
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_whole_segments_and_keeps_subpaths_apart() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.move_to((0.0, 5.0));
        path.line_to((10.0, 5.0));
        assert_eq!(
            trace_range(&path, 0.0, 1.0, Trim::Segments),
            path
        );
        assert!(
            trace_range(&path, 0.6, 0.4, Trim::Segments).is_empty()
        );
        let first = trace_range(&path, 0.0, 0.25, Trim::Segments);
        assert_eq!(
            first.elements(),
            [
                PathEl::MoveTo((0.0, 0.0).into()),
                PathEl::LineTo((5.0, 0.0).into())
            ]
        );
        let across = trace_range(&path, 0.25, 0.75, Trim::Segments);
        assert_eq!(
            across.elements(),
            [
                PathEl::MoveTo((5.0, 0.0).into()),
                PathEl::LineTo((10.0, 0.0).into()),
                PathEl::MoveTo((0.0, 5.0).into()),
                PathEl::LineTo((5.0, 5.0).into()),
            ]
        );
    }
    /// Where the drawn part of `path` ends when trimmed to `t`.
    fn end_at(path: &BezPath, t: f64, trim_by: Trim) -> kurbo::Point {
        trace_range(path, 0.0, t, trim_by)
            .segments()
            .last()
            .expect("something is drawn")
            .end()
    }

    fn polyline(points: &[(f64, f64)]) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(points[0]);
        for &point in &points[1..] {
            path.line_to(point);
        }
        path
    }

    #[test]
    fn each_measure_ends_where_it_says() {
        // A short segment then a long one, so the measures disagree.
        let path = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 30.0)]);
        // Half the segments: the first one whole.
        assert_eq!(
            end_at(&path, 0.5, Trim::Segments),
            (10.0, 0.0).into()
        );
        // Half of 40 units: 10 along the first, 10 up the second.
        assert_eq!(
            end_at(&path, 0.5, Trim::Length),
            (10.0, 10.0).into()
        );

        // Uneven samples, as data often is: x reaches 5 on the second.
        let data = polyline(&[(0.0, 0.0), (1.0, 9.0), (10.0, 0.0)]);
        assert_eq!(end_at(&data, 0.5, Trim::X), (5.0, 5.0).into());
        assert_eq!(
            end_at(&data, 0.5, Trim::Segments),
            (1.0, 9.0).into()
        );
    }

    #[test]
    fn x_follows_curves_and_paths_drawn_leftwards() {
        // A symmetric arch: halfway across x is its middle.
        let mut arch = BezPath::new();
        arch.move_to((0.0, 0.0));
        arch.curve_to((0.0, 10.0), (10.0, 10.0), (10.0, 0.0));
        let middle = end_at(&arch, 0.5, Trim::X);
        assert!((middle.x - 5.0).abs() < 1e-9, "{middle:?}");
        assert!((middle.y - 7.5).abs() < 1e-9, "{middle:?}");

        let leftwards = polyline(&[(10.0, 0.0), (0.0, 0.0)]);
        assert_eq!(
            end_at(&leftwards, 0.25, Trim::X),
            (7.5, 0.0).into()
        );
    }

    #[test]
    fn x_stops_where_a_path_first_gets_there() {
        // Out to 10, back to 5, then on to 20: x = 5 comes first on the
        // way out.
        let path = polyline(&[
            (0.0, 0.0),
            (10.0, 0.0),
            (5.0, 1.0),
            (20.0, 1.0),
        ]);
        assert_eq!(end_at(&path, 0.25, Trim::X), (5.0, 0.0).into());
        // With no horizontal progress, x falls back to length.
        let closed = polyline(&[(0.0, 0.0), (10.0, 0.0), (0.0, 0.0)]);
        assert_eq!(
            trace_range(&closed, 0.2, 0.7, Trim::X),
            trace_range(&closed, 0.2, 0.7, Trim::Length)
        );
    }

    #[test]
    fn every_measure_draws_nothing_or_everything_at_the_ends() {
        let path = polyline(&[(0.0, 0.0), (1.0, 9.0), (10.0, 0.0)]);
        for trim_by in [Trim::Segments, Trim::Length, Trim::X] {
            assert_eq!(trace_range(&path, 0.0, 1.0, trim_by), path);
            assert!(trace_range(&path, 0.0, 0.0, trim_by).is_empty());
        }
        // A range ending exactly at a joint stops there, with no empty
        // piece of the next segment.
        let start = trace_range(&path, 0.0, 0.5, Trim::Segments);
        assert_eq!(start.elements().len(), 2);
    }
}
