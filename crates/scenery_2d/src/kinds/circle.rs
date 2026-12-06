//! [`Circle`]: filled circles and, with a transparent fill, rings.

use std::sync::Arc;

use peniko::{Color, Gradient};

/// A circle centred on its node's position. Scale also scales its stroke;
/// for a ring, use a transparent fill and a stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Circle {
    /// Radius in canvas units.
    pub radius: f64,
    /// Fill colour.
    pub fill: Color,
    /// A gradient that fills the shape instead of `fill`, in the shape's
    /// own space: y up, with the node's position at the origin.
    pub gradient: Option<Arc<Gradient>>,
    /// Outline colour.
    pub stroke: Color,
    /// Outline width in canvas units.
    pub stroke_width: f64,
}

impl Default for Circle {
    fn default() -> Self {
        Self {
            radius: 50.0,
            fill: Color::WHITE,
            gradient: None,
            stroke: Color::TRANSPARENT,
            stroke_width: 0.0,
        }
    }
}

impl Circle {
    /// A white circle of `radius`.
    #[must_use]
    pub fn new(radius: f64) -> Self {
        Self {
            radius,
            ..Self::default()
        }
    }

    /// With fill colour `fill`.
    #[must_use]
    pub fn fill(self, fill: Color) -> Self {
        Self { fill, ..self }
    }

    /// With `gradient` filling it instead of the fill colour, in the
    /// shape's own space: y up, with the node's position at the origin.
    #[must_use]
    pub fn gradient(
        self,
        gradient: impl Into<Arc<Gradient>>,
    ) -> Self {
        Self {
            gradient: Some(gradient.into()),
            ..self
        }
    }

    /// With an outline of `color`, `width` canvas units wide.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke: color,
            stroke_width: width,
            ..self
        }
    }
}

super::stored_in!(Circle, circles);
