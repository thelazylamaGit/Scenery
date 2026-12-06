//! [`Group`]: a node that draws nothing, to move several objects as one.
use super::{Model2d, Node2d, Object, Spawn};

type GroupKind = scenery_2d::Group;

/// A node that draws nothing itself: its children move, turn, scale and
/// fade with it. Add objects under it with `scene.add_to(group, [..])`, then animate the group to animate them together. In the world
/// it is a [`scenery_2d::Group`].
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::prelude::*;
///
/// let mut scene = Scene::new();
/// let row = scene.add(Group::new().position((0.0, 100.0)));
/// let [left, right] = scene.add_to(row, [
///     Circle::new(10.0).position((-20.0, 0.0)),
///     Circle::new(10.0).position((20.0, 0.0)),
/// ]);
/// let mut compiled = scene.compile([row.opacity().to(0.0).over(s(1))]);
/// compiled.sample(s(1));
/// assert_eq!(compiled[row.opacity()], 0.0);
/// assert_eq!(compiled[left.position()], Point::new(-20.0, 0.0));
/// # let _ = right;
/// ```
#[derive(Debug)]
pub enum Group {}

impl Node2d for Group {
    type Kind = GroupKind;
}

impl Group {
    /// An empty group at the origin, unscaled, unrotated and opaque.
    pub fn new<M: Model2d>() -> Object<Self, M> {
        Spawn::<Self>::object(scenery_2d::Group)
    }
}

// No fields of its own: a group's transform and opacity are every node's.
super::fields::object!(Group, GroupKind;);
