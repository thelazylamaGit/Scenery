//! Trimming a path to part of its length, for paths drawn on gradually.
//! The same numbers as `peniko_motiongfx`'s `Trace`, so frames match.

use kurbo::{self, BezPath, ParamCurve, PathEl};

/// The part of `path` from `t_start` to `t_end`, each 0 to 1. Each segment
/// counts as an equal share of the path, however long it is.
pub(crate) fn trace_range(
    path: &BezPath,
    t_start: f32,
    t_end: f32,
) -> BezPath {
    let t_start = t_start.clamp(0.0, 1.0) as f64;
    let t_end = t_end.clamp(0.0, 1.0) as f64;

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

    let start_scaled = t_start * n as f64;
    let end_scaled = t_end * n as f64;
    let start_seg = start_scaled.floor() as usize;
    let start_frac = start_scaled - start_seg as f64;
    let end_seg = end_scaled.floor() as usize;
    let end_frac = end_scaled - end_seg as f64;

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
        if i < start_seg {
            continue;
        }
        if i > end_seg {
            break;
        }
        let lo = if i == start_seg { start_frac } else { 0.0 };
        let hi = if i == end_seg {
            if end_frac == 0.0 {
                break;
            }
            end_frac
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
        assert_eq!(trace_range(&path, 0.0, 1.0), path);
        assert!(trace_range(&path, 0.6, 0.4).is_empty());
        let first = trace_range(&path, 0.0, 0.25);
        assert_eq!(
            first.elements(),
            [
                PathEl::MoveTo((0.0, 0.0).into()),
                PathEl::LineTo((5.0, 0.0).into())
            ]
        );
        let across = trace_range(&path, 0.25, 0.75);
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
}
