//! [`Circle`]: filled circles and, with a transparent fill, rings.
use super::{
    Color, Fillable, Model2d, Node2d, Object, Spawn, Strokable,
};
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

super::object::stroke!(Circle);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Circle, CircleKind;
    set radius: f64 => new(radius);
    set fill: Color => new(fill) shared;
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
);

impl Fillable for Circle {
    type Fill = fields::fill::Marker;
}
impl Strokable for Circle {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
