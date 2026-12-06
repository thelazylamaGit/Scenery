//! [`Chevron`]: an open arrowhead, drawn as a stroke.
use super::{Model2d, Node2d, Object, Spawn};

type ChevronKind = scenery_2d::Chevron;

/// An open arrowhead facing +x, with its apex at its position. Create one
/// with [`Chevron::new`]. In the world it is a [`scenery_2d::Chevron`].
#[derive(Debug)]
pub enum Chevron {}

impl Node2d for Chevron {
    type Kind = ChevronKind;
}

impl Chevron {
    /// A white chevron 24 units long with a 60° opening and a 2-unit
    /// stroke; set other fields with the builder methods.
    pub fn new<M: Model2d>() -> Object<Self, M> {
        Spawn::<Self>::object(ChevronKind::default())
    }
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Chevron, ChevronKind [stroke, stroke_options];
    set size: f64 => new(size);
    set angle: f64 => new(angle);
);
