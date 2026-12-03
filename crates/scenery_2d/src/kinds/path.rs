//! [`Path`]: stroked curves that can be drawn on gradually.

use std::sync::Arc;

use kurbo::{BezPath, Cap, Join};
use peniko::Color;

/// A stroked curve in its node's space (y up), drawn from `start` to `end`
/// of its length: animate `end` from 0 to 1 to draw it on. The geometry
/// is shared, so cloning a path or replacing it with the same `Arc` is
/// cheap, and the painter reuses its trimmed copy until either changes.
/// Scale also scales its stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// The curve.
    pub geometry: Arc<BezPath>,
    /// Where the drawn part starts, 0 to 1. Each segment counts as an
    /// equal share, however long.
    pub start: f64,
    /// Where the drawn part ends, 0 to 1.
    pub end: f64,
    /// Stroke colour.
    pub stroke: Color,
    /// Stroke width in canvas units.
    pub stroke_width: f64,
    /// How open ends are drawn.
    pub line_cap: Cap,
    /// How corners are drawn.
    pub line_join: Join,
}

impl Path {
    /// A white path along `geometry`, drawn whole.
    #[must_use]
    pub fn new(geometry: impl Into<Arc<BezPath>>) -> Self {
        Self {
            geometry: geometry.into(),
            start: 0.0,
            end: 1.0,
            stroke: Color::WHITE,
            stroke_width: 1.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
        }
    }

    /// With a stroke of `color`, `width` canvas units wide.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke: color,
            stroke_width: width,
            ..self
        }
    }
}

super::stored_in!(Path, paths);
