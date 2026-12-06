//! [`Clip`]: the rectangle a node and everything under it are drawn within.

use kurbo::Rect;

/// Limits what a node and everything under it draw to a rectangle in the
/// node's own space: y up, with its position at the origin. It moves,
/// turns and scales with the node. Nested clips intersect. Set one with
/// [`World::set_clip`](crate::World::set_clip).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    /// The area drawn, in the node's own space.
    pub rect: Rect,
}

impl Clip {
    /// Draws only within `rect`, in the node's own space.
    #[must_use]
    pub fn new(rect: impl Into<Rect>) -> Self {
        Self { rect: rect.into() }
    }

    /// The rectangle in the y-down space the node's world transform maps
    /// from, for painting.
    pub(crate) fn y_down(&self) -> Rect {
        let Rect { x0, y0, x1, y1 } = self.rect;
        Rect::new(x0, -y1, x1, -y0)
    }
}
