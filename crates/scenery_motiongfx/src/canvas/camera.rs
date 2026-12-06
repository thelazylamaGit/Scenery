//! [`Camera`]: a view onto the scene, placed and animated like any object.
use super::{Model2d, Node2d, Object, Spawn};

type CameraKind = scenery_2d::Camera;

/// A view onto the scene: an object that draws nothing, whose transform
/// is where the view looks. Its position is the point at the centre of
/// the view, its rotation turns the view (the scene turns the other way),
/// and its scale is how much it shows: 2 shows twice as much, zoomed out.
/// In the world it is a [`scenery_2d::Camera`].
///
/// The scene is seen through the first camera added; without one it is
/// shown unmoved. Animate a camera's handle like any object's
/// (`camera.scale().to(2.0)`), or add it under an object to ride along,
/// turning and scaling with it.
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::prelude::*;
///
/// let mut scene = Scene::new();
/// let ship = scene.add(Circle::new(10.0));
/// let camera = scene.add_to(ship, Camera::new().scale(2.0));
/// let mut compiled = scene.compile([all([
///     ship.position_x().to(100.0).over(s(1)),
///     camera.scale().to(1.0).over(s(1)),
/// ])]);
/// compiled.sample(s(1));
/// assert_eq!(compiled.model().camera(), Some(camera.id()));
/// assert_eq!(compiled[camera.scale()], 1.0);
/// ```
#[derive(Debug)]
pub enum Camera {}

impl Node2d for Camera {
    type Kind = CameraKind;
}

impl Camera {
    /// A camera at the origin, unscaled and unrotated.
    pub fn new<M: Model2d>() -> Object<Self, M> {
        Spawn::<Self>::object(scenery_2d::Camera)
    }
}

// No fields of its own: a camera's transform is every node's.
super::fields::object!(Camera, CameraKind;);
