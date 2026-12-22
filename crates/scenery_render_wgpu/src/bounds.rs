//! Where an item can draw on screen: a conservative box in pixels.
//!
//! Conservative means never smaller than what the item draws. A box too big
//! only costs ordering a little; one too small would let an item be drawn
//! under something it should cover.

use kurbo::{Affine, PathEl, Point, Rect, Shape, Stroke};
use scenery_render::{
    GlyphStyle, GlyphTransform, Item, Paint, StrokePaint,
};

/// How far past its outline a stroke can reach: half its width, or as far
/// as its sharpest join's miter allows.
fn stroke_reach(stroke: Option<StrokePaint<'_>>) -> f64 {
    stroke.map_or(0.0, |stroke| style_reach(stroke.style))
}

fn style_reach(style: &Stroke) -> f64 {
    let Stroke {
        width, miter_limit, ..
    } = *style;
    width * 0.5 * miter_limit.max(std::f64::consts::SQRT_2)
}

/// The most `transform` lengthens any vector: its largest singular value.
fn stretch(transform: GlyphTransform) -> f64 {
    let [a, b, c, d] = transform.0.map(f64::from);
    let sum = a * a + b * b + c * c + d * d;
    let det = a * d - b * c;
    ((sum + (sum * sum - 4.0 * det * det).max(0.0).sqrt()) / 2.0)
        .sqrt()
}

fn paint_reach(paint: Paint<'_>) -> f64 {
    stroke_reach(paint.stroke)
}

/// `local` grown by `reach` on every side, then carried to the screen.
fn on_screen(transform: Affine, local: Rect, reach: f64) -> Rect {
    transform.transform_rect_bbox(local.inflate(reach, reach))
}

/// How far a glyph's outline can reach from its origin, in ems. Generous on
/// purpose: real fonts stay well within it.
const GLYPH_REACH_EMS: f64 = 2.0;

/// The box on screen `item` can draw into, in pixels; `None` when it
/// can't be bounded (a non-finite transform, an empty path), in which case
/// it is treated as covering everything.
pub(crate) fn screen_bounds(item: &Item<'_>) -> Option<Rect> {
    let bounds = match *item {
        Item::Rect {
            transform,
            shape,
            paint,
        } => on_screen(transform, shape.rect(), paint_reach(paint)),
        Item::Circle {
            transform,
            shape,
            paint,
        } => on_screen(
            transform,
            shape.bounding_box(),
            paint_reach(paint),
        ),
        Item::Segment {
            transform,
            shape,
            stroke,
        } => on_screen(
            transform,
            shape.bounding_box(),
            stroke_reach(Some(stroke)),
        ),
        Item::Outline {
            transform,
            elements,
            paint,
        } => {
            let points = elements.iter().flat_map(|element| {
                let (a, b, c) = match *element {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => {
                        (Some(p), None, None)
                    }
                    PathEl::QuadTo(p, q) => (Some(p), Some(q), None),
                    PathEl::CurveTo(p, q, r) => {
                        (Some(p), Some(q), Some(r))
                    }
                    PathEl::ClosePath => (None, None, None),
                };
                [a, b, c].into_iter().flatten()
            });
            on_screen(
                transform,
                points_box(points)?,
                paint_reach(paint),
            )
        }
        Item::Path {
            transform,
            geometry,
            paint,
        } => {
            if geometry.elements().is_empty() {
                return None;
            }
            // The control points' box contains the curve and is cheaper
            // than its exact bounds.
            on_screen(
                transform,
                geometry.control_box(),
                paint_reach(paint),
            )
        }
        Item::Glyphs { run, glyphs } => {
            let origins = glyphs.iter().map(|glyph| {
                Point::new(glyph.x.into(), glyph.y.into())
            });
            let stroke = match run.style {
                GlyphStyle::Fill => 0.0,
                GlyphStyle::Stroke(style) => style_reach(style),
            };
            // A transformed glyph turns and scales about its origin, so
            // the most any glyph stretches bounds them all.
            let stretch = glyphs
                .iter()
                .map(|glyph| stretch(glyph.transform))
                .fold(1.0, f64::max);
            let reach = (f64::from(run.font_size) * GLYPH_REACH_EMS
                + stroke)
                * stretch;
            on_screen(run.transform, points_box(origins)?, reach)
        }
        Item::BoxShadow {
            transform,
            shape,
            shadow,
        } => on_screen(transform, shadow.cast(*shape).bounds(), 0.0),
        _ => return None,
    };
    is_finite(bounds).then_some(bounds)
}

fn points_box(
    mut points: impl Iterator<Item = Point>,
) -> Option<Rect> {
    let first = points.next()?;
    Some(
        points
            .fold(Rect::from_points(first, first), |rect, point| {
                rect.union_pt(point)
            }),
    )
}

fn is_finite(rect: Rect) -> bool {
    [rect.x0, rect.y0, rect.x1, rect.y1]
        .iter()
        .all(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kurbo::{BezPath, Circle, Line, Stroke};
    use peniko::{Blob, Color, FontData};
    use scenery_render::{
        DisplayList, Glyph, GlyphMethod, GlyphRun, Sink,
    };

    use super::*;

    fn bounds_of(
        paint: impl FnOnce(&mut DisplayList),
    ) -> Option<Rect> {
        let mut list = DisplayList::new();
        paint(&mut list);
        screen_bounds(&list.get(0).expect("one item"))
    }

    #[test]
    fn covers_the_stroke_and_the_transform() {
        let style = Stroke::new(4.0);
        let bounds = bounds_of(|list| {
            list.circle(
                Affine::translate((100.0, 50.0)) * Affine::scale(2.0),
                Circle::new(Point::ZERO, 10.0),
                Paint {
                    fill: None,
                    stroke: Some(StrokePaint {
                        style: &style,
                        color: Color::WHITE,
                    }),
                },
            );
        })
        .expect("bounded");
        // Radius 10, plus the stroke's half width grown for miters, doubled.
        assert!(
            bounds.x0 <= 100.0 - 24.0 && bounds.x1 >= 100.0 + 24.0
        );
        assert!(bounds.y0 <= 50.0 - 24.0 && bounds.y1 >= 50.0 + 24.0);
    }

    #[test]
    fn segments_and_paths_are_bounded() {
        let style = Stroke::new(2.0);
        let segment = bounds_of(|list| {
            list.segment(
                Affine::IDENTITY,
                Line::new((10.0, 10.0), (90.0, 10.0)),
                StrokePaint {
                    style: &style,
                    color: Color::WHITE,
                },
            );
        })
        .expect("bounded");
        assert!(
            segment.y0 < 10.0
                && segment.y1 > 10.0
                && segment.x1 >= 90.0
        );

        let empty = bounds_of(|list| {
            list.path(
                Affine::IDENTITY,
                &Arc::new(BezPath::new()),
                Paint::default(),
            );
        });
        assert_eq!(empty, None);
    }

    #[test]
    fn glyph_runs_reach_past_their_origins() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let bounds = bounds_of(|list| {
            list.glyphs(
                GlyphRun {
                    transform: Affine::translate((50.0, 50.0)),
                    font: &font,
                    font_size: 10.0,
                    normalized_coords: &[],
                    style: GlyphStyle::Fill,
                    method: GlyphMethod::Vector,
                },
                [Glyph::new(1, 0.0, 0.0, Color::WHITE)].into_iter(),
            );
        })
        .expect("bounded");
        // Two ems either side of the origin (`contains` excludes the far
        // edge, so check just inside it).
        assert!(bounds.contains(Point::new(30.0, 30.0)));
        assert!(bounds.contains(Point::new(69.9, 69.9)));
    }

    #[test]
    fn a_scaled_glyph_widens_its_runs_bounds() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let bounds = bounds_of(|list| {
            list.glyphs(
                GlyphRun {
                    transform: Affine::translate((50.0, 50.0)),
                    font: &font,
                    font_size: 10.0,
                    normalized_coords: &[],
                    style: GlyphStyle::Fill,
                    method: GlyphMethod::Vector,
                },
                [Glyph {
                    transform: GlyphTransform::from_affine(
                        Affine::rotate(1.0) * Affine::scale(3.0),
                    ),
                    ..Glyph::new(1, 0.0, 0.0, Color::WHITE)
                }]
                .into_iter(),
            );
        })
        .expect("bounded");
        // Three times two ems either side.
        assert!(bounds.contains(Point::new(-9.9, -9.9)));
        assert!(bounds.contains(Point::new(109.9, 109.9)));
    }
}
