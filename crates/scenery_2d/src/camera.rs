//! [`Camera`]: the part of the canvas a view shows.

use kurbo::{Affine, Point};

use crate::NodeId;

/// Where the view looks: it can pan, zoom, turn and follow an object.
/// Painting centres the view on `position`, offset from `target`'s
/// position if it has one, so following moves with the target but never
/// turns or scales with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The point at the centre of the view, in canvas units (y up),
    /// relative to `target` if set.
    pub position: Point,
    /// How much of the canvas the view shows: 2 shows twice as much (zoomed
    /// out). Interpolating this rather than magnification keeps zooms
    /// even.
    pub scale: f64,
    /// Turn of the view, in radians.
    pub rotation: f64,
    /// The object to follow, if any.
    pub target: Option<NodeId>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Point::ZERO,
            scale: 1.0,
            rotation: 0.0,
            target: None,
        }
    }
}

impl Camera {
    /// From canvas coordinates to the view's, given the target's world
    /// transform (identity when there is none or it was removed).
    ///
    /// # Panics
    ///
    /// If `scale` isn't finite and positive, or `position` or `rotation`
    /// isn't finite.
    #[track_caller]
    pub(crate) fn view_transform(&self, target: Affine) -> Affine {
        assert!(
            self.scale.is_finite() && self.scale > 0.0,
            "camera scale must be finite and greater than zero"
        );
        assert!(
            self.position.x.is_finite()
                && self.position.y.is_finite()
                && self.rotation.is_finite(),
            "camera position and rotation must be finite"
        );
        // World transforms are y-down; only the target's origin is used, so
        // following never inherits its scale or rotation.
        let target = target * Point::ZERO;
        let center = target + (self.position.x, -self.position.y);
        Affine::scale(self.scale.recip())
            * Affine::rotate(self.rotation)
            * Affine::translate((-center.x, -center.y))
    }
}
