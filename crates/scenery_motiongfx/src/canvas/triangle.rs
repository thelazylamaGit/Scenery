//! [`Triangle`]: a filled arrowhead, optionally with rounded corners.
use super::{
    Cap, Color, Fillable, Join, Model2d, Node2d, Object, Spawn,
    Strokable,
};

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

super::object::stroke!(Triangle);
super::object::stroke_options!(Triangle);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Triangle, TriangleKind;
    set size: f64 => new(size);
    set angle: f64 => new(angle);
    set radius: f64 => new(radius);
    set fill: Color => new(fill) shared;
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
    get line_cap: Cap => discrete(line_cap);
    get line_join: Join => discrete(line_join);
);

impl Fillable for Triangle {
    type Fill = fields::fill::Marker;
}
impl Strokable for Triangle {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
