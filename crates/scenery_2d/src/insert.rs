//! [`Insert`]: what `add` and `add_to` accept, and
//! [`Placed`], an object with the transform and opacity it starts with,
//! and whether it starts active.

use kurbo::Point;

use crate::kinds::Kind;
use crate::storage::Id;
use crate::{NodeId, Transform, World};

/// Something that can be added to `Target`, such as a [`World`]: one
/// object, or an array, vector or tuple of them. `add` and `add_to` accept
/// any `Insert`, and return its [`Output`](Self::Output): an [`Id`] for
/// one object, an array of them for an array, and so on.
///
/// Arrays, vectors and tuples are implemented here once for every target, so a
/// layer built on a world (such as a scene) implements `Insert` only for
/// its own objects and gets the rest.
///
/// ```
/// use scenery_2d::{Circle, Group, Rectangle, World};
///
/// let mut world = World::new();
/// let row = world.add(Group);
/// let [left, right] = world.add_to(row, [Circle::new(5.0), Circle::new(8.0)]);
/// let (bar, dot) = world.add_to(row, (Rectangle::new(4.0, 20.0), Circle::new(2.0)));
/// assert_eq!(world.parent(right), Some(row.into()));
/// # let _ = (left, bar, dot);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be added to `{Target}`",
    label = "not an object for this target",
    note = "pass an object such as `Circle::new(..)`, or an array, vector or tuple of them"
)]
pub trait Insert<Target: ?Sized> {
    /// What adding it returns: the handles to reach what was added.
    type Output;

    /// Adds `self` to `target`, under `parent`, or at the top level for
    /// `None`.
    ///
    /// # Panics
    ///
    /// Implementations panic if `parent` is no longer in `target`.
    fn insert(
        self,
        target: &mut Target,
        parent: Option<NodeId>,
    ) -> Self::Output;
}

/// Each element in order, under the same parent.
impl<Target: ?Sized, T: Insert<Target>, const N: usize> Insert<Target>
    for [T; N]
{
    type Output = [T::Output; N];

    #[track_caller]
    fn insert(
        self,
        target: &mut Target,
        parent: Option<NodeId>,
    ) -> Self::Output {
        self.map(|item| item.insert(target, parent))
    }
}

/// Each element in order, under the same parent: for a number of objects
/// known only at run time, such as an axis's tick labels.
impl<Target: ?Sized, T: Insert<Target>> Insert<Target> for Vec<T> {
    type Output = Vec<T::Output>;

    #[track_caller]
    fn insert(
        self,
        target: &mut Target,
        parent: Option<NodeId>,
    ) -> Self::Output {
        self.into_iter()
            .map(|item| item.insert(target, parent))
            .collect()
    }
}

/// Implements [`Insert`] for tuples: each element in order, under the
/// same parent. Rust has no variadic generics, so each size is its own
/// impl; up to 12 elements, as std's own tuple impls go. Nest tuples for
/// more.
macro_rules! tuples {
    ($($name:ident)+) => {
        impl<Target: ?Sized, $($name: Insert<Target>),+> Insert<Target>
            for ($($name,)+)
        {
            type Output = ($($name::Output,)+);

            #[track_caller]
            #[allow(non_snake_case, reason = "the elements are named after their types")]
            fn insert(self, target: &mut Target, parent: Option<NodeId>) -> Self::Output {
                let ($($name,)+) = self;
                ($($name.insert(target, parent),)+)
            }
        }
    };
}

tuples!(A);
tuples!(A B);
tuples!(A B C);
tuples!(A B C D);
tuples!(A B C D E);
tuples!(A B C D E F);
tuples!(A B C D E F G);
tuples!(A B C D E F G H);
tuples!(A B C D E F G H I);
tuples!(A B C D E F G H I J);
tuples!(A B C D E F G H I J K);
tuples!(A B C D E F G H I J K L);

/// An object with the transform and opacity it starts at, made by its
/// `position`, `scale`, `rotation` or `opacity` methods:
/// `Circle::new(5.0).position((10.0, 0.0))`. Adding it writes them in
/// the same step as the object.
///
/// Set the object's own fields first: its placement methods return a
/// `Placed`, which has only the placement methods.
///
/// ```
/// use scenery_2d::{Circle, World};
///
/// let mut world = World::new();
/// let dot = world.add(Circle::new(5.0).position((10.0, 0.0)).opacity(0.5));
/// assert_eq!(world.transform(dot).unwrap().position.x, 10.0);
/// assert_eq!(world.opacity(dot), Some(&0.5));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use = "an object is only drawn after it is added to a world"]
pub struct Placed<K> {
    /// The object.
    pub object: K,
    /// Its position, scale and rotation, relative to its parent.
    pub transform: Transform,
    /// 0 (invisible) to 1 (opaque), multiplied by its parent's.
    pub opacity: f64,
    /// Whether it starts active; see [`World::set_active`].
    pub active: bool,
    /// Whether its and its subtree's stroke widths are in canvas units;
    /// see [`World::set_fixed_strokes`].
    pub fixed_strokes: bool,
}

impl<K> Placed<K> {
    /// `object` at the origin, unscaled, unrotated, opaque and active.
    pub const fn new(object: K) -> Self {
        Self {
            object,
            transform: Transform::IDENTITY,
            opacity: 1.0,
            active: true,
            fixed_strokes: false,
        }
    }

    /// At `position`, relative to the parent.
    pub fn position(mut self, position: impl Into<Point>) -> Self {
        self.transform.position = position.into();
        self
    }

    /// With uniform `scale`; 1 is normal size.
    pub const fn scale(mut self, scale: f64) -> Self {
        self.transform.scale = scale;
        self
    }

    /// Turned by `rotation` radians, counterclockwise.
    pub const fn rotation(mut self, rotation: f64) -> Self {
        self.transform.rotation = rotation;
        self
    }

    /// With `opacity`, 0 (invisible) to 1 (opaque).
    pub const fn opacity(mut self, opacity: f64) -> Self {
        self.opacity = opacity;
        self
    }

    /// Whether it starts in the scene; see [`World::set_active`].
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// With its and its subtree's stroke widths in canvas units; see
    /// [`World::set_fixed_strokes`].
    pub const fn fixed_strokes(mut self) -> Self {
        self.fixed_strokes = true;
        self
    }
}

impl<K: Kind> Insert<World> for K {
    type Output = Id<K>;

    #[track_caller]
    fn insert(
        self,
        world: &mut World,
        parent: Option<NodeId>,
    ) -> Id<K> {
        world.insert_node(Placed::new(self), parent)
    }
}

impl<K: Kind> Insert<World> for Placed<K> {
    type Output = Id<K>;

    #[track_caller]
    fn insert(
        self,
        world: &mut World,
        parent: Option<NodeId>,
    ) -> Id<K> {
        world.insert_node(self, parent)
    }
}

/// The placement methods of a kind, each starting a [`Placed`].
macro_rules! placement {
    ($kind:ty) => {
        impl $kind {
            /// At `position`, relative to the parent.
            pub fn position(
                self,
                position: impl Into<kurbo::Point>,
            ) -> $crate::Placed<Self> {
                $crate::Placed::new(self).position(position)
            }

            /// With uniform `scale`; 1 is normal size.
            pub const fn scale(
                self,
                scale: f64,
            ) -> $crate::Placed<Self> {
                $crate::Placed::new(self).scale(scale)
            }

            /// Turned by `rotation` radians, counterclockwise.
            pub const fn rotation(
                self,
                rotation: f64,
            ) -> $crate::Placed<Self> {
                $crate::Placed::new(self).rotation(rotation)
            }

            /// With `opacity`, 0 (invisible) to 1 (opaque).
            pub const fn opacity(
                self,
                opacity: f64,
            ) -> $crate::Placed<Self> {
                $crate::Placed::new(self).opacity(opacity)
            }

            /// Whether it starts in the scene; see `World::set_active`.
            pub const fn active(
                self,
                active: bool,
            ) -> $crate::Placed<Self> {
                $crate::Placed::new(self).active(active)
            }

            /// With its and its subtree's stroke widths in canvas units;
            /// see `World::set_fixed_strokes`.
            pub const fn fixed_strokes(self) -> $crate::Placed<Self> {
                $crate::Placed::new(self).fixed_strokes()
            }
        }
    };
}
pub(crate) use placement;
