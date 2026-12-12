//! Paths as sink items, trimmed to their visible range.

use std::sync::Arc;

use kurbo::{Affine, BezPath, Point};
use peniko::Gradient;
use scenery_render::{Paint, Sink};

use super::shapes::{
    FLIP_Y, Interior, Outline, faded, stroke_paint, styled,
};
use super::tip::{self, Reach, reach};
use crate::geometry;
use crate::{Path, Tip, Transform, Trim};

/// The part of a path between its start and end, kept until they, how
/// they are measured, its tips or its geometry change.
#[derive(Debug)]
pub(super) struct TrimmedPath {
    /// The geometry it was trimmed from, compared by pointer.
    source: Arc<BezPath>,
    range: (f64, f64, Trim),
    tips: [Option<Tip>; 2],
    /// Shared with the sink each frame rather than copied.
    visible: Arc<BezPath>,
    /// Where the tips go, if the path has any.
    tipped: Option<Tipped>,
    /// The tips' triangle and chevron outlines, start and end, kept
    /// through retrims.
    outlines: [Option<Outline>; 2],
}

/// A tipped path's stroke and tips.
#[derive(Debug)]
struct Tipped {
    /// The visible part less what its tips cover.
    shaft: Arc<BezPath>,
    tips: [Option<Placement>; 2],
}

/// Where a tip goes, in the path's own space (y up).
#[derive(Clone, Copy, Debug)]
struct Placement {
    position: Point,
    /// The direction the tip faces, outwards along the path.
    rotation: f64,
    /// Below 1 when the tips don't fit on the path.
    fit: f64,
}

impl TrimmedPath {
    /// `path`'s visible part from `entry`, trimmed again if `entry` is
    /// empty or was trimmed from other geometry, range, measure or tips.
    fn get<'a>(
        entry: &'a mut Option<Self>,
        path: &Path,
    ) -> &'a mut Self {
        let range = (path.start, path.end, path.trim_by);
        let tips =
            [path.start_tip.as_deref(), path.end_tip.as_deref()]
                .map(|tip| tip.copied());
        if entry.as_ref().is_none_or(|cached| {
            !Arc::ptr_eq(&cached.source, &path.geometry)
                || cached.range != range
                || cached.tips != tips
        }) {
            let outlines = entry
                .take()
                .map(|old| old.outlines)
                .unwrap_or_default();
            let visible = Arc::new(geometry::trace_range(
                &path.geometry,
                path.start,
                path.end,
                path.trim_by,
            ));
            let tipped = tips
                .iter()
                .any(Option::is_some)
                .then(|| Tipped::new(&visible, tips))
                .flatten();
            *entry = Some(Self {
                source: path.geometry.clone(),
                range,
                tips,
                visible,
                tipped,
                outlines,
            });
        }
        entry.as_mut().expect("just filled")
    }
}

impl Tipped {
    /// Where `tips` go on `visible`, and what of it the stroke still
    /// draws; `None` if nothing shows. Each tip faces along the chord
    /// from its back edge to its point, so it lines up with the curve
    /// beneath it rather than with the last instant's tangent.
    fn new(
        visible: &BezPath,
        tips: [Option<Tip>; 2],
    ) -> Option<Self> {
        let measured = geometry::Measured::new(visible)?;
        let length = measured.total();
        let reaches = tips.map(|tip| tip.as_ref().map(reach));
        let fit = tip::fit(reaches, length);
        let (lead, trail) = measured.end_chords();
        let [start, end] = [
            (measured.start(), 0.0, -lead),
            (measured.end(), length, trail),
        ];
        let place =
            |reach: Option<Reach>,
             (point, at, chord): (Point, f64, kurbo::Vec2),
             inwards: f64| {
                reach.map(|reach| {
                    let back = measured
                        .point_at(at + inwards * reach.extent * fit);
                    let facing = point - back;
                    let facing = if facing.hypot2() > 1e-18 {
                        facing
                    } else {
                        chord
                    };
                    Placement {
                        position: point,
                        rotation: facing.y.atan2(facing.x),
                        fit,
                    }
                })
            };
        let [start_reach, end_reach] = reaches;
        let cover = |reach: Option<Reach>| {
            reach.map_or(0.0, |r| r.cover * fit)
        };
        let (from, to) = (cover(start_reach), cover(end_reach));
        let shaft = if from <= 0.0 && to <= 0.0 {
            Arc::new(visible.clone())
        } else if length > 0.0 {
            Arc::new(geometry::trace_range(
                visible,
                from / length,
                1.0 - to / length,
                Trim::Length,
            ))
        } else {
            Arc::new(BezPath::new())
        };
        Some(Self {
            shaft,
            tips: [
                place(start_reach, start, 1.0),
                place(end_reach, end, -1.0),
            ],
        })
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
    let fill = interior.as_ref().map(Interior::fill);
    let tipped = path.start_tip.is_some() || path.end_tip.is_some();
    if fill.is_none() && stroke.is_none() && !tipped {
        return;
    }
    let trimmed = TrimmedPath::get(cache, path);
    let Some(tips) = &trimmed.tipped else {
        if !trimmed.visible.is_empty() {
            sink.path(
                transform,
                &trimmed.visible,
                Paint {
                    fill,
                    stroke: stroke_paint(stroke.as_ref()),
                },
            );
        }
        return;
    };
    // The fill covers the whole drawn part; the stroke stops at the tips.
    if fill.is_some() && !trimmed.visible.is_empty() {
        sink.path(
            transform,
            &trimmed.visible,
            Paint { fill, stroke: None },
        );
    }
    if stroke.is_some() && !tips.shaft.is_empty() {
        sink.path(
            transform,
            &tips.shaft,
            Paint {
                fill: None,
                stroke: stroke_paint(stroke.as_ref()),
            },
        );
    }
    let style = tip::Style {
        color: path.stroke,
        width: path.stroke_width,
        cap: path.line_cap,
        join: path.line_join,
    };
    let ends = [path.start_tip.as_deref(), path.end_tip.as_deref()];
    for ((tip, placement), outline) in
        ends.into_iter().zip(tips.tips).zip(&mut trimmed.outlines)
    {
        let (Some(tip), Some(placement)) = (tip, placement) else {
            continue;
        };
        // Tip outlines are y down; the path's frame is y up.
        let frame = transform
            * Affine::translate(placement.position.to_vec2())
            * Affine::rotate(placement.rotation)
            * Affine::scale(placement.fit)
            * FLIP_Y;
        tip::tip(sink, outline, tip, style, frame, opacity);
    }
}
