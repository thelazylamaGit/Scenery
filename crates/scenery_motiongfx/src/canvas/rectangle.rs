//! [`Rectangle`]: rectangles, optionally with rounded corners.
use super::{
    Cap, Color, Fillable, Join, Model2d, Node2d, Object, Size, Spawn,
    Strokable, Vec2,
};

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

super::object::stroke!(Rectangle);
super::object::stroke_options!(Rectangle);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Rectangle, RectangleKind;
    set size: Size => new(size);
    get width: f64 => new(size.width);
    get height: f64 => new(size.height);
    /// Set the anchor: the point of the rectangle its position marks and
    /// it turns and scales about, as a fraction of its half-size, such as
    /// [`anchor::BOTTOM`](super::anchor::BOTTOM); or a signal, computed
    /// value or property for it to follow. Children hang off this point.
    set anchor: Vec2 => new(anchor);
    set fill: Color => new(fill) shared;
    set radius: f64 => new(radius);
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
    get line_cap: Cap => discrete(line_cap);
    get line_join: Join => discrete(line_join);
);

impl Fillable for Rectangle {
    type Fill = fields::fill::Marker;
}
impl Strokable for Rectangle {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
