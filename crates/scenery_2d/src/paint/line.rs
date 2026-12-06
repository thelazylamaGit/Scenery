//! Lines as sink items: the visible stretch of the line, then its tips.

use kurbo::{Affine, Point, Stroke};
use peniko::Color;
use scenery_render::{Paint, Sink, StrokePaint};

use super::shapes::{Outline, faded, styled};
use crate::{Line, LineTip, TipShape, Transform};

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
    let tips = [line.start_tip.as_ref(), line.end_tip.as_ref()];
    let Some(layout) =
        layout(line, local, tips.map(|tip| tip.map(reach)))
    else {
        return;
    };
    if let Some((start, end)) = layout.shaft
        && let Some((style, color)) = outline(line, line_opacity)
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
        self::tip(sink, outline, tip, line, frame, line_opacity);
    }
}

/// Draws `tip` of `line` into `frame`: its point (or centre) at the
/// origin, facing +x. `outline` keeps a triangle's or chevron's outline.
fn tip(
    sink: &mut impl Sink,
    outline: &mut Option<Outline>,
    tip: &LineTip,
    line: &Line,
    frame: Affine,
    opacity: f32,
) {
    if tip.size <= 0.0 || frame.determinant() == 0.0 {
        return;
    }
    let color = line.stroke;
    match tip.shape {
        TipShape::Circle => {
            if let Some(fill) = faded(color, opacity) {
                sink.circle(
                    frame,
                    kurbo::Circle::new(Point::ZERO, tip.size),
                    Paint {
                        fill: Some(fill.into()),
                        stroke: None,
                    },
                );
            }
        }
        TipShape::Triangle { angle, radius } => {
            if let Some(fill) = faded(color, opacity) {
                let outline = Outline::triangle(
                    outline, tip.size, angle, radius,
                );
                sink.outline(
                    frame,
                    outline.elements(),
                    Paint {
                        fill: Some(fill.into()),
                        stroke: None,
                    },
                );
            }
        }
        TipShape::Chevron { angle } => {
            // Drawn as the line is: its width, caps and joins.
            if let Some((style, color)) = styled(
                color,
                line.stroke_width,
                line.line_cap,
                line.line_join,
                opacity,
            ) {
                let outline =
                    Outline::chevron(outline, tip.size, angle);
                sink.outline(
                    frame,
                    outline.elements(),
                    Paint {
                        fill: None,
                        stroke: Some(StrokePaint {
                            style: &style,
                            color,
                        }),
                    },
                );
            }
        }
    }
}

/// How a tip sits on its line's end.
#[derive(Clone, Copy)]
struct Reach {
    /// How far the tip reaches back along the line from the end.
    extent: f64,
    /// How much of the line it covers: its extent, or nothing for an open
    /// chevron, which the line runs up to the point of.
    cover: f64,
}

/// How `tip`, with its point (or centre) on the line's end, sits on the
/// line: its back edge is `size` behind its point.
fn reach(tip: &LineTip) -> Reach {
    let extent = tip.size.max(0.0);
    let cover = match tip.shape {
        TipShape::Circle | TipShape::Triangle { .. } => extent,
        TipShape::Chevron { .. } => 0.0,
    };
    Reach { extent, cover }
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
    let extent = |tip: Option<Reach>| tip.map_or(0.0, |t| t.extent);
    let cover = |tip: Option<Reach>| tip.map_or(0.0, |t| t.cover);
    let total = extent(start_tip) + extent(end_tip);
    // Shrink both tips together, never reversing a short shaft.
    let fit = if total > distance {
        distance / total
    } else {
        1.0
    };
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

/// A line's stroke, dashed if it has a pattern.
///
/// # Panics
///
/// If the dash pattern has a negative or non-finite length, or sums to 0.
#[track_caller]
fn outline(line: &Line, opacity: f32) -> Option<(Stroke, Color)> {
    let (stroke, color) = styled(
        line.stroke,
        line.stroke_width,
        line.line_cap,
        line.line_join,
        opacity,
    )?;
    if line.line_dash.is_empty() {
        return Some((stroke, color));
    }
    assert!(
        line.dash_offset.is_finite()
            && line
                .line_dash
                .iter()
                .all(|d| d.is_finite() && *d >= 0.0)
            && line.line_dash.iter().sum::<f64>() > 0.0,
        "line dash lengths must be finite, nonnegative and have a positive period"
    );
    let dashed =
        stroke.with_dashes(line.dash_offset, line.line_dash.iter());
    Some((dashed, color))
}
