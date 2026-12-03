//! [`Transform`]: where an object sits relative to its parent.

use kurbo::{Affine, Point};

/// An object's position, uniform scale and rotation relative to its
/// parent (or the canvas, for objects without one). The canvas's y points
/// up; renderers' y points down, which [`affine`](Self::affine) accounts
/// for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Position in canvas units (y up). What it marks, such as a centre or
    /// an anchor, depends on the object.
    pub position: Point,
    /// Uniform scale; 1 is normal size.
    pub scale: f64,
    /// Rotation in radians, counterclockwise.
    pub rotation: f64,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Transform {
    /// At the origin, unscaled and unrotated.
    pub const IDENTITY: Self = Self {
        position: Point::ZERO,
        scale: 1.0,
        rotation: 0.0,
    };

    /// At `position`, unscaled and unrotated.
    #[must_use]
    pub fn at(position: impl Into<Point>) -> Self {
        Self {
            position: position.into(),
            ..Self::IDENTITY
        }
    }

    /// Translate, rotate, then scale, with y flipped for renderers whose y
    /// points down.
    #[must_use]
    #[inline]
    pub fn affine(&self) -> Affine {
        self.without_scale() * Affine::scale(self.scale)
    }

    /// [`affine`](Self::affine) without the scale, for objects that apply
    /// scale to their geometry so their strokes keep their width.
    #[must_use]
    #[inline]
    pub fn without_scale(&self) -> Affine {
        Affine::translate((self.position.x, -self.position.y))
            * Affine::rotate(-self.rotation)
    }
}
