//! [`Triangle`]: a filled arrowhead, optionally with rounded corners.
use super::{Model2d, Node2d, Object, Spawn};

type TriangleKind = scenery_2d::Triangle;

/// A filled arrowhead facing +x, with its apex at its position. Create one
/// with [`Triangle::new`]. In the world it is a [`scenery_2d::Triangle`];
/// a line's tips are [`LineTip`](super::LineTip)s instead.
#[derive(Debug)]
pub enum Triangle {}

impl Node2d for Triangle {
    type Kind = TriangleKind;
}

impl Triangle {
    /// A white triangle 24 units long with a 60° opening; set other fields
    /// with the builder methods.
    pub fn new<M: Model2d>() -> Object<Self, M> {
        Spawn::<Self>::object(TriangleKind::default())
    }
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Triangle, TriangleKind [fill, gradient, stroke, stroke_options];
    set size: f64 => new(size);
    set angle: f64 => new(angle);
    set radius: f64 => new(radius);
);
