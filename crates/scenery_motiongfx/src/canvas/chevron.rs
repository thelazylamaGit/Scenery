//! [`Chevron`]: an open arrowhead, drawn as a stroke.
use super::{
    Cap, Color, Join, Model2d, Node2d, Object, Spawn, Strokable,
};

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

super::object::stroke!(Chevron);
super::object::stroke_options!(Chevron);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Chevron, ChevronKind;
    set size: f64 => new(size);
    set angle: f64 => new(angle);
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
    get line_cap: Cap => discrete(line_cap);
    get line_join: Join => discrete(line_join);
);

impl Strokable for Chevron {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
