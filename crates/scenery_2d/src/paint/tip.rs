//! Tips as sink items, shared by lines and paths.

use kurbo::{Affine, Cap, Join, Point};
use peniko::Color;
use scenery_render::{Paint, Sink, StrokePaint};

use super::shapes::{Outline, faded, styled};
use crate::{Tip, TipShape};

/// The stroke a tip is drawn as part of.
#[derive(Clone, Copy)]
pub(super) struct Style {
    pub color: Color,
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
}

/// Draws `tip` into `frame` (y down): its point (or centre) at the
/// origin, facing +x. `outline` keeps a triangle's or chevron's outline.
pub(super) fn tip(
    sink: &mut impl Sink,
    outline: &mut Option<Outline>,
    tip: &Tip,
    style: Style,
    frame: Affine,
    opacity: f32,
) {
    if tip.size <= 0.0 || frame.determinant() == 0.0 {
        return;
    }
    match tip.shape {
        TipShape::Circle => {
            if let Some(fill) = faded(style.color, opacity) {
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
            if let Some(fill) = faded(style.color, opacity) {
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
            // Drawn as its stroke is: its width, caps and joins.
            if let Some((stroke, color)) = styled(
                style.color,
                style.width,
                style.cap,
                style.join,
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
                            style: &stroke,
                            color,
                        }),
                    },
                );
            }
        }
    }
}

/// How a tip sits on its stroke's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Reach {
    /// How far the tip reaches back along the stroke from the end.
    pub extent: f64,
    /// How much of the stroke it covers: its extent, or nothing for an
    /// open chevron, which the stroke runs up to the point of.
    pub cover: f64,
}

/// How `tip`, with its point (or centre) on the stroke's end, sits on the
/// stroke: its back edge is `size` behind its point.
pub(super) fn reach(tip: &Tip) -> Reach {
    let extent = tip.size.max(0.0);
    let cover = match tip.shape {
        TipShape::Circle | TipShape::Triangle { .. } => extent,
        TipShape::Chevron { .. } => 0.0,
    };
    Reach { extent, cover }
}

/// How much two tips shrink to fit on a stroke `length` long: 1 if they
/// fit, less if they'd overlap, never reversing a short shaft.
pub(super) fn fit(tips: [Option<Reach>; 2], length: f64) -> f64 {
    let total: f64 = tips.iter().flatten().map(|t| t.extent).sum();
    if total > length { length / total } else { 1.0 }
}
