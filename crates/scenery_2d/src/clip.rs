//! [`Clip`] and [`ClipPath`]: the areas a node and everything under it
//! are drawn within.

use std::sync::Arc;

use kurbo::{BezPath, Rect, RoundedRect};
use scenery_render::Mask;

/// Limits what a node and everything under it draw to a rectangle, with
/// round corners if `radius` isn't zero, in the node's own space: y up,
/// with its position at the origin. It moves, turns and scales with the
/// node. Nested clips intersect. Set one with
/// [`World::set_clip`](crate::World::set_clip).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clip {
    /// The area drawn, in the node's own space.
    pub rect: Rect,
    /// The corners' radius, limited to half the shorter side.
    pub radius: f64,
}

impl Clip {
    /// Draws only within `rect`, in the node's own space.
    #[must_use]
    pub fn new(rect: impl Into<Rect>) -> Self {
        Self {
            rect: rect.into(),
            radius: 0.0,
        }
    }

    /// This clip with corners of `radius`.
    #[must_use]
    pub fn with_radius(self, radius: f64) -> Self {
        Self { radius, ..self }
    }

    /// The rounded rectangle in the y-down space the node's world
    /// transform maps from, for painting.
    pub(crate) fn y_down(&self) -> RoundedRect {
        let Rect { x0, y0, x1, y1 } = self.rect;
        Rect::new(x0, -y1, x1, -y0).to_rounded_rect(self.radius)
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
    RoundedRect(RoundedRect),
    /// In the node's own y-up space.
    Path(Arc<BezPath>),
    /// In the y-down space the node's world transform maps from.
    Mask(Mask),
}

/// `mask`, given in a node's own y-up space, in the y-down space the
/// node's world transform maps from, for painting.
pub(crate) fn mask_y_down(mask: &Mask) -> Mask {
    let Rect { x0, y0, x1, y1 } = mask.rect;
    Mask {
        rect: Rect::new(x0, -y1, x1, -y0),
        ..*mask
    }
}
