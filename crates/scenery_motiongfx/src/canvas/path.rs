//! [`Path`]: stroked curves and polylines that can be drawn on gradually.
use super::{
    BezPath, Cap, Color, Handle, Join, Model2d, Node2d, Object,
    Point, Size, Spawn, Strokable, Trim, Vec2,
};
use crate::{Input, Scene};
use std::sync::Arc;

type PathKind = scenery_2d::Path;

/// A stroked curve or polyline. Animate `end` from 0 to 1 to draw it on;
/// [`trim_by`](Object::trim_by) chooses how that is measured.
/// In the world it is a [`scenery_2d::Path`].
#[derive(Debug)]
pub enum Path {}

impl Node2d for Path {
    type Kind = PathKind;
}

impl Path {
    /// A polyline through `points`, in canvas units (y up).
    pub fn new<M: Model2d, P: Into<Point>>(
        points: impl IntoIterator<Item = P>,
    ) -> Object<Self, M> {
        let mut geometry = BezPath::new();
        let mut points = points.into_iter();
        if let Some(point) = points.next() {
            geometry.move_to(point.into());
            for point in points {
                geometry.line_to(point.into());
            }
        }
        Self::from_bez_path(geometry)
    }

    /// Grid lines `spacing` apart across `size`, counted from the origin
    /// corner, with a border: one path however many lines, so a dense
    /// grid costs one object. For a grid matching plotted values, see
    /// [`Axes::grid`](super::Axes::grid).
    ///
    /// # Panics
    ///
    /// If `size` or `spacing` isn't finite and positive.
    pub fn grid<M: Model2d>(
        size: impl Into<Size>,
        spacing: impl Into<Vec2>,
    ) -> Object<Self, M> {
        let (size, spacing) = (size.into(), spacing.into());
        super::Axes::new(0.0..size.width, 0.0..size.height, size)
            .ticks(spacing.x, spacing.y)
            .grid()
    }

    /// A path with any geometry built with [`BezPath`].
    pub fn from_bez_path<M: Model2d>(
        geometry: BezPath,
    ) -> Object<Self, M> {
        Spawn::<Self>::object(PathKind::new(geometry))
    }

    /// A quadratic Bézier curve; each point can be fixed or follow a
    /// source.
    pub fn quadratic<M: Model2d>(
        start: impl Into<Input<M, Point>>,
        control: impl Into<Input<M, Point>>,
        end: impl Into<Input<M, Point>>,
    ) -> Object<Self, M> {
        let inputs = (start.into(), control.into(), end.into());
        if let (Some(start), Some(control), Some(end)) = (
            inputs.0.as_fixed(),
            inputs.1.as_fixed(),
            inputs.2.as_fixed(),
        ) {
            return Self::from_bez_path(quadratic(
                *start, *control, *end,
            ));
        }
        let mut object = Self::from_bez_path(BezPath::new());
        object.on_insert(
            motiongfx::path!(Spawn::<Path>.kind.geometry)
                .field
                .untyped(),
            move |scene: &mut Scene<M>, handle: Handle<Path>| {
                let geometry = crate::computed(
                    inputs.clone(),
                    |(start, control, end)| {
                        Arc::new(quadratic(start, control, end))
                    },
                );
                scene.bind(
                    handle.geometry(),
                    geometry,
                    std::convert::identity,
                );
            },
        );
        object
    }
}

fn quadratic(start: Point, control: Point, end: Point) -> BezPath {
    let mut geometry = BezPath::new();
    geometry.move_to(start);
    geometry.quad_to(control, end);
    geometry
}

super::object::stroke!(Path);
super::object::stroke_options!(Path);

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Path, PathKind;
    /// Set where the visible part starts, from 0 (the path's start) to 1
    /// (its end): fixed, or a source to follow.
    set start: f64 => new(start);
    /// Set where the visible part ends, from 0 (the path's start) to 1
    /// (its end, the default): fixed, or a source to follow.
    set end: f64 => new(end);
    /// Set how `start` and `end` measure progress along the path: each
    /// segment an equal share (the default), distance along it, or
    /// horizontal position. [`Axes`](super::Axes) plots and data lines
    /// use [`Trim::X`], so their drawn end keeps pace with x.
    set trim_by: Trim => discrete(trim_by);
    get stroke: Color => new(stroke) shared;
    set stroke_width: f64 => new(stroke_width) shared;
    get line_cap: Cap => discrete(line_cap);
    get line_join: Join => discrete(line_join);
    set geometry: Arc<BezPath> => discrete(geometry);
);

impl Strokable for Path {
    type Stroke = fields::stroke::Marker;
    type StrokeWidth = fields::stroke_width::Marker;
}
