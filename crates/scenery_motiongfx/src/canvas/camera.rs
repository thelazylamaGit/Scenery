//! [`Camera`]: the scene's view, which can pan, zoom, turn and follow.
use super::{Handle, Model2d, NodeId, Object, Object2d, Point};
use crate::{Animation, Input, Scene, Target, World, WorldObject};
use scenery_2d::Insert;

type CameraKind = scenery_2d::Camera;

/// The scene's view. Every scene has one; add a `Camera` to set its
/// starting state and get a handle to animate it. The last one added wins.
/// In the world it is a [`scenery_2d::Camera`].
pub enum Camera {}

/// Identifies the scene's camera.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct CameraId;

impl Object2d for Camera {
    type Id = CameraId;
    type State = CameraKind;
    type Builder = CameraKind;
}

impl Camera {
    /// A camera at the origin, unscaled and unrotated.
    pub fn new<M: Model2d>() -> Object<Self, M> {
        Object::unique::<CameraId>(CameraKind::default())
    }
}

/// # Panics
///
/// If given a parent: the camera is not part of the hierarchy, so
/// `add_child` cannot take it.
impl<M: Model2d> Insert<Scene<M>> for CameraKind {
    type Output = Handle<Camera>;
    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Handle<Camera> {
        assert!(
            parent.is_none(),
            "the camera cannot be a child of {parent:?}; add it with `scene.add`, and use `Camera::relative_to` to follow an object"
        );
        *scene.model_mut().canvas_mut().camera_mut() = self;
        Handle::new(CameraId)
    }
}

impl<M: Model2d> WorldObject<CameraId, M> for CameraKind {
    fn get(world: &World<M>, _: CameraId) -> Option<&Self> {
        Some(world.model().canvas().camera())
    }
    fn get_mut(
        world: &mut World<M>,
        _: CameraId,
    ) -> Option<&mut Self> {
        Some(world.model_mut().canvas_mut().camera_mut())
    }
}

/// The camera's animatable fields.
pub mod fields {
    use super::{CameraKind, Point};
    crate::canvas::node::markers!(CameraKind;
        position: Point => new(CameraKind.position);
        position_x: f64 => new(CameraKind.position.x);
        position_y: f64 => new(CameraKind.position.y);
        scale: f64 => new(CameraKind.scale);
        rotation: f64 => new(CameraKind.rotation);
    );
}

impl<M: Model2d> Object<Camera, M> {
    /// Set the point at the centre of the view, in canvas units (y up),
    /// relative to the followed object if any: fixed, or a source to
    /// follow.
    pub fn position(self, value: impl Into<Input<M, Point>>) -> Self {
        self.property(
            value,
            motiongfx::path!(CameraKind.position),
            |handle| handle.position().into(),
        )
    }
    /// Set how much of the canvas the view shows: 2 shows twice as much
    /// (zoomed out). Fixed, or a source to follow.
    pub fn scale(self, value: impl Into<Input<M, f64>>) -> Self {
        self.property(
            value,
            motiongfx::path!(CameraKind.scale),
            |handle| handle.scale().into(),
        )
    }
    /// Set the view's rotation in radians, counterclockwise; the scene
    /// turns the other way. Fixed, or a source to follow.
    pub fn rotation(self, value: impl Into<Input<M, f64>>) -> Self {
        self.property(
            value,
            motiongfx::path!(CameraKind.rotation),
            |handle| handle.rotation().into(),
        )
    }
    /// Follow an object already in the scene: `position` becomes an offset
    /// from its position. The camera follows its position only, not its
    /// rotation or scale.
    pub fn relative_to(mut self, target: impl Into<NodeId>) -> Self {
        self.state_mut().target = Some(target.into());
        self
    }
}

/// A field of the camera.
type CameraField<V, F> = Target<CameraId, CameraKind, V, F>;

impl Handle<Camera> {
    /// The point at the centre of the view, in canvas units (y up).
    pub fn position(
        self,
    ) -> CameraField<Point, fields::position::Marker> {
        Target::new(self.id)
    }
    /// The centre's x.
    pub fn position_x(
        self,
    ) -> CameraField<f64, fields::position_x::Marker> {
        Target::new(self.id)
    }
    /// The centre's y (up is positive).
    pub fn position_y(
        self,
    ) -> CameraField<f64, fields::position_y::Marker> {
        Target::new(self.id)
    }
    /// How much of the canvas the view shows; 2 is zoomed out.
    pub fn scale(self) -> CameraField<f64, fields::scale::Marker> {
        Target::new(self.id)
    }
    /// The view's rotation in radians, counterclockwise.
    pub fn rotation(
        self,
    ) -> CameraField<f64, fields::rotation::Marker> {
        Target::new(self.id)
    }
    /// Pan by `(x, y)` from wherever the view is when this starts.
    #[track_caller]
    pub fn shift<M: Model2d>(self, x: f64, y: f64) -> Animation<M> {
        self.position().offset((x, y))
    }
    /// Scale the view by `factor` relative to its current scale.
    #[track_caller]
    pub fn scale_by<M: Model2d>(self, factor: f64) -> Animation<M> {
        self.scale().multiply(factor)
    }
    /// Turn the view by `angle` radians, counterclockwise.
    #[track_caller]
    pub fn rotate<M: Model2d>(self, angle: f64) -> Animation<M> {
        self.rotation().offset(angle)
    }
}
