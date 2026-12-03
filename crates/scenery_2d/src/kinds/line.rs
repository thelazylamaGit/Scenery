//! [`Line`]: straight lines, optionally dashed, trimmed or with tips.

use std::sync::Arc;

use kurbo::{Cap, Join, Point};
use peniko::Color;

/// A straight stroke between two points of its node's space (y up). Its
/// node's transform moves the points; the stroke width and tips keep
/// their size.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Line, LineTip, World};
///
/// let mut world = World::new();
/// let arrow = world.add(
///     Line::new((0.0, 0.0), (100.0, 0.0))
///         .stroke(peniko::Color::WHITE, 2.0)
///         .end_tip(LineTip::triangle(12.0, 0.8)),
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
    pub stroke: Color,
    /// Stroke width in canvas units.
    pub stroke_width: f64,
    /// How the ends, and dash ends, are drawn.
    pub line_cap: Cap,
    /// How corners are drawn.
    pub line_join: Join,
    /// How much of the line is drawn, 0 (none) to 1 (all), from `start`.
    pub reveal: f64,
    /// Alternating dash and gap lengths; empty for a solid line.
    pub line_dash: Arc<[f64]>,
    /// How far into the dash pattern the line starts.
    pub dash_offset: f64,
    /// Distance trimmed from the start, in canvas units.
    pub start_offset: f64,
    /// Distance trimmed from the end, in canvas units.
    pub end_offset: f64,
    /// The shape drawn at `start`, pointing back past it.
    pub start_tip: Option<LineTip>,
    /// The shape drawn at `end`, pointing on past it.
    pub end_tip: Option<LineTip>,
}

/// A shape drawn at one end of a [`Line`], pointing outwards along it.
/// Drawn as part of the line: in its stroke colour and opacity, and a
/// chevron with its stroke width, caps and joins. The line stops at the
/// tip's back edge (at a chevron's point, since a chevron is open); when
/// the tips don't fit on a short line, both shrink together.
///
/// For a head styled apart from its line, add a
/// [`Triangle`](crate::Triangle) as a child of the line, and an
/// [`end_offset`](Line::end_offset) to stop the line at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineTip {
    /// What is drawn.
    pub shape: TipShape,
    /// How far the tip reaches back from the line's end: a triangle's or
    /// chevron's length, a circle's radius. Canvas units.
    pub size: f64,
}

/// What a [`LineTip`] draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TipShape {
    /// A dot centred on the end.
    Circle,
    /// A filled arrowhead with its point on the end.
    Triangle {
        /// The angle between its sides at the point, in radians: between
        /// zero and pi.
        angle: f64,
        /// How round its corners are, in canvas units; 0 for sharp.
        radius: f64,
    },
    /// An open arrowhead, two strokes meeting at its point on the end.
    Chevron {
        /// The angle between its strokes, in radians: between zero and
        /// pi.
        angle: f64,
    },
}

impl LineTip {
    /// A dot of `radius`.
    #[must_use]
    pub fn circle(radius: f64) -> Self {
        Self::new(TipShape::Circle, radius)
    }

    /// A filled arrowhead `size` long, opening at `angle` radians.
    #[must_use]
    pub fn triangle(size: f64, angle: f64) -> Self {
        Self::new(TipShape::Triangle { angle, radius: 0.0 }, size)
    }

    /// A filled arrowhead `size` long, opening at `angle` radians, with
    /// corners rounded by `radius`.
    #[must_use]
    pub fn rounded_triangle(
        size: f64,
        angle: f64,
        radius: f64,
    ) -> Self {
        Self::new(TipShape::Triangle { angle, radius }, size)
    }

    /// An open arrowhead `size` long, opening at `angle` radians.
    #[must_use]
    pub fn chevron(size: f64, angle: f64) -> Self {
        Self::new(TipShape::Chevron { angle }, size)
    }

    fn new(shape: TipShape, size: f64) -> Self {
        Self { shape, size }
    }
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
            stroke: Color::WHITE,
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
            stroke: color,
            stroke_width: width,
            ..self
        }
    }

    /// With `tip` drawn at the start.
    #[must_use]
    pub fn start_tip(self, tip: LineTip) -> Self {
        Self {
            start_tip: Some(tip),
            ..self
        }
    }

    /// With `tip` drawn at the end.
    #[must_use]
    pub fn end_tip(self, tip: LineTip) -> Self {
        Self {
            end_tip: Some(tip),
            ..self
        }
    }
}

super::stored_in!(Line, lines);
