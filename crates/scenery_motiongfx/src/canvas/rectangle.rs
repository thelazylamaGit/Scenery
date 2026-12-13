//! [`Rectangle`]: rectangles, optionally with rounded corners.
use super::{Model2d, Node2d, Object, Size, Spawn, Vec2};

type RectangleKind = scenery_2d::Rectangle;

/// A rectangle placed by its anchor, its centre unless set otherwise.
/// Create one with [`Rectangle::new`]. Scale changes its size but not its
/// stroke width. In the world it is a [`scenery_2d::Rectangle`].
#[derive(Debug)]
pub enum Rectangle {}

impl Node2d for Rectangle {
    type Kind = RectangleKind;
}

impl Rectangle {
    /// A white `width` by `height` rectangle; set other fields with the
    /// builder methods, then pass it to `scene.add`.
    pub fn new<M: Model2d>(
        width: f64,
        height: f64,
    ) -> Object<Self, M> {
        Spawn::<Self>::object(RectangleKind::new(width, height))
    }

    /// A white rectangle from a `(width, height)` tuple, `Vec2` or `Size`.
    pub fn from_size<M: Model2d>(
        size: impl Into<(f64, f64)>,
    ) -> Object<Self, M> {
        let (width, height) = size.into();
        Self::new(width, height)
    }
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Rectangle, RectangleKind [fill, gradient, shadow, stroke, stroke_options];
    set size: Size => new(size);
    get width: f64 => new(size.width);
    get height: f64 => new(size.height);
    /// Set the anchor: the point of the rectangle its position marks and
    /// it turns and scales about, as a fraction of its half-size, such as
    /// [`anchor::BOTTOM`](super::anchor::BOTTOM); or a signal, computed
    /// value or property for it to follow. Children hang off this point.
    set anchor: Vec2 => new(anchor);
    set radius: f64 => new(radius);
);
