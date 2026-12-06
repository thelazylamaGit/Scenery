//! [`Group`]: a node that draws nothing, to move several objects as one.
use super::{Handle, Model2d, Node2d, Object, Rect, Spawn};
use crate::{Input, Scene, Target, World, WorldObject};
use scenery_2d::{Clip, NodeId};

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

impl<M: Model2d> Object<Group, M> {
    /// Draw the group's children only within `rect`, in the group's own
    /// space (y up, its position at the origin): fixed, or a source to
    /// follow. The clip moves, turns and scales with the group; clips
    /// inside it intersect with it. Animate it with
    /// [`clip`](Handle::clip), for a plot area or a wipe.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let plot = scene.add(Group::new().clip(Rect::new(0.0, 0.0, 0.0, 100.0)));
    /// let mut compiled = scene.compile([plot
    ///     .clip()
    ///     .to(Rect::new(0.0, 0.0, 200.0, 100.0))
    ///     .over(s(1))]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[plot.clip()].width(), 200.0);
    /// ```
    pub fn clip(mut self, rect: impl Into<Input<M, Rect>>) -> Self {
        let rect = rect.into();
        let field = motiongfx::path!(Clip.rect).field.untyped();
        self.on_insert(field, move |scene: &mut Scene<M>, group| {
            let fixed =
                rect.as_fixed().copied().unwrap_or(Rect::ZERO);
            scene
                .model_mut()
                .canvas_mut()
                .set_clip(group.id, Some(Clip::new(fixed)));
            if rect.as_fixed().is_none() {
                scene.bind(
                    group.clip(),
                    rect.clone(),
                    std::convert::identity,
                );
            }
        });
        self
    }
}

impl Handle<Group> {
    /// The clip rectangle, in the group's own space. Only a group built
    /// with [`clip`](Object::clip) has one to animate.
    pub fn clip(
        self,
    ) -> Target<NodeId, Clip, Rect, fields::clip::Marker> {
        Target::new(self.id.into())
    }
}

/// A node's clip, which only some nodes have.
impl<M: Model2d> WorldObject<NodeId, M> for Clip {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().clip(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().clip_mut(id)
    }
}

/// The animatable fields of [`Group`]s beyond every node's: a group's
/// kind holds no data, and its clip is stored apart.
pub mod fields {
    use super::{Clip, Rect};
    crate::canvas::node::markers!(Clip; clip: Rect => new(Clip.rect););
}
