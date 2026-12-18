//! [`Path`]: stroked and filled curves that can be drawn on gradually.

use std::sync::Arc;

use kurbo::{BezPath, Cap, Join};
use peniko::Color;

use super::Tip;

/// A curve in its node's space (y up), stroked, filled or both, drawn
/// from `start` to `end` of its length, measured as
/// [`trim_by`](Self::trim_by) says: animate `end` from 0 to 1 to draw it
/// on. The fill covers the drawn part, each open subpath closed by a
/// straight line back to its start. The geometry
/// is shared, so cloning a path or replacing it with the same `Arc` is
/// cheap, and the painter reuses its trimmed copy until either changes.
/// Scale also scales its stroke and tips.
///
/// Its [`Tip`]s sit on the drawn part's ends, facing along the curve, so
/// they follow `start` and `end` as the path is drawn on.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// The curve.
    pub geometry: Arc<BezPath>,
    /// Where the drawn part starts, 0 to 1.
    pub start: f64,
    /// Where the drawn part ends, 0 to 1.
    pub end: f64,
    /// How `start` and `end` measure progress along the path.
    pub trim_by: Trim,
    /// Fill colour; transparent, so not filled, by default.
    pub fill: Color,
    /// Stroke colour.
    pub stroke_color: Color,
    /// Stroke width in canvas units.
    pub stroke_width: f64,
    /// How open ends are drawn.
    pub line_cap: Cap,
    /// How corners are drawn.
    pub line_join: Join,
    /// The shape drawn at the drawn part's start, pointing back past it.
    /// Boxed, since most paths have none.
    pub start_tip: Option<Box<Tip>>,
    /// The shape drawn at the drawn part's end, pointing on past it.
    pub end_tip: Option<Box<Tip>>,
}

impl Path {
    /// A white, unfilled path along `geometry`, drawn whole.
    #[must_use]
    pub fn new(geometry: impl Into<Arc<BezPath>>) -> Self {
        Self {
            geometry: geometry.into(),
            start: 0.0,
            end: 1.0,
            trim_by: Trim::Segments,
            fill: Color::TRANSPARENT,
            stroke_color: Color::WHITE,
            stroke_width: 1.0,
            line_cap: Cap::Round,
            line_join: Join::Round,
            start_tip: None,
            end_tip: None,
        }
    }

    /// With fill colour `fill`.
    #[must_use]
    pub fn fill(self, fill: Color) -> Self {
        Self { fill, ..self }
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

/// How a [`Path`]'s `start` and `end` measure progress along it, from 0
/// at its start to 1 at its end.
///
/// Libraries differ here: MotionGfx and Manim give each segment an equal
/// share, Motion Canvas and SVG measure distance along the curve, and
/// chart libraries reveal along x. Each suits different paths, so a path
/// chooses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Trim {
    /// Each segment is an equal share, however long. The default: it
    /// matches MotionGfx's `Trace` frame for frame, and it is the
    /// cheapest. The drawn end moves steadily only if the segments are
    /// of equal length.
    #[default]
    Segments,
    /// Distance along the curve, so the drawn end moves at a steady
    /// speed however the path is divided.
    Length,
    /// Horizontal position: the drawn part ends where the path first
    /// reaches that fraction of the way from its start's x to its end's,
    /// so the end of a plot or time series keeps pace with its x. A path
    /// that doubles back is drawn up to where it first gets there. One
    /// that ends at its start's x has no horizontal progress, and is
    /// measured by [`Length`](Self::Length) instead.
    X,
}

super::stored_in!(Path, paths);
