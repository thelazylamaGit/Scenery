//! [`Triangle`]: a filled arrowhead, optionally with rounded corners.
use super::{Model2d, Node2d, Object, Spawn};

type TriangleKind = scenery_2d::Triangle;

/// A filled arrowhead facing +x, with its apex at its position. Create one
/// with [`Triangle::new`]. In the world it is a [`scenery_2d::Triangle`];
/// a line's tips are [`Tip`](super::Tip)s instead.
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

super::fields::properties!(Triangle {
    impl Fillable;
    impl GradientFillable;
    impl Strokable;
    impl LineJoins;

    size: f64,
    angle: f64,
    radius: f64,
});
