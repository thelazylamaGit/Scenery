//! [`Circle`]: filled circles and, with a transparent fill, rings.

use peniko::Color;

/// A circle centred on its node's position. Scale also scales its stroke;
/// for a ring, use a transparent fill and a stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct Circle {
    /// Radius in canvas units.
    pub radius: f64,
    /// Fill colour.
    pub fill: Color,
    /// Outline colour.
    pub stroke_color: Color,
    /// Outline width in canvas units.
    pub stroke_width: f64,
}

impl Default for Circle {
    fn default() -> Self {
        Self {
            radius: 50.0,
            fill: Color::WHITE,
            stroke_color: Color::TRANSPARENT,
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

    /// With an outline of `color`, `width` canvas units wide.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke_color: color,
            stroke_width: width,
            ..self
        }
    }
}

super::stored_in!(Circle, circles);
