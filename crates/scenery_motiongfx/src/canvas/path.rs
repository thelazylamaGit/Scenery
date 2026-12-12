//! [`Path`]: stroked and filled curves and polylines that can be drawn on
//! gradually.
use super::{
    BezPath, Handle, Model2d, Node2d, Object, Point, Size, Spawn,
    Tip, Trim, Vec2,
};
use crate::{Input, Scene};
use std::sync::Arc;

type PathKind = scenery_2d::Path;

/// A curve or polyline, stroked, filled or both; unfilled by default.
/// Animate `end` from 0 to 1 to draw it on;
/// [`trim_by`](Object::trim_by) chooses how that is measured. The fill
/// covers the drawn part, each open subpath closed by a straight line
/// back to its start.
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

impl<M: Model2d> Object<Path, M> {
    /// Draw `tip` at the drawn part's start, in the path's stroke colour,
    /// pointing back along the curve; the stroke stops where the tip
    /// begins. It follows the start as the path is drawn on.
    pub fn start_tip(mut self, tip: Tip) -> Self {
        self.state_mut().kind.start_tip = Some(Box::new(tip));
        self
    }
    /// Draw `tip` at the drawn part's end; see
    /// [`start_tip`](Self::start_tip).
    pub fn end_tip(mut self, tip: Tip) -> Self {
        self.state_mut().kind.end_tip = Some(Box::new(tip));
        self
    }
}

fn quadratic(start: Point, control: Point, end: Point) -> BezPath {
    let mut geometry = BezPath::new();
    geometry.move_to(start);
    geometry.quad_to(control, end);
    geometry
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
super::fields::object!(Path, PathKind [fill, gradient, stroke, stroke_options];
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
    set geometry: Arc<BezPath> => discrete(geometry);
);
