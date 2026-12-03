//! [`Camera`]: the scene's view, which can pan, zoom, turn and follow.

use crate::Handle;
use crate::{Canvas, Parent, Point};
use kurbo::Affine;

/// The scene's view. Every scene has one; add a `Camera` to set its
/// starting state and get a handle to animate it. The last one added wins.
#[derive(Clone)]
pub struct Camera {
    /// Point at the centre of the view, in canvas units (y up).
    pub position: Point,
    /// Size of the view frame: 0.5 shows half the width and height, so objects look twice as big.
    pub scale: f64,
    /// Rotation of the view in radians, counterclockwise; the scene turns the other way.
    pub rotation: f64,
    target: Option<Parent>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Point::ZERO,
            scale: 1.0,
            rotation: 0.0,
            target: None,
        }
    }
}

impl Camera {
    /// A camera at the origin, unscaled and unrotated.
    pub fn new<M: crate::Model2d>() -> crate::Object<Self, M> {
        crate::Object::unique::<CameraId>(Self::default())
    }
}

impl<M: crate::Model2d> crate::Object<Camera, M> {
    /// Follow a rectangle or circle already in the scene: `position`
    /// becomes an offset from it. The camera follows its position only, not
    /// its rotation or scale.
    pub fn relative_to(mut self, target: impl Into<Parent>) -> Self {
        self.state_mut().target = Some(target.into());
        self
    }
}

impl Camera {
    fn view_transform(&self, graphics: &Canvas) -> Affine {
        assert!(
            self.scale.is_finite() && self.scale > 0.0,
            "camera scale must be finite and greater than zero"
        );
        assert!(
            self.position.x.is_finite()
                && self.position.y.is_finite()
                && self.rotation.is_finite(),
            "camera position and rotation must be finite"
        );
        // Parent transforms operate in Vello's y-down coordinates. Extract
        // only their origin so following never inherits scale or rotation.
        let target =
            graphics.parent_transform(self.target) * Point::ZERO;
        let center = target + (self.position.x, -self.position.y);
        // Interpolate view size, then invert it to obtain magnification.
        // Interpolating magnification itself gives a different camera path.
        Affine::scale(self.scale.recip())
            * Affine::rotate(self.rotation)
            * Affine::translate((-center.x, -center.y))
    }
}

/// Identifies the scene's camera.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct CameraId;

pub(crate) fn camera_handle() -> Handle<Camera> {
    Handle::new(CameraId)
}
impl<M: crate::Model2d> crate::SceneObject<M> for Camera {
    type Handle = Handle<Camera>;
    fn insert_into(
        self,
        scene: &mut scenery_motiongfx::Scene<M>,
    ) -> Handle<Camera> {
        scene.model_mut().canvas_mut().camera = self;
        camera_handle()
    }
}

impl Canvas {
    /// The transform from canvas to view coordinates for the camera as last
    /// sampled, including any object it follows.
    pub fn camera_transform(&self) -> Affine {
        self.camera.view_transform(self)
    }
}

impl<M: crate::Model2d> scenery_motiongfx::WorldObject<CameraId, M>
    for Camera
{
    fn get(world: &crate::World<M>, _: CameraId) -> Option<&Self> {
        Some(&world.model().canvas().camera)
    }
    fn get_mut(
        world: &mut crate::World<M>,
        _: CameraId,
    ) -> Option<&mut Self> {
        Some(&mut world.model_mut().canvas_mut().camera)
    }
}

// Animatable fields: `new` ones interpolate, `discrete` ones jump.
crate::properties::object!(Camera, CameraId;
set position: Point => new(Camera.position) shared;
set scale: f64 => new(Camera.scale) shared;
set rotation: f64 => new(Camera.rotation) shared;
get position_x: f64 => new(Camera.position.x) shared;
get position_y: f64 => new(Camera.position.y) shared;
);
crate::capability::capabilities!(Camera; Transformable);
