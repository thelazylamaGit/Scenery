//! Paths as sink items, trimmed to their visible range.

use std::sync::Arc;

use kurbo::{Affine, BezPath};
use peniko::Gradient;
use scenery_render::{Paint, Sink};

use super::shapes::{Interior, faded, stroke_paint, styled};
use crate::geometry;
use crate::{Path, Transform, Trim};

/// The part of a path between its start and end, kept until they, how
/// they are measured, or the path's geometry changes.
#[derive(Debug)]
pub(super) struct TrimmedPath {
    /// The geometry it was trimmed from, compared by pointer.
    source: Arc<BezPath>,
    range: (f64, f64, Trim),
    /// Shared with the sink each frame rather than copied.
    visible: Arc<BezPath>,
}

impl TrimmedPath {
    /// `path`'s visible part from `entry`, trimmed again if `entry` is
    /// empty or was trimmed from other geometry, range or measure.
    fn get<'a>(
        entry: &'a mut Option<Self>,
        path: &Path,
    ) -> &'a Arc<BezPath> {
        let range = (path.start, path.end, path.trim_by);
        if entry.as_ref().is_none_or(|cached| {
            !Arc::ptr_eq(&cached.source, &path.geometry)
                || cached.range != range
        }) {
            *entry = Some(Self {
                source: path.geometry.clone(),
                range,
                visible: Arc::new(geometry::trace_range(
                    &path.geometry,
                    path.start,
                    path.end,
                    path.trim_by,
                )),
            });
        }
        &entry.as_ref().expect("just filled").visible
    }
}

/// A path's frame: `base` then its node's transform, with y flipped since
/// paths are y-up. Multiplied into `base` step by step: regrouping the
/// products changes the last bits, and with them the examples' frame
/// fingerprints.
pub(super) fn frame(base: Affine, local: &Transform) -> Affine {
    base * Affine::translate((local.position.x, -local.position.y))
        * Affine::rotate(-local.rotation)
        * Affine::scale_non_uniform(local.scale, -local.scale)
}

pub(super) fn path(
    sink: &mut impl Sink,
    cache: &mut Option<TrimmedPath>,
    path: &Path,
    transform: Affine,
    opacity: f64,
    gradient: Option<&Gradient>,
) {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    let stroke = styled(
        path.stroke,
        path.stroke_width,
        path.line_cap,
        path.line_join,
        opacity,
    );
    // `transform` flips the path itself, so its space is the shape's.
    let interior = Interior::new(
        gradient,
        faded(path.fill, opacity),
        opacity,
        Affine::IDENTITY,
    );
    let paint = Paint {
        fill: interior.as_ref().map(Interior::fill),
        stroke: stroke_paint(stroke.as_ref()),
    };
    if paint.is_empty() {
        return;
    }
    let visible = TrimmedPath::get(cache, path);
    if !visible.is_empty() {
        sink.path(transform, visible, paint);
    }
}
