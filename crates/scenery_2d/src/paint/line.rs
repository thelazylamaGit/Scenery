//! Lines as sink items: the visible stretch of the line, then its tips.

use kurbo::{Affine, Point, Stroke};
use peniko::Color;
use scenery_render::{Sink, StrokePaint};

use super::shapes::{Outline, styled};
use super::tip::{self, Reach, reach};
use crate::{Line, Transform};

/// The most dashes a line is drawn with. Renderers cut them one by one,
/// seen or not, so a line whose length grows without end would hang them.
/// Past this a line is solid.
const MAX_DASHES: f64 = 100_000.0;

/// Draws `line` and its tips. `tip_outlines` keeps its triangle and
/// chevron tips' outlines, start and end.
pub(super) fn line(
    sink: &mut impl Sink,
    tip_outlines: &mut [Option<Outline>; 2],
    line: &Line,
    base: Affine,
    local: &Transform,
    opacity: f64,
) {
    let line_opacity = opacity.clamp(0.0, 1.0) as f32;
    if line_opacity <= 0.0 || line.reveal <= 0.0 {
        return;
    }
    let tips = [line.start_tip.as_deref(), line.end_tip.as_deref()];
    let Some(layout) =
        layout(line, local, tips.map(|tip| tip.map(reach)))
    else {
        return;
    };
    if let Some((start, end)) = layout.shaft
        // A line to infinity has no direction to draw it in.
        && start.is_finite()
        && end.is_finite()
        && let Some((style, color)) =
            outline(line, start.distance(end), line_opacity)
    {
        sink.segment(
            base,
            kurbo::Line::new((start.x, -start.y), (end.x, -end.y)),
            StrokePaint {
                style: &style,
                color,
            },
        );
    }
    for ((tip, placement), outline) in
        tips.into_iter().zip(layout.tips).zip(tip_outlines)
    {
        let (Some(tip), Some(placement)) = (tip, placement) else {
            continue;
        };
        let frame =
            base * Affine::translate((
                placement.position.x,
                -placement.position.y,
            )) * Affine::rotate(-placement.rotation)
                * Affine::scale(placement.fit);
        let style = tip::Style {
            color: line.stroke_color,
            width: line.stroke_width,
            cap: line.line_cap,
            join: line.line_join,
        };
        tip::tip(sink, outline, tip, style, frame, line_opacity);
    }
}

/// Where a line's visible part and tips go, in its parent's space (y up).
struct Layout {
    shaft: Option<(Point, Point)>,
    tips: [Option<Placement>; 2],
}

struct Placement {
    position: Point,
    /// The direction the tip faces, outwards along the line.
    rotation: f64,
    /// Below 1 when the tips don't fit on the line.
    fit: f64,
}

/// `point` (y up) moved by `local`; unchanged for the identity, so its
/// numbers (signed zeros included) stay exact.
fn place(local: &Transform, point: Point) -> Point {
    if *local == Transform::IDENTITY {
        return point;
    }
    let moved = local.affine() * Point::new(point.x, -point.y);
    Point::new(moved.x, -moved.y)
}

/// Where to draw `line` after trimming, reveal and room for its tips, or
/// `None` if nothing shows.
fn layout(
    line: &Line,
    local: &Transform,
    tips: [Option<Reach>; 2],
) -> Option<Layout> {
    let (start, end) =
        (place(local, line.start), place(local, line.end));
    let reveal = line.reveal.clamp(0.0, 1.0);
    if tips.iter().all(Option::is_none)
        && line.start_offset <= 0.0
        && line.end_offset <= 0.0
    {
        return Some(Layout {
            shaft: Some((start, start + (end - start) * reveal)),
            tips: [None, None],
        });
    }
    let delta = end - start;
    let length = delta.hypot();
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let direction = delta / length;
    let distance = (length
        - line.start_offset.max(0.0)
        - line.end_offset.max(0.0))
    .max(0.0)
        * reveal;
    if distance <= 0.0 {
        return None;
    }
    let tip_start =
        start + direction * line.start_offset.max(0.0).min(length);
    let tip_end = tip_start + direction * distance;
    let [start_tip, end_tip] = tips;
    let cover = |tip: Option<Reach>| tip.map_or(0.0, |t| t.cover);
    let fit = tip::fit(tips, distance);
    let shaft_start = tip_start + direction * cover(start_tip) * fit;
    let shaft_end = tip_end - direction * cover(end_tip) * fit;
    let angle = direction.y.atan2(direction.x);
    let placement = |tip: Option<Reach>, position, rotation| {
        tip.map(|_| Placement {
            position,
            rotation,
            fit,
        })
    };
    Some(Layout {
        shaft: (shaft_start.distance_squared(shaft_end) > 1e-18)
            .then_some((shaft_start, shaft_end)),
        tips: [
            placement(
                start_tip,
                tip_start,
                angle + std::f64::consts::PI,
            ),
            placement(end_tip, tip_end, angle),
        ],
    })
}

/// A line's stroke, dashed if it has a pattern, for a `length` of it.
///
/// # Panics
///
/// If the dash pattern has a negative or non-finite length, or sums to 0.
#[track_caller]
fn outline(
    line: &Line,
    length: f64,
    opacity: f32,
) -> Option<(Stroke, Color)> {
    let (stroke, color) = styled(
        line.stroke_color,
        line.stroke_width,
        line.line_cap,
        line.line_join,
        opacity,
    )?;
    if line.line_dash.is_empty() {
        return Some((stroke, color));
    }
    let period: f64 = line.line_dash.iter().sum();
    assert!(
        line.dash_offset.is_finite()
            && line
                .line_dash
                .iter()
                .all(|d| d.is_finite() && *d >= 0.0)
            && period > 0.0,
        "line dash lengths must be finite, nonnegative and have a positive period"
    );
    let dashes = length / period * line.line_dash.len() as f64;
    if dashes > MAX_DASHES {
        return Some((stroke, color));
    }
    let dashed =
        stroke.with_dashes(line.dash_offset, line.line_dash.iter());
    Some((dashed, color))
}
