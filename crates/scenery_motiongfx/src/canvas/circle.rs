//! [`Circle`]: filled circles and, with a transparent fill, rings.
use super::{Model2d, Node2d, Object, Spawn};
use crate::Input;

type CircleKind = scenery_2d::Circle;

/// A circle, centred on its position. Create one with [`Circle::new`];
/// for a ring, use a transparent fill and a stroke. Scale also scales the
/// stroke. In the world it is a [`scenery_2d::Circle`].
#[derive(Debug)]
pub enum Circle {}

impl Node2d for Circle {
    type Kind = CircleKind;
}

impl Circle {
    /// A white circle of `radius` (a fixed value or a source to follow).
    pub fn new<M: Model2d>(
        radius: impl Into<Input<M, f64>>,
    ) -> Object<Self, M> {
        Spawn::<Self>::object(CircleKind::new(0.0)).radius(radius)
    }
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Circle, CircleKind [fill, gradient, shadow, stroke];
    set radius: f64 => new(radius);
);
