//! [`Rectangle`]: rectangles, optionally with rounded corners.

use kurbo::{Cap, Join, Rect, RoundedRectRadii, Size, Vec2};
use peniko::Color;

/// A rectangle, placed by its node's transform at its
/// [`anchor`](Self::anchor), with a radius per corner. Scale changes its
/// size and corner radii but not its stroke width.
#[derive(Clone, Debug, PartialEq)]
pub struct Rectangle {
    /// Width and height in canvas units.
    pub size: Size,
    /// The point the node's position marks, and that the rectangle turns
    /// and scales about, as a fraction of its half-size: `(0, 0)` is the
    /// centre, `(1, 1)` the top-right corner (y up). See [`anchor`].
    pub anchor: Vec2,
    /// Fill colour.
    pub fill: Color,
    /// Outline colour.
    pub stroke_color: Color,
    /// Outline width in canvas units.
    pub stroke_width: f64,
    /// How stroke ends and dash ends are drawn.
    pub line_cap: Cap,
    /// How stroke corners are drawn.
    pub line_join: Join,
    /// Corner radii in canvas units, named as seen (top is up), in CSS's
    /// order: top left, top right, bottom right, bottom left; 0 for a
    /// sharp corner. Fitted to the size as CSS fits them when drawn (see
    /// `scenery_render::RoundedBox`).
    pub radii: RoundedRectRadii,
}

impl Default for Rectangle {
    fn default() -> Self {
        Self {
            size: Size::new(100.0, 100.0),
            anchor: anchor::CENTER,
            fill: Color::WHITE,
            stroke_color: Color::TRANSPARENT,
            stroke_width: 0.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
            radii: RoundedRectRadii::from_single_radius(0.0),
        }
    }
}

impl Rectangle {
    /// A white `width` × `height` rectangle.
    #[must_use]
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            size: Size::new(width, height),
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

    /// With corners rounded to `radii`: one radius for all four, or four
    /// in CSS's order (top left, top right, bottom right, bottom left).
    #[must_use]
    pub fn radius(self, radii: impl Into<RoundedRectRadii>) -> Self {
        Self {
            radii: radii.into(),
            ..self
        }
    }

    /// The rectangle in its own coordinates at `scale`, placed so its
    /// anchor is at the origin; y points down.
    #[must_use]
    pub fn local_rect(&self, scale: f64) -> Rect {
        let half = Vec2::new(self.size.width, self.size.height)
            * (scale / 2.0);
        // The anchor's y points up, as positions do.
        let shift = Vec2::new(
            self.anchor.x * half.x,
            -self.anchor.y * half.y,
        );
        Rect::new(-half.x, -half.y, half.x, half.y) - shift
    }
}

super::stored_in!(Rectangle, rectangles);

/// Named [`Rectangle::anchor`] points.
pub mod anchor {
    use kurbo::Vec2;

    /// The centre, the default.
    pub const CENTER: Vec2 = Vec2::new(0.0, 0.0);
    /// The middle of the top edge.
    pub const TOP: Vec2 = Vec2::new(0.0, 1.0);
    /// The middle of the bottom edge.
    pub const BOTTOM: Vec2 = Vec2::new(0.0, -1.0);
    /// The middle of the left edge.
    pub const LEFT: Vec2 = Vec2::new(-1.0, 0.0);
    /// The middle of the right edge.
    pub const RIGHT: Vec2 = Vec2::new(1.0, 0.0);
    /// The top-left corner.
    pub const TOP_LEFT: Vec2 = Vec2::new(-1.0, 1.0);
    /// The top-right corner.
    pub const TOP_RIGHT: Vec2 = Vec2::new(1.0, 1.0);
    /// The bottom-left corner.
    pub const BOTTOM_LEFT: Vec2 = Vec2::new(-1.0, -1.0);
    /// The bottom-right corner.
    pub const BOTTOM_RIGHT: Vec2 = Vec2::new(1.0, -1.0);
}
