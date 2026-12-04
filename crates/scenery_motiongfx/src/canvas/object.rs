//! [`Object`]: an object description being built, and [`Spawn`], what a
//! node object is built from.
use super::{
    Handle, Model2d, Node2d, NodeId, Object2d, Point, Transform,
};
use crate::{Input, ObjectDefinition, Property, Scene, World};
use motiongfx::prelude::{Path, SubjectSource, ThreadSafe};
use motiongfx::subject::SubjectId;
use scenery_2d::Insert;

/// An object description being built, such as
/// `Circle::new(10.0).fill(..)`: an `Object<Circle>`. Pass it to
/// `scene.add(..)`.
#[must_use = "an object is only drawn after it is passed to `scene.add(..)`"]
pub struct Object<T: Object2d, M: 'static = scenery_2d::World>(
    ObjectDefinition<T::Builder, M>,
)
where
    T::Builder: Insert<Scene<M>>;

impl<T: Object2d, M: 'static> Clone for Object<T, M>
where
    T::Builder: Insert<Scene<M>>,
{
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// The handle an object of type `T` gets when added to a scene of `M`.
type HandleOf<T, M> =
    <<T as Object2d>::Builder as Insert<Scene<M>>>::Output;

impl<T: Object2d, M: Model2d> Object<T, M>
where
    T::Builder: Insert<Scene<M>>,
{
    pub(crate) fn new(state: T::Builder) -> Self {
        Self(ObjectDefinition::new(state))
    }
    /// An object a scene has one of: adding another replaces it.
    pub(crate) fn unique<K: 'static>(state: T::Builder) -> Self {
        Self(ObjectDefinition::unique::<K>(state))
    }
    pub(crate) fn on_insert(
        &mut self,
        field: motiongfx::field_path::field::UntypedField,
        register: impl Fn(&mut Scene<M>, HandleOf<T, M>)
        + Send
        + Sync
        + 'static,
    ) {
        self.0.on_insert(field, register);
    }
    /// The state being built, as it will be when added: the fixed values
    /// set so far, with defaults for the rest.
    pub fn state(&self) -> &T::Builder {
        self.0.state()
    }
    /// The state being built, mutably; for fields no setter binds.
    pub(crate) fn state_mut(&mut self) -> &mut T::Builder {
        self.0.state_mut()
    }
    pub(crate) fn property<I, S, V>(
        self,
        value: impl Into<Input<M, V>>,
        path: Path<T::Builder, V>,
        target: impl Fn(HandleOf<T, M>) -> Property<I, S, V> + ThreadSafe,
    ) -> Self
    where
        HandleOf<T, M>: Copy,
        I: SubjectId,
        S: 'static,
        V: Clone + PartialEq + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        Self(self.0.property(value.into(), path, target))
    }
}

impl<T: Object2d, M: 'static> Insert<Scene<M>> for Object<T, M>
where
    T::Builder: Insert<Scene<M>>,
    HandleOf<T, M>: Copy + ThreadSafe,
{
    type Output = HandleOf<T, M>;
    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Self::Output {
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
}

// By hand: deriving would require the marker `T` to be `Clone` and
// `Debug`, but only its kind is stored.
impl<T: Node2d> Clone for Spawn<T> {
    fn clone(&self) -> Self {
        Self {
            kind: self.kind.clone(),
            transform: self.transform,
            opacity: self.opacity,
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
            .finish()
    }
}

impl<T: Node2d> Spawn<T> {
    /// `kind` at the origin, unscaled, unrotated and opaque.
    pub(crate) fn object<M: Model2d>(kind: T::Kind) -> Object<T, M> {
        Object::new(Self {
            kind,
            transform: Transform::IDENTITY,
            opacity: 1.0,
        })
    }
}

impl<T: Node2d, M: Model2d> Insert<Scene<M>> for Spawn<T> {
    type Output = Handle<T>;
    /// Adds the node last among its siblings, so it draws after
    /// everything added before it under the same parent, with its
    /// transform and opacity in the same step.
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
