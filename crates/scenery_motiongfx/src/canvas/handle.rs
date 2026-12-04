//! [`Handle`]: a typed reference to one object in a scene.
use crate::{ObjectHandle, WorldObject};
use motiongfx::prelude::ThreadSafe;
use motiongfx::subject::SubjectId;
use scenery_2d::{Id, Kind, NodeId};

/// A type of 2D object that a scene stores, such as [`Circle`]. Its
/// [`Handle`]s identify single objects of the type.
///
/// [`Circle`]: super::Circle
pub trait Object2d: 'static {
    /// What identifies one object of this type in the world.
    type Id: SubjectId;
    /// The object's data in the world, which [`CompiledScene::get`]
    /// returns for its handle.
    ///
    /// [`CompiledScene::get`]: crate::CompiledScene::get
    type State: Clone + ThreadSafe;
    /// What its [`Object`](super::Object) description holds until it is
    /// added: a [`Spawn`](super::Spawn) for every object but the camera.
    type Builder: Clone + ThreadSafe;
}

/// A 2D object that is a node of the world's hierarchy: every object but
/// the camera. Its handle has `position()`, `opacity()`, `shift(..)` and
/// the rest of a node's fields, and other objects can be attached to it
/// with `relative_to`.
pub trait Node2d: 'static {
    /// The `scenery_2d` kind that stores it, such as
    /// [`scenery_2d::Circle`].
    type Kind: Kind + Clone + ThreadSafe;
}

impl<T: Node2d> Object2d for T {
    type Id = Id<T::Kind>;
    type State = T::Kind;
    type Builder = super::Spawn<T>;
}

/// One object in a scene, as returned by `scene.add`: a `Handle<Circle>`
/// for a circle, and so on. Its methods return the object's fields to
/// animate (`.to(..)`) or for other objects to follow.
///
/// Which methods a handle has depends on its object: every [`Node2d`]
/// object's handle has `position()` and `shift(..)`, a circle's also has
/// `radius()`. Generic code can require those traits of `T`:
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::prelude::*;
///
/// fn rise_in<T: Node2d>(object: Handle<T>) -> Animation {
///     all([object.shift_y(20.0), object.opacity().to(1.0)])
/// }
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(10.0).opacity(0.0));
/// let label = scene.add(Text::new("Hi").opacity(0.0));
/// let mut compiled = scene.compile([rise_in(dot), rise_in(label)]);
/// compiled.sample(s(5));
/// assert_eq!(compiled[dot.position()], Point::new(0.0, 20.0));
/// assert_eq!(compiled[label.opacity()], 1.0);
/// ```
pub struct Handle<T: Object2d> {
    pub(crate) id: T::Id,
}

impl<T: Object2d> Handle<T> {
    pub(crate) const fn new(id: T::Id) -> Self {
        Self { id }
    }
    /// The object's ID in the world.
    pub fn id(self) -> T::Id {
        self.id
    }
}

// Implemented by hand: deriving would require `T: Copy`, `T: PartialEq`
// and so on, but only the ID is stored and compared.
impl<T: Object2d> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Object2d> Copy for Handle<T> {}
impl<T: Object2d> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<T: Object2d> Eq for Handle<T> {}
impl<T: Object2d> PartialOrd for Handle<T> {
    fn partial_cmp(
        &self,
        other: &Self,
    ) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<T: Object2d> Ord for Handle<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl<T: Object2d> std::hash::Hash for Handle<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
/// Shows the object's ID.
impl<T: Object2d> std::fmt::Debug for Handle<T> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_tuple("Handle").field(&self.id).finish()
    }
}

impl<T: Object2d, M> ObjectHandle<M> for Handle<T>
where
    T::State: WorldObject<T::Id, M>,
{
    type Id = T::Id;
    type State = T::State;
    fn id(self) -> T::Id {
        self.id
    }
}

/// The object's own data as last sampled, such as a text's selections;
/// index with one of its fields, `compiled[dot.radius()]`, for a single
/// value.
///
/// # Panics
///
/// If the handle is from another scene.
impl<T: Object2d, M: 'static> std::ops::Index<Handle<T>>
    for crate::CompiledScene<M>
where
    T::State: WorldObject<T::Id, M>,
{
    type Output = T::State;
    #[track_caller]
    fn index(&self, handle: Handle<T>) -> &T::State {
        T::State::get(self.world(), handle.id).unwrap_or_else(|| {
            panic!("object {:?} is not in this scene", handle.id)
        })
    }
}

impl<T: Node2d> From<Handle<T>> for NodeId {
    fn from(handle: Handle<T>) -> Self {
        handle.id.into()
    }
}
