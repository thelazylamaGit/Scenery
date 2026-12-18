//! [`Chevron`]: open arrowheads.

use kurbo::{Cap, Join};
use peniko::Color;

/// An open arrowhead, two strokes meeting at a tip that points along its
/// node's +x axis. Scale also scales its stroke. A line's own arrowheads
/// are a [`Tip`](crate::Tip).
#[derive(Clone, Debug, PartialEq)]
pub struct Chevron {
    /// Distance from the tip to the open ends, in canvas units.
    pub size: f64,
    /// Opening angle at the tip, in radians, between 0 and pi.
    pub angle: f64,
    /// Stroke colour.
    pub stroke_color: Color,
    /// Stroke width in canvas units.
    pub stroke_width: f64,
    /// How the open ends are drawn.
    pub line_cap: Cap,
    /// How the tip is drawn.
    pub line_join: Join,
}

impl Default for Chevron {
    fn default() -> Self {
        Self {
            size: 24.0,
            angle: std::f64::consts::FRAC_PI_3,
            stroke_color: Color::WHITE,
            stroke_width: 2.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
        }
    }
}

impl Chevron {
    /// A white chevron `size` long, opening at `angle` radians.
    #[must_use]
    pub fn new(size: f64, angle: f64) -> Self {
        Self {
            size,
            angle,
            ..Self::default()
        }
    }

    /// With strokes of `color`, `width` canvas units wide.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke_color: color,
            stroke_width: width,
            ..self
        }
    }
}

super::stored_in!(Chevron, chevrons);
