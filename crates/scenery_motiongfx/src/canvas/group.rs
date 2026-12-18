//! [`Group`]: a node that draws nothing, to move several objects as one.
use std::sync::Arc;

use motiongfx::field_path::field::UntypedField;
use motiongfx::prelude::{Interpolation, SubjectSource, ThreadSafe};

use super::{
    BezPath, Handle, Model2d, Node2d, Object, Rect, RoundedRectRadii,
    Spawn,
};
use crate::{Field, Input, Scene, Target, World, WorldObject};
use scenery_2d::{Clip, ClipPath, Feather, Mask, NodeId};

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

    /// Round the corners of the group's [`clip`](Self::clip): one radius
    /// for all four, a `(top_left, top_right, bottom_right, bottom_left)`
    /// tuple as seen on screen, or a source to follow. Radii too large
    /// for the clip shrink together, as CSS's `border-radius` does.
    /// Animate them with [`clip_radius`](Handle::clip_radius), or one
    /// corner with its own, such as
    /// [`clip_top_left_radius`](Handle::clip_top_left_radius).
    ///
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let card = scene.add(
    ///     Group::new()
    ///         .clip(Rect::new(0.0, 0.0, 200.0, 100.0))
    ///         .clip_radius((12.0, 12.0, 0.0, 0.0)),
    /// );
    /// let compiled = scene.compile([]);
    /// assert_eq!(compiled[card.clip_top_left_radius()], 12.0);
    /// assert_eq!(compiled[card.clip_bottom_left_radius()], 0.0);
    /// ```
    pub fn clip_radius(
        self,
        radius: impl Into<Input<M, RoundedRectRadii>>,
    ) -> Self {
        self.clip_part(
            radius.into(),
            motiongfx::path!(Clip.radii).field.untyped(),
            |canvas, id, radii| clip_of(canvas, id).radii = radii,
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
        target: fn(Handle<Group>) -> Target<NodeId, F>,
    ) -> Self
    where
        S: 'static,
        V: Clone + Default + PartialEq + ThreadSafe,
        F: Field<State = S, Value = V> + 'static,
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

impl<M: Model2d> Object<Group, M> {
    /// Fade the group's children, as one group, by `mask` in the group's
    /// own space (y up, its position at the origin): fully shown inside
    /// its rectangle, hidden outside, fading across its feather. It moves,
    /// turns and scales with the group, and applies within the group's
    /// clip. Animate its rectangle, feather, expansion and opacity with
    /// [`mask_rect`](Handle::mask_rect),
    /// [`mask_feather`](Handle::mask_feather),
    /// [`mask_expansion`](Handle::mask_expansion) and
    /// [`mask_opacity`](Handle::mask_opacity), for a soft wipe or window.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// // A wipe whose edge softens over 32 units, left to right.
    /// let wipe = scene.add(Group::new().mask(
    ///     Mask::rect(Rect::new(-200.0, -100.0, -200.0, 100.0))
    ///         .feather(Feather::xy(32.0, 0.0)),
    /// ));
    /// let mut compiled = scene.compile([wipe
    ///     .mask_rect()
    ///     .to(Rect::new(-200.0, -100.0, 200.0, 100.0))
    ///     .over(s(1))]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[wipe.mask_rect()].width(), 400.0);
    /// ```
    pub fn mask(mut self, mask: Mask) -> Self {
        self.on_insert(
            motiongfx::path!(Mask.rect).field.untyped(),
            move |scene: &mut Scene<M>, group| {
                scene
                    .model_mut()
                    .canvas_mut()
                    .set_mask(group.id, Some(mask));
            },
        );
        self
    }
}

impl Interpolation<super::CanvasInterp> for Feather {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t);
        Feather::xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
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
    pub fn clip(self) -> Target<NodeId, fields::clip::Marker> {
        Target::new(self.id.into())
    }

    /// The clip's four corner radii. Only a group built with
    /// [`clip`](Object::clip) has them to animate.
    pub fn clip_radius(
        self,
    ) -> Target<NodeId, fields::clip_radius::Marker> {
        Target::new(self.id.into())
    }

    /// The clip's top left corner radius, as seen on screen.
    pub fn clip_top_left_radius(
        self,
    ) -> Target<NodeId, fields::clip_top_left_radius::Marker> {
        Target::new(self.id.into())
    }

    /// The clip's top right corner radius, as seen on screen.
    pub fn clip_top_right_radius(
        self,
    ) -> Target<NodeId, fields::clip_top_right_radius::Marker> {
        Target::new(self.id.into())
    }

    /// The clip's bottom right corner radius, as seen on screen.
    pub fn clip_bottom_right_radius(
        self,
    ) -> Target<NodeId, fields::clip_bottom_right_radius::Marker>
    {
        Target::new(self.id.into())
    }

    /// The clip's bottom left corner radius, as seen on screen.
    pub fn clip_bottom_left_radius(
        self,
    ) -> Target<NodeId, fields::clip_bottom_left_radius::Marker> {
        Target::new(self.id.into())
    }

    /// The mask's rectangle, in the group's own space. Only a group built
    /// with [`mask`](Object::mask) has one to animate.
    pub fn mask_rect(
        self,
    ) -> Target<NodeId, fields::mask_rect::Marker> {
        Target::new(self.id.into())
    }

    /// How far the mask's edges soften. Only a group built with
    /// [`mask`](Object::mask) has one to animate.
    pub fn mask_feather(
        self,
    ) -> Target<NodeId, fields::mask_feather::Marker> {
        Target::new(self.id.into())
    }

    /// How far the mask's edges move out from its rectangle (in, if
    /// negative). Only a group built with [`mask`](Object::mask) has one
    /// to animate.
    pub fn mask_expansion(
        self,
    ) -> Target<NodeId, fields::mask_expansion::Marker> {
        Target::new(self.id.into())
    }

    /// How much of the group shows inside the mask, 0 to 1. Only a group
    /// built with [`mask`](Object::mask) has one to animate.
    pub fn mask_opacity(
        self,
    ) -> Target<NodeId, fields::mask_opacity::Marker> {
        Target::new(self.id.into())
    }

    /// The clip path, in the group's own space. Only a group built with
    /// [`clip_path`](Object::clip_path) has one to change.
    pub fn clip_path(
        self,
    ) -> Target<NodeId, fields::clip_path::Marker> {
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

/// A node's mask, which only some nodes have.
impl<M: Model2d> WorldObject<NodeId, M> for Mask {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().mask(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().mask_mut(id)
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
/// kind holds no data, and its clips and mask are stored apart.
pub mod fields {
    use super::{
        Arc, BezPath, Clip, ClipPath, Feather, Mask, Rect,
        RoundedRectRadii,
    };
    crate::canvas::node::markers!(Clip;
        clip: Rect => new(Clip.rect);
        clip_radius: RoundedRectRadii => new(Clip.radii);
        clip_top_left_radius: f64 => new(Clip.radii.top_left);
        clip_top_right_radius: f64 => new(Clip.radii.top_right);
        clip_bottom_right_radius: f64 => new(Clip.radii.bottom_right);
        clip_bottom_left_radius: f64 => new(Clip.radii.bottom_left);
    );
    crate::canvas::node::markers!(Mask;
        mask_rect: Rect => new(Mask.rect);
        mask_feather: Feather => new(Mask.feather);
        mask_expansion: f64 => new(Mask.expansion);
        mask_opacity: f64 => new(Mask.opacity);
    );
    crate::canvas::node::markers!(ClipPath;
        clip_path: Arc<BezPath> => discrete(ClipPath.path);
    );
}

#[cfg(test)]
mod tests {
    use motiongfx::prelude::s;

    use crate::canvas::prelude::*;

    #[test]
    fn a_masks_feather_and_opacity_animate() {
        let mut scene = Scene::new();
        let group = scene.add(
            Group::new()
                .mask(Mask::rect(Rect::new(0.0, 0.0, 100.0, 50.0))),
        );
        let mut compiled = scene.compile([all([
            group
                .mask_feather()
                .to(Feather::xy(40.0, 20.0))
                .over(s(1)),
            group.mask_opacity().to(0.0).over(s(1)),
        ])]);
        compiled.sample(s(1));
        assert_eq!(
            compiled[group.mask_feather()],
            Feather::xy(40.0, 20.0)
        );
        assert_eq!(compiled[group.mask_opacity()], 0.0);
        let mask = compiled
            .model()
            .canvas()
            .mask(group)
            .copied()
            .expect("the group has a mask");
        assert_eq!(mask.rect, Rect::new(0.0, 0.0, 100.0, 50.0));
    }
}
