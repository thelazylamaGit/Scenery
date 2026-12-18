//! What every node shares (a transform, an opacity and whether it is
//! active, stored per node by the world), and the traits for fields several
//! kinds share.
use std::sync::Arc;

use super::{
    Color, Gradient, Handle, Model2d, Node2d, Object, Point,
    Transform,
};
use crate::Animate;
use crate::{Animation, Field, Input, Target, World, WorldObject};
use scenery_2d::{Id, Kind, NodeId};

/// Every kind's objects, stored in the 2D world under their kind's IDs.
impl<K: Kind, M: Model2d> WorldObject<Id<K>, M> for K {
    #[inline]
    fn get(world: &World<M>, id: Id<K>) -> Option<&Self> {
        world.model().canvas().get(id)
    }
    #[inline]
    fn get_mut(world: &mut World<M>, id: Id<K>) -> Option<&mut Self> {
        world.model_mut().canvas_mut().get_mut(id)
    }
}

/// A node's transform, stored per node whatever its kind.
impl<M: Model2d> WorldObject<NodeId, M> for Transform {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().transform(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().transform_mut(id)
    }
}

/// A node's own opacity.
impl<M: Model2d> WorldObject<NodeId, M> for f64 {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().opacity(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().opacity_mut(id)
    }
}

/// Whether a node is active: setting it is the world's `set_active`.
impl<M: Model2d> WorldObject<NodeId, M> for bool {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().active(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().active_mut(id)
    }
}

/// A node's gradient fill, which only filled kinds draw.
impl<M: Model2d> WorldObject<NodeId, M> for GradientFill {
    #[inline]
    fn get(world: &World<M>, id: NodeId) -> Option<&Self> {
        world.model().canvas().gradient(id)
    }
    #[inline]
    fn get_mut(
        world: &mut World<M>,
        id: NodeId,
    ) -> Option<&mut Self> {
        world.model_mut().canvas_mut().gradient_mut(id)
    }
}

/// A gradient filling an object instead of its fill colour, or `None`.
pub(crate) type GradientFill = Option<Arc<Gradient>>;

/// A filled object's gradient, as its handle's `gradient()` returns.
pub(crate) type GradientTarget =
    Target<NodeId, fields::gradient::Marker>;

impl<T: Node2d, M: Model2d> Object<T, M> {
    /// The `gradient` setter of filled kinds. The world stores gradients
    /// apart from the kind, so it is written when the object is added.
    pub(crate) fn fill_gradient(
        mut self,
        gradient: Input<M, GradientFill>,
    ) -> Self {
        let field = motiongfx::path!(GradientFill).field.untyped();
        self.on_insert(field, move |scene, handle| {
            let id = NodeId::from(handle.id);
            match gradient.as_fixed() {
                // Nothing to store: no gradient is the default.
                Some(None) => {}
                Some(fixed) => {
                    *scene
                        .model_mut()
                        .canvas_mut()
                        .gradient_mut(id)
                        .expect("the object was just added") =
                        fixed.clone();
                }
                None => scene.bind(
                    GradientTarget::new(id),
                    gradient.clone(),
                    std::convert::identity,
                ),
            }
        });
        self
    }
}

// Declares field markers whose state is `$state`, in `pub mod $name`s.
// `$method` is `new` (smooth) or `discrete`.
macro_rules! markers {
    (@behaviour new $value:ty) => { $crate::Continuous<<$value as $crate::DefaultInterpolation>::Marker> };
    (@behaviour discrete $value:ty) => { $crate::Discrete };
    ($state:ty; $($name:ident: $value:ty => $method:ident($($path:tt)+);)*) => {
        $(
        #[doc = concat!("The `", stringify!($name), "` field.")]
        pub mod $name {
            #[allow(unused_imports, reason = "used by some fields only")]
            use super::*;
            #[doc = concat!("Identifies the `", stringify!($name), "` field.")]
            #[derive(Debug)]
            pub struct Marker;
            impl $crate::Field for Marker {
                type State = $state;
                type Value = $value;
                type Behaviour = $crate::canvas::node::markers!(@behaviour $method $value);
                fn path() -> motiongfx::prelude::Path<Self::State, Self::Value> {
                    motiongfx::path!($($path)+)
                }
            }
        }
        )*
    };
}
pub(crate) use markers;

/// The fields every node has, shared by every kind.
pub mod fields {
    use super::Transform;
    use kurbo::Point;
    markers!(Transform;
        position: Point => new(Transform.position);
        position_x: f64 => new(Transform.position.x);
        position_y: f64 => new(Transform.position.y);
        scale: f64 => new(Transform.scale);
        rotation: f64 => new(Transform.rotation);
    );
    markers!(f64; opacity: f64 => new(f64););
    markers!(bool; active: bool => discrete(bool););
    use crate::canvas::node::GradientFill;
    markers!(GradientFill;
        gradient: GradientFill => discrete(GradientFill););
}

/// A field of a node's transform.
type TransformField<F> = Target<NodeId, F>;

/// Methods of every node's handle.
impl<T: Node2d> Handle<T> {
    /// The position, in canvas units (y up); an offset in the parent's
    /// frame under a parent.
    pub fn position(
        self,
    ) -> TransformField<fields::position::Marker> {
        Target::new(self.id.into())
    }
    /// The position's x.
    pub fn position_x(
        self,
    ) -> TransformField<fields::position_x::Marker> {
        Target::new(self.id.into())
    }
    /// The position's y (up is positive).
    pub fn position_y(
        self,
    ) -> TransformField<fields::position_y::Marker> {
        Target::new(self.id.into())
    }
    /// The uniform scale; 1 is normal size.
    pub fn scale(self) -> TransformField<fields::scale::Marker> {
        Target::new(self.id.into())
    }
    /// The rotation in radians, counterclockwise.
    pub fn rotation(
        self,
    ) -> TransformField<fields::rotation::Marker> {
        Target::new(self.id.into())
    }
    /// 0 (invisible) to 1 (opaque); children are multiplied by it.
    pub fn opacity(self) -> Target<NodeId, fields::opacity::Marker> {
        Target::new(self.id.into())
    }
    /// Whether the object, and everything under it, is in the scene.
    /// Unlike an opacity of 0, an inactive object costs nothing: it isn't
    /// drawn, and isn't recomputed when its parent moves. It keeps its
    /// data, so coming back is cheap too.
    pub fn active(self) -> Target<NodeId, fields::active::Marker> {
        Target::new(self.id.into())
    }
    /// Put the object and everything under it in the scene, or take them
    /// out, instantly. Build objects that enter later with
    /// `.active(false)`.
    ///
    /// Enter and exit animations are chains around it:
    ///
    /// ```
    /// use motiongfx::prelude::{ms, s};
    /// use scenery_motiongfx::canvas::prelude::*;
    ///
    /// /// Enter and grow from nothing.
    /// fn pop_in<T: Node2d>(object: Handle<T>) -> Animation {
    ///     chain([object.set_active(true), object.scale().to(1.0).over(ms(300))])
    /// }
    /// /// Fade out, then leave.
    /// fn fade_out<T: Node2d>(object: Handle<T>) -> Animation {
    ///     chain([object.opacity().to(0.0).over(ms(300)), object.set_active(false)])
    /// }
    ///
    /// let mut scene = Scene::new();
    /// let dot = scene.add(Circle::new(10.0).scale(0.0).active(false));
    /// let mut compiled = scene.compile([chain([
    ///     wait(s(1)),
    ///     pop_in(dot),
    ///     wait(s(1)),
    ///     fade_out(dot),
    /// ])]);
    /// assert!(!compiled[dot.active()]);
    /// compiled.sample(s(2));
    /// assert!(compiled[dot.active()]);
    /// compiled.sample(s(4));
    /// assert!(!compiled[dot.active()]);
    /// compiled.sample(s(0));
    /// assert!(!compiled[dot.active()]);
    /// ```
    #[track_caller]
    pub fn set_active<M: Model2d>(
        self,
        active: bool,
    ) -> Animation<M> {
        self.active().set(active)
    }
}

/// What objects and text selections share: a position, a scale, a
/// rotation and an opacity, and the moves built from them. Implemented by
/// every object's [`Handle`] and by
/// [`TextSelectionHandle`](super::TextSelectionHandle), so a helper written
/// over it works for a circle or a single letter. In the canvas prelude.
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::prelude::*;
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(10.0));
/// let (_, letters) = scene.add(Text::new("Hi").with_letters());
/// scene.compile([
///     dot.fade_in(),
///     flow(ms(40), letters.iter().map(|letter| {
///         all([letter.fade_in(), letter.position_y().from(-40.0)])
///             .over(ms(400))
///     })),
/// ]);
/// ```
pub trait Transformable<M: Model2d> {
    /// The position (y up).
    fn position(&self) -> impl Animate<M, Value = Point>;
    /// The position's x.
    fn position_x(&self) -> impl Animate<M, Value = f64>;
    /// The position's y (up is positive).
    fn position_y(&self) -> impl Animate<M, Value = f64>;
    /// The uniform scale; 1 is normal size.
    fn scale(&self) -> impl Animate<M, Value = f64>;
    /// The rotation in radians, counterclockwise.
    fn rotation(&self) -> impl Animate<M, Value = f64>;
    /// 0 (invisible) to 1 (opaque).
    fn opacity(&self) -> impl Animate<M, Value = f64>;

    /// Move by `(x, y)` from wherever it is when this starts.
    #[track_caller]
    fn shift(&self, x: f64, y: f64) -> Animation<M> {
        self.position().offset((x, y))
    }
    /// Move horizontally by `x`.
    #[track_caller]
    fn shift_x(&self, x: f64) -> Animation<M> {
        self.position_x().offset(x)
    }
    /// Move vertically by `y` (up is positive).
    #[track_caller]
    fn shift_y(&self, y: f64) -> Animation<M> {
        self.position_y().offset(y)
    }
    /// Scale by `factor` relative to the current scale.
    #[track_caller]
    fn scale_by(&self, factor: f64) -> Animation<M> {
        self.scale().multiply(factor)
    }
    /// Rotate by `angle` radians, counterclockwise.
    #[track_caller]
    fn rotate(&self, angle: f64) -> Animation<M> {
        self.rotation().offset(angle)
    }
    /// Fade in from invisible to the opacity it has. Before its turn it
    /// waits hidden, if this is its first opacity change.
    #[track_caller]
    fn fade_in(&self) -> Animation<M> {
        self.opacity().from(0.0)
    }
    /// Fade out to invisible.
    #[track_caller]
    fn fade_out(&self) -> Animation<M> {
        self.opacity().to(0.0)
    }
}

// Implements `Transformable` for a type through its inherent methods of
// the same names, which take `self` (`copy`) or `&self` (`ref`).
//
// Each body calls `Self::method(..)`, never `self.method()`: method lookup
// tries `&Self` before `Self`, so on a `copy` type `self.method()` would
// find this trait's `&self` method first and recurse forever. `Self::`
// paths prefer the inherent method.
macro_rules! transformable {
    (copy [$($generics:tt)*] $ty:ty) => {
        $crate::canvas::node::transformable!(@impl [$($generics)*] $ty, (*));
    };
    (ref [$($generics:tt)*] $ty:ty) => {
        $crate::canvas::node::transformable!(@impl [$($generics)*] $ty, ());
    };
    (@impl [$($generics:tt)*] $ty:ty, ($($deref:tt)?)) => {
        impl<M: $crate::canvas::Model2d, $($generics)*>
            $crate::canvas::Transformable<M> for $ty
        {
            fn position(&self) -> impl $crate::Animate<M, Value = $crate::canvas::Point> {
                Self::position($($deref)? self)
            }
            fn position_x(&self) -> impl $crate::Animate<M, Value = f64> {
                Self::position_x($($deref)? self)
            }
            fn position_y(&self) -> impl $crate::Animate<M, Value = f64> {
                Self::position_y($($deref)? self)
            }
            fn scale(&self) -> impl $crate::Animate<M, Value = f64> {
                Self::scale($($deref)? self)
            }
            fn rotation(&self) -> impl $crate::Animate<M, Value = f64> {
                Self::rotation($($deref)? self)
            }
            fn opacity(&self) -> impl $crate::Animate<M, Value = f64> {
                Self::opacity($($deref)? self)
            }
        }
    };
}
pub(crate) use transformable;

transformable!(copy [T: Node2d] Handle<T>);

/// A field of node `T`'s kind.
type KindField<T, F> = Target<Id<<T as Node2d>::Kind>, F>;

/// Objects with a fill colour: closed shapes and text. Their handles have
/// `fill()`, and `fill_to(..)` and `set_fill(..)` from [`Filled`].
pub trait Fillable: Node2d {
    /// Marker for the fill field.
    type Fill: Field<State = Self::Kind, Value = Color>;
}

/// Methods of every [`Fillable`] object's handle.
impl<T: Fillable> Handle<T> {
    /// The fill colour.
    pub fn fill(self) -> KindField<T, T::Fill> {
        Target::new(self.id)
    }
}

/// What objects and text selections with a fill colour share: the fill,
/// and the changes built from it. Implemented by the [`Handle`] of every
/// [`Fillable`] object and by
/// [`TextSelectionHandle`](super::TextSelectionHandle). In the canvas
/// prelude.
pub trait Filled<M: Model2d> {
    /// The fill colour.
    fn fill(&self) -> impl Animate<M, Value = Color>;

    /// Animate the fill colour to `color`.
    #[track_caller]
    fn fill_to(&self, color: impl Into<Color>) -> Animation<M> {
        self.fill().to(color)
    }
    /// Change the fill colour instantly.
    #[track_caller]
    fn set_fill(&self, color: impl Into<Color>) -> Animation<M> {
        self.fill().set(color)
    }
}

impl<T: Fillable, M: Model2d> Filled<M> for Handle<T> {
    fn fill(&self) -> impl Animate<M, Value = Color> {
        Self::fill(*self)
    }
}

/// Objects with an outline: shapes, lines, paths and text. Their handles
/// have `stroke_color()` and `stroke_width()`.
pub trait Strokable: Node2d {
    /// Marker for the stroke colour field.
    type StrokeColor: Field<State = Self::Kind, Value = Color>;
    /// Marker for the stroke width field.
    type StrokeWidth: Field<State = Self::Kind, Value = f64>;
}

/// Methods of every [`Strokable`] object's handle.
impl<T: Strokable> Handle<T> {
    /// The outline colour.
    pub fn stroke_color(self) -> KindField<T, T::StrokeColor> {
        Target::new(self.id)
    }
    /// The outline width in canvas units.
    pub fn stroke_width(self) -> KindField<T, T::StrokeWidth> {
        Target::new(self.id)
    }
}
