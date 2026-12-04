//! [`Object`]: an object description being built, and [`Spawn`], what a
//! node object is built from.
use super::{Handle, Model2d, Node2d, NodeId, Point, Transform};
use crate::{Input, ObjectDefinition, Property, Scene, World};
use motiongfx::prelude::{Path, SubjectSource, ThreadSafe};
use motiongfx::subject::SubjectId;
use scenery_2d::Insert;

/// An object description being built, such as
/// `Circle::new(10.0).fill(..)`: an `Object<Circle>`. Pass it to
/// `scene.add(..)`.
#[must_use = "an object is only drawn after it is passed to `scene.add(..)`"]
pub struct Object<T: Node2d, M: Model2d = scenery_2d::World>(
    ObjectDefinition<Spawn<T>, M>,
);

impl<T: Node2d, M: Model2d> Clone for Object<T, M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Node2d, M: Model2d> Object<T, M> {
    pub(crate) fn new(state: Spawn<T>) -> Self {
        Self(ObjectDefinition::new(state))
    }
    pub(crate) fn on_insert(
        &mut self,
        field: motiongfx::field_path::field::UntypedField,
        register: impl Fn(&mut Scene<M>, Handle<T>)
        + Send
        + Sync
        + 'static,
    ) {
        self.0.on_insert(field, register);
    }
    /// The state being built, as it will be when added: the fixed values
    /// set so far, with defaults for the rest.
    pub fn state(&self) -> &Spawn<T> {
        self.0.state()
    }
    /// The state being built, mutably; for fields no setter binds.
    pub(crate) fn state_mut(&mut self) -> &mut Spawn<T> {
        self.0.state_mut()
    }
    pub(crate) fn property<I, S, V>(
        self,
        value: impl Into<Input<M, V>>,
        path: Path<Spawn<T>, V>,
        target: impl Fn(Handle<T>) -> Property<I, S, V> + ThreadSafe,
    ) -> Self
    where
        I: SubjectId,
        S: 'static,
        V: Clone + PartialEq + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        Self(self.0.property(value.into(), path, target))
    }

    /// Add `child` under this object when it is added: one object, or an
    /// array or tuple of them. For children no animation refers to; they
    /// still move, turn, scale and fade with this object, and can follow
    /// signals. Add a child with `scene.add_to(parent, ..)` instead to get
    /// its handle. Children are added in order, after this object and
    /// before anything added under it later.
    ///
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// let mut scene = Scene::new();
    /// let bar = scene.add(
    ///     Rectangle::new(20.0, 80.0)
    ///         .position((100.0, 0.0))
    ///         .child(Text::new("42").position((0.0, 50.0)))
    ///         .child([Circle::new(2.0), Circle::new(3.0)]),
    /// );
    /// # let _ = bar;
    /// ```
    pub fn child<C>(mut self, child: C) -> Self
    where
        C: Insert<Scene<M>> + Clone + ThreadSafe,
    {
        // Cloned per add, so the description can be added more than once.
        self.0.after_insert(move |scene, parent: Handle<T>| {
            child.clone().insert(scene, Some(parent.into()));
        });
        self
    }
}

impl<T: Node2d, M: Model2d> Insert<Scene<M>> for Object<T, M> {
    type Output = Handle<T>;
    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Handle<T> {
        self.0.insert(scene, parent)
    }
}

/// What a node object is built from: its kind's data, such as a
/// [`scenery_2d::Circle`], plus what every node has.
#[non_exhaustive]
pub struct Spawn<T: Node2d> {
    /// The kind's own data.
    pub kind: T::Kind,
    /// Position, scale and rotation, relative to the parent if it has
    /// one.
    pub transform: Transform,
    /// 0 (invisible) to 1 (opaque), multiplied by the parent's.
    pub opacity: f64,
    /// Whether it, and everything under it, starts in the scene.
    pub active: bool,
}

// By hand: deriving would require the marker `T` to be `Clone` and
// `Debug`, but only its kind is stored.
impl<T: Node2d> Clone for Spawn<T> {
    fn clone(&self) -> Self {
        Self {
            kind: self.kind.clone(),
            transform: self.transform,
            opacity: self.opacity,
            active: self.active,
        }
    }
}

impl<T: Node2d> std::fmt::Debug for Spawn<T>
where
    T::Kind: std::fmt::Debug,
{
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Spawn")
            .field("kind", &self.kind)
            .field("transform", &self.transform)
            .field("opacity", &self.opacity)
            .field("active", &self.active)
            .finish()
    }
}

impl<T: Node2d> Spawn<T> {
    /// `kind` at the origin, unscaled, unrotated, opaque and active.
    pub(crate) fn object<M: Model2d>(kind: T::Kind) -> Object<T, M> {
        Object::new(Self {
            kind,
            transform: Transform::IDENTITY,
            opacity: 1.0,
            active: true,
        })
    }
}

impl<T: Node2d, M: Model2d> Insert<Scene<M>> for Spawn<T> {
    type Output = Handle<T>;
    /// Adds the node last among its siblings, so it draws after
    /// everything added before it under the same parent, with its
    /// transform, opacity and visibility in the same step.
    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Handle<T> {
        let placed = scenery_2d::Placed {
            object: self.kind,
            transform: self.transform,
            opacity: self.opacity,
            active: self.active,
        };
        Handle::new(
            placed.insert(scene.model_mut().canvas_mut(), parent),
        )
    }
}

/// Setters every node object has.
impl<T: Node2d, M: Model2d> Object<T, M> {
    /// Set the position, in canvas units (y up): a fixed point, or a
    /// signal, computed value or property for it to follow. What it marks,
    /// such as a centre or an apex, depends on the object; under a parent
    /// it is an offset in the parent's frame.
    pub fn position(self, value: impl Into<Input<M, Point>>) -> Self {
        self.property(
            value,
            motiongfx::path!(Spawn::<T>.transform.position),
            |handle| handle.position().into(),
        )
    }
    /// Set the uniform scale (1 is normal size): fixed, or a source to
    /// follow.
    pub fn scale(self, value: impl Into<Input<M, f64>>) -> Self {
        self.property(
            value,
            motiongfx::path!(Spawn::<T>.transform.scale),
            |handle| handle.scale().into(),
        )
    }
    /// Set the rotation in radians, counterclockwise: fixed, or a source
    /// to follow.
    pub fn rotation(self, value: impl Into<Input<M, f64>>) -> Self {
        self.property(
            value,
            motiongfx::path!(Spawn::<T>.transform.rotation),
            |handle| handle.rotation().into(),
        )
    }
    /// Set the opacity, 0 (invisible) to 1 (opaque): fixed, or a source to
    /// follow. Children's opacities are multiplied by it.
    pub fn opacity(self, value: impl Into<Input<M, f64>>) -> Self {
        self.property(
            value,
            motiongfx::path!(Spawn::<T>.opacity),
            |handle| handle.opacity().into(),
        )
    }
    /// Set whether it, and everything under it, is in the scene: fixed,
    /// or a source to follow. See [`Handle::enter`] for objects that enter
    /// and exit on the timeline.
    pub fn active(self, value: impl Into<Input<M, bool>>) -> Self {
        self.property(
            value,
            motiongfx::path!(Spawn::<T>.active),
            |handle| handle.active().into(),
        )
    }
    /// Start out of the scene, for an object that enters later with
    /// [`Handle::enter`].
    pub fn inactive(self) -> Self {
        self.active(false)
    }
}

// Setters for a stroke's colour and width.
macro_rules! stroke {
    ($marker:ident) => {
        impl<M: $crate::canvas::Model2d>
            $crate::canvas::Object<$marker, M>
        {
            /// Set the outline colour and width (fixed values or sources).
            pub fn stroke(
                self,
                color: impl Into<$crate::Input<M, $crate::canvas::Color>>,
                width: impl Into<$crate::Input<M, f64>>,
            ) -> Self {
                self.property(
                    color,
                    motiongfx::path!(
                        $crate::canvas::Spawn::<$marker>.kind.stroke
                    ),
                    |handle| handle.stroke().into(),
                )
                .property(
                    width,
                    motiongfx::path!(
                        $crate::canvas::Spawn::<$marker>.kind.stroke_width
                    ),
                    |handle| handle.stroke_width().into(),
                )
            }
        }
    };
}
pub(crate) use stroke;

// Cap and join setters, for shapes whose strokes have ends or corners.
macro_rules! stroke_options {
    ($marker:ident) => {
        impl<M: $crate::canvas::Model2d>
            $crate::canvas::Object<$marker, M>
        {
            /// How open stroke ends and dash ends are drawn: butt, square
            /// or round (the default). Closed outlines have no ends.
            pub fn line_cap(
                self,
                value: impl Into<$crate::Input<M, $crate::canvas::Cap>>,
            ) -> Self {
                self.property(
                    value,
                    motiongfx::path!(
                        $crate::canvas::Spawn::<$marker>.kind.line_cap
                    ),
                    |handle| handle.line_cap().into(),
                )
            }
            /// How stroke corners are drawn: miter, bevel or round (the
            /// default). The fill keeps its sharp corners.
            pub fn line_join(
                self,
                value: impl Into<$crate::Input<M, $crate::canvas::Join>>,
            ) -> Self {
                self.property(
                    value,
                    motiongfx::path!(
                        $crate::canvas::Spawn::<$marker>.kind.line_join
                    ),
                    |handle| handle.line_join().into(),
                )
            }
        }
    };
}
pub(crate) use stroke_options;
