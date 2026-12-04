//! [`Camera`]: a view onto the world, placed like any other object.

use kurbo::Affine;

use super::{Draws, Kind, Kinds, sealed::Stored};
use crate::Transform;

/// A view onto the world: a node that draws nothing, whose transform is
/// where the view looks. Its position is the point at the centre of the
/// view, its rotation turns the view (the world turns the other way), and
/// its scale is how much the view shows: 2 shows twice as much, zoomed
/// out. Interpolating scale rather than magnification keeps zooms even.
///
/// A world can hold several cameras; painting looks through the
/// [active](crate::World::set_camera) one, which is the first added
/// until another is chosen. As a node, a camera can be a child: it then
/// moves, turns and scales with its parent, and its own children (a
/// caption that stays on screen) with it.
///
/// ```
/// use scenery_2d::{Camera, Circle, World};
///
/// let mut world = World::new();
/// let ship = world.add(Circle::new(5.0).position((100.0, 0.0)));
/// let wide = world.add(Camera.scale(2.0));
/// let onboard = world.add_to(ship, Camera);
/// assert_eq!(world.camera(), Some(wide));
/// world.set_camera(onboard);
/// assert_eq!(world.camera(), Some(onboard));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Camera;

impl Stored for Camera {
    fn store(_: &mut Kinds, _: u32, _: Self) -> Draws {
        Draws::Camera
    }
    fn get(_: &Kinds, draws: Draws) -> Option<&Self> {
        (draws == Draws::Camera).then_some(&Camera)
    }
    fn get_mut(_: &mut Kinds, _: Draws) -> Option<&mut Self> {
        // A camera has no data beyond its transform.
        None
    }
}
impl Kind for Camera {}
crate::insert::placement!(Camera);

/// From world coordinates to a camera's view: the inverse of its world
/// transform, `parent` (its parent's world transform) included if it has
/// one.
///
/// # Panics
///
/// If `local`'s scale isn't finite and positive, its position or rotation
/// isn't finite, or `parent` can't be inverted.
#[track_caller]
pub(crate) fn view_transform(
    local: &Transform,
    parent: Option<&Affine>,
) -> Affine {
    assert!(
        local.scale.is_finite() && local.scale > 0.0,
        "camera scale must be finite and greater than zero"
    );
    assert!(
        local.position.x.is_finite()
            && local.position.y.is_finite()
            && local.rotation.is_finite(),
        "camera position and rotation must be finite"
    );
    // The inverse of `local.affine()`, written out so a top-level camera's
    // view is exact. World transforms are y-down.
    let view = Affine::scale(local.scale.recip())
        * Affine::rotate(local.rotation)
        * Affine::translate((-local.position.x, local.position.y));
    match parent {
        Some(parent) => {
            assert!(
                parent.determinant() != 0.0,
                "a camera's parent must not be scaled to zero"
            );
            view * parent.inverse()
        }
        None => view,
    }
}
