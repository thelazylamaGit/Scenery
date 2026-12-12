//! [`Tip`]: arrowheads and dots drawn at the ends of lines and paths.

/// A shape drawn at one end of a [`Line`](crate::Line) or
/// [`Path`](crate::Path), pointing outwards along it. Drawn as part of
/// its stroke: in the stroke's colour and opacity, and a chevron with its
/// width, caps and joins. The stroke stops at the tip's back edge (at a
/// chevron's point, since a chevron is open); when the tips don't fit on
/// a short stroke, both shrink together.
///
/// For a head styled apart from its stroke, add a
/// [`Triangle`](crate::Triangle) as a child instead, and stop a line at
/// it with an [`end_offset`](crate::Line::end_offset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tip {
    /// What is drawn.
    pub shape: TipShape,
    /// How far the tip reaches back from the end: a triangle's or
    /// chevron's length, a circle's radius. Canvas units.
    pub size: f64,
}

/// What a [`Tip`] draws.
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

impl Tip {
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

    /// How far the tip's outline reaches from the end it sits on, not
    /// counting a chevron's stroke: a circle's radius, or the length of an
    /// arrowhead's sides.
    #[must_use]
    pub fn reach(&self) -> f64 {
        let size = self.size.max(0.0);
        match self.shape {
            TipShape::Circle => size,
            TipShape::Triangle { angle, .. }
            | TipShape::Chevron { angle } => {
                size / (angle / 2.0).cos().max(f64::EPSILON)
            }
        }
    }

    fn new(shape: TipShape, size: f64) -> Self {
        Self { shape, size }
    }
}
