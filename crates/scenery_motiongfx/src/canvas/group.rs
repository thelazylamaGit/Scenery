//! [`Group`]: a node that draws nothing, to move several objects as one.
use std::sync::Arc;

use motiongfx::field_path::field::UntypedField;
use motiongfx::prelude::{SubjectSource, ThreadSafe};

use super::{BezPath, Handle, Model2d, Node2d, Object, Rect, Spawn};
use crate::{Field, Input, Scene, Target, World, WorldObject};
use scenery_2d::{Clip, ClipPath, NodeId};

/// The 2D world a scene's model holds.
type Canvas = scenery_2d::World;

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
    pub fn clip(self, rect: impl Into<Input<M, Rect>>) -> Self {
        self.clip_part(
            rect.into(),
            motiongfx::path!(Clip.rect).field.untyped(),
            |canvas, id, rect| clip_of(canvas, id).rect = rect,
            Handle::clip,
        )
    }

    /// Round the corners of the group's [`clip`](Self::clip) to `radius`:
    /// fixed, or a source to follow. Animate it with
    /// [`clip_radius`](Handle::clip_radius).
    ///
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let card = scene.add(
    ///     Group::new()
    ///         .clip(Rect::new(0.0, 0.0, 200.0, 100.0))
    ///         .clip_radius(12.0),
    /// );
    /// let compiled = scene.compile([]);
    /// assert_eq!(compiled[card.clip_radius()], 12.0);
    /// ```
    pub fn clip_radius(
        self,
        radius: impl Into<Input<M, f64>>,
    ) -> Self {
        self.clip_part(
            radius.into(),
            motiongfx::path!(Clip.radius).field.untyped(),
            |canvas, id, radius| clip_of(canvas, id).radius = radius,
            Handle::clip_radius,
        )
    }

    /// Draw the group's children only inside `path` (by the non-zero
    /// rule), in the group's own space (y up, its position at the
    /// origin): fixed, or a source to follow. It moves, turns and scales
    /// with the group, and intersects with its [`clip`](Self::clip) and
    /// any clip around it. Change it with
    /// [`clip_path`](Handle::clip_path).
    ///
    /// ```
    /// use std::sync::Arc;
    ///
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut triangle = BezPath::new();
    /// triangle.move_to((0.0, 0.0));
    /// triangle.line_to((100.0, 0.0));
    /// triangle.line_to((0.0, 100.0));
    /// triangle.close_path();
    /// let triangle = Arc::new(triangle);
    /// let mut scene = Scene::new();
    /// let group = scene.add(Group::new().clip_path(triangle.clone()));
    /// let compiled = scene.compile([]);
    /// assert_eq!(compiled[group.clip_path()], triangle);
    /// ```
    pub fn clip_path(
        self,
        path: impl Into<Input<M, Arc<BezPath>>>,
    ) -> Self {
        self.clip_part(
            path.into(),
            motiongfx::path!(ClipPath.path).field.untyped(),
            |canvas, id, path| {
                canvas.set_clip_path(id, Some(ClipPath::new(path)));
            },
            Handle::clip_path,
        )
    }

    /// Sets one of the group's clip fields when it's added: `set` writes
    /// `value`'s fixed value, or a default until a source is bound to
    /// `target`.
    fn clip_part<S, V, F>(
        mut self,
        value: Input<M, V>,
        field: UntypedField,
        set: fn(&mut Canvas, NodeId, V),
        target: fn(Handle<Group>) -> Target<NodeId, S, V, F>,
    ) -> Self
    where
        S: 'static,
        V: Clone + Default + PartialEq + ThreadSafe,
        F: Field<S, V> + 'static,
        crate::World<M>: SubjectSource<NodeId, S>,
    {
        self.on_insert(field, move |scene: &mut Scene<M>, group| {
            let fixed = value.as_fixed().cloned().unwrap_or_default();
            set(
                scene.model_mut().canvas_mut(),
                group.id.into(),
                fixed,
            );
            if value.as_fixed().is_none() {
                scene.bind(
                    target(group),
                    value.clone(),
                    std::convert::identity,
                );
            }
        });
        self
    }
}

/// `id`'s clip, made if it has none yet: a clip's fields may be set in
/// any order.
fn clip_of(canvas: &mut Canvas, id: NodeId) -> &mut Clip {
    if canvas.clip(id).is_none() {
        canvas.set_clip(id, Some(Clip::default()));
    }
    canvas.clip_mut(id).expect("set above")
}

impl Handle<Group> {
    /// The clip rectangle, in the group's own space. Only a group built
    /// with [`clip`](Object::clip) has one to animate.
    pub fn clip(
        self,
    ) -> Target<NodeId, Clip, Rect, fields::clip::Marker> {
        Target::new(self.id.into())
    }

    /// The clip's corner radius. Only a group built with
    /// [`clip`](Object::clip) has one to animate.
    pub fn clip_radius(
        self,
    ) -> Target<NodeId, Clip, f64, fields::clip_radius::Marker> {
        Target::new(self.id.into())
    }

    /// The clip path, in the group's own space. Only a group built with
    /// [`clip_path`](Object::clip_path) has one to change.
    pub fn clip_path(
        self,
    ) -> Target<
        NodeId,
        ClipPath,
        Arc<BezPath>,
        fields::clip_path::Marker,
    > {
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

/// A node's clip path, which only some nodes have.
impl<M: Model2d> WorldObject<NodeId, M> for ClipPath {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().clip_path(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().clip_path_mut(id)
    }
}

/// The animatable fields of [`Group`]s beyond every node's: a group's
/// kind holds no data, and its clips are stored apart.
pub mod fields {
    use super::{Arc, BezPath, Clip, ClipPath, Rect};
    crate::canvas::node::markers!(Clip;
        clip: Rect => new(Clip.rect);
        clip_radius: f64 => new(Clip.radius);
    );
    crate::canvas::node::markers!(ClipPath;
        clip_path: Arc<BezPath> => discrete(ClipPath.path);
    );
}
