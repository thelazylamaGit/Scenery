//! [`Clip`] and [`ClipPath`]: the areas a node and everything under it
//! are drawn within.

use std::sync::Arc;

use kurbo::{BezPath, Rect, RoundedRectRadii};
use scenery_render::{Mask, RoundedBox};

/// Limits what a node and everything under it draw to a rectangle, with
/// round corners where its radii aren't zero, in the node's own space: y
/// up, with its position at the origin. It moves, turns and scales with the
/// node. Nested clips intersect. Set one with
/// [`World::set_clip`](crate::World::set_clip).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip {
    /// The area drawn, in the node's own space.
    pub rect: Rect,
    /// The corners' radii, named as seen (top is up): one radius, or four
    /// in CSS's order (top left, top right, bottom right, bottom left),
    /// fitted to the rectangle as CSS fits them (see [`RoundedBox`]).
    pub radii: RoundedRectRadii,
}

impl Clip {
    /// Draws only within `rect`, in the node's own space.
    #[must_use]
    pub fn new(rect: impl Into<Rect>) -> Self {
        Self {
            rect: rect.into(),
            radii: RoundedRectRadii::from_single_radius(0.0),
        }
    }

    /// This clip with corners of `radii`: one radius, or four in CSS's
    /// order.
    #[must_use]
    pub fn with_radius(
        self,
        radii: impl Into<RoundedRectRadii>,
    ) -> Self {
        Self {
            radii: radii.into(),
            ..self
        }
    }

    /// The box in the y-down space the node's world transform maps from,
    /// for painting. The radii are named as seen, so flipping the
    /// rectangle keeps each on its corner.
    pub(crate) fn y_down(&self) -> RoundedBox {
        let Rect { x0, y0, x1, y1 } = self.rect;
        RoundedBox::new(Rect::new(x0, -y1, x1, -y0), self.radii)
    }
}

/// Limits what a node and everything under it draw to the inside of a
/// path (by the non-zero rule) in the node's own space: y up, with its
/// position at the origin. It moves, turns and scales with the node, and
/// intersects with the node's [`Clip`] and any clip around it. Set one
/// with [`World::set_clip_path`](crate::World::set_clip_path).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipPath {
    /// The outline drawn within, in the node's own space.
    pub path: Arc<BezPath>,
}

impl ClipPath {
    /// Draws only inside `path`, in the node's own space.
    #[must_use]
    pub fn new(path: impl Into<Arc<BezPath>>) -> Self {
        Self { path: path.into() }
    }
}

/// A node's clip or mask as painting pushes it.
#[derive(Clone, Debug)]
pub(crate) enum Area {
    /// In the y-down space the node's world transform maps from.
    RoundedBox(RoundedBox),
    /// In the node's own y-up space.
    Path(Arc<BezPath>),
    /// In the y-down space the node's world transform maps from.
    Mask(Mask),
}

/// `mask`, given in a node's own y-up space, in the y-down space the
/// node's world transform maps from, for painting. Its radii are named as
/// seen, so they stay with their corners.
pub(crate) fn mask_y_down(mask: &Mask) -> Mask {
    let Rect { x0, y0, x1, y1 } = mask.rect;
    Mask {
        rect: Rect::new(x0, -y1, x1, -y0),
        ..*mask
    }
}
