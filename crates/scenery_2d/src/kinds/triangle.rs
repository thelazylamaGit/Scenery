//! [`Triangle`]: filled arrowheads, optionally with rounded corners.

use kurbo::{Cap, Join};
use peniko::Color;

/// A filled triangle pointing along its node's +x axis, its tip at the
/// node's position: an arrowhead, or any pointed shape. Scale also scales
/// its stroke. A line's own arrowheads are a [`Tip`](crate::Tip).
#[derive(Clone, Debug, PartialEq)]
pub struct Triangle {
    /// Distance from the tip to the back edge, in canvas units.
    pub size: f64,
    /// Opening angle at the tip, in radians, between 0 and pi.
    pub angle: f64,
    /// Corner radius in canvas units, clamped to what fits; 0 for sharp
    /// corners.
    pub radius: f64,
    /// Fill colour.
    pub fill: Color,
    /// Outline colour.
    pub stroke_color: Color,
    /// Outline width in canvas units.
    pub stroke_width: f64,
    /// How stroke ends are drawn.
    pub line_cap: Cap,
    /// How stroke corners are drawn.
    pub line_join: Join,
}

impl Default for Triangle {
    fn default() -> Self {
        Self {
            size: 24.0,
            angle: std::f64::consts::FRAC_PI_3,
            radius: 0.0,
            fill: Color::WHITE,
            stroke_color: Color::TRANSPARENT,
            stroke_width: 0.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
        }
    }
}

impl Triangle {
    /// A white triangle `size` long, opening at `angle` radians.
    #[must_use]
    pub fn new(size: f64, angle: f64) -> Self {
        Self {
            size,
            angle,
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

    /// With corners rounded to `radius`.
    #[must_use]
    pub fn radius(self, radius: f64) -> Self {
        Self { radius, ..self }
    }
}

super::stored_in!(Triangle, triangles);
