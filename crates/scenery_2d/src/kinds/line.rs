//! [`Line`]: straight lines, optionally dashed, trimmed or with tips.

use std::sync::Arc;

use kurbo::{Cap, Join, Point};
use peniko::Color;

use super::Tip;

/// A straight stroke between two points of its node's space (y up). Its
/// node's transform moves the points; the stroke width and tips keep
/// their size.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Line, Tip, World};
///
/// let mut world = World::new();
/// let arrow = world.add(
///     Line::new((0.0, 0.0), (100.0, 0.0))
///         .stroke(peniko::Color::WHITE, 2.0)
///         .end_tip(Tip::triangle(12.0, 0.8)),
/// );
/// // Tips are part of the line, so they animate through it.
/// if let Some(head) = &mut world[arrow].end_tip {
///     head.size = 16.0;
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Where the line starts.
    pub start: Point,
    /// Where the line ends.
    pub end: Point,
    /// Stroke colour.
    pub stroke_color: Color,
    /// Stroke width in canvas units.
    pub stroke_width: f64,
    /// How the ends, and dash ends, are drawn.
    pub line_cap: Cap,
    /// How corners are drawn.
    pub line_join: Join,
    /// How much of the line is drawn, 0 (none) to 1 (all), from `start`.
    pub reveal: f64,
    /// Alternating dash and gap lengths; empty for a solid line. A line
    /// too long for its dashes to be seen, over 100,000 of them, is solid.
    pub line_dash: Arc<[f64]>,
    /// How far into the dash pattern the line starts.
    pub dash_offset: f64,
    /// Distance trimmed from the start, in canvas units.
    pub start_offset: f64,
    /// Distance trimmed from the end, in canvas units.
    pub end_offset: f64,
    /// The shape drawn at `start`, pointing back past it. Boxed, since
    /// most lines have none.
    pub start_tip: Option<Box<Tip>>,
    /// The shape drawn at `end`, pointing on past it.
    pub end_tip: Option<Box<Tip>>,
}

impl Line {
    /// A white line from `start` to `end`.
    #[must_use]
    pub fn new(
        start: impl Into<Point>,
        end: impl Into<Point>,
    ) -> Self {
        Self {
            start: start.into(),
            end: end.into(),
            stroke_color: Color::WHITE,
            stroke_width: 1.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
            reveal: 1.0,
            line_dash: Arc::from([]),
            dash_offset: 0.0,
            start_offset: 0.0,
            end_offset: 0.0,
            start_tip: None,
            end_tip: None,
        }
    }

    /// With a stroke of `color`, `width` canvas units wide.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke_color: color,
            stroke_width: width,
            ..self
        }
    }

    /// With `tip` drawn at the start.
    #[must_use]
    pub fn start_tip(self, tip: Tip) -> Self {
        Self {
            start_tip: Some(Box::new(tip)),
            ..self
        }
    }

    /// With `tip` drawn at the end.
    #[must_use]
    pub fn end_tip(self, tip: Tip) -> Self {
        Self {
            end_tip: Some(Box::new(tip)),
            ..self
        }
    }
}

super::stored_in!(Line, lines);
