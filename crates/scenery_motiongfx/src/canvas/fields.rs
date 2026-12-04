//! Field markers, which name the type of each field a handle returns, such
//! as `Target<Id<scenery_2d::Circle>, scenery_2d::Circle, f64,
//! circle::radius::Marker>` for `circle.radius()`. Declared next to each
//! object, from one list per object.

pub use super::camera::fields as camera;
pub use super::chevron::fields as chevron;
pub use super::circle::fields as circle;
pub use super::group::fields as group;
pub use super::line::fields as line;
pub use super::node::fields as node;
pub use super::path::fields as path;
pub use super::rectangle::fields as rectangle;
pub use super::text::fields as text;
pub use super::text::selection_fields as text_selection;
pub use super::triangle::fields as triangle;

// Declares every animatable field of one node object, once. `$kind` is a
// plain name for the object's `scenery_2d` kind; each entry is
//
//     set radius: f64 => new(radius);
//
// with the field's path within the kind. `set` also generates a builder
// setter (`Circle::new(..).radius(..)`); `get` only the field and its
// handle getter, for fields set through a combined setter such as
// `stroke(color, width)`. Doc comments on a `set` entry replace the
// setter's default docs. `new` fields interpolate; `discrete` ones jump.
//
// It also makes the kind animatable in any model with a 2D world.
//
// A trailing `shared` marks a field whose handle getter comes from a trait
// (`fill` from `Fillable`, and so on), so no getter is generated for it.
macro_rules! object {
    ($marker:ident, $kind:ident;
        $($(#[$attr:meta])* $set:ident $name:ident: $value:ty => $method:ident($($path:tt)+) $($shared:ident)?;)*) => {
        #[doc = concat!("The animatable fields of [`", stringify!($marker), "`]s.")]
        pub mod fields {
            #[allow(unused_imports, reason = "used by some fields only")]
            use super::*;
            $crate::canvas::node::markers!($kind;
                $($name: $value => $method($kind.$($path)+);)*);
        }
        impl<M: $crate::canvas::Model2d> $crate::WorldObject<scenery_2d::Id<$kind>, M> for $kind {
            #[inline]
            fn get(world: &$crate::World<M>, id: scenery_2d::Id<$kind>) -> Option<&Self> {
                world.model().canvas().get(id)
            }
            #[inline]
            fn get_mut(world: &mut $crate::World<M>, id: scenery_2d::Id<$kind>) -> Option<&mut Self> {
                world.model_mut().canvas_mut().get_mut(id)
            }
        }
        $($crate::canvas::fields::setter!($set [$(#[$attr])*] $marker $name: $value => ($($path)+));)*
        $($crate::canvas::fields::getter!([$($shared)?] $marker $kind $name: $value);)*
    };
}
pub(crate) use object;

// The handle getter for one `object!` entry; nothing for a `shared` one.
macro_rules! getter {
    ([shared] $($rest:tt)*) => {};
    ([] $marker:ident $kind:ident $name:ident: $value:ty) => {
        impl $crate::canvas::Handle<$marker> {
            #[doc = concat!("The object's `", stringify!($name), "`, to animate (`.to(..)`) or for other objects to follow.")]
            pub fn $name(
                self,
            ) -> $crate::Target<scenery_2d::Id<$kind>, $kind, $value, fields::$name::Marker> {
                $crate::Target::new(self.id)
            }
        }
    };
}
pub(crate) use getter;

// One builder setter for a `set` entry of `object!`; nothing for `get`.
macro_rules! setter {
    (get [$($attr:tt)*] $($rest:tt)*) => {};
    (set [] $marker:ident $name:ident: $value:ty => ($($path:tt)+)) => {
        $crate::canvas::fields::setter!(set [
            #[doc = concat!("Set `", stringify!($name), "`: a fixed value, or a signal, computed value or property for it to follow.")]
        ] $marker $name: $value => ($($path)+));
    };
    (set [$($attr:tt)+] $marker:ident $name:ident: $value:ty => ($($path:tt)+)) => {
        impl<M: $crate::canvas::Model2d> $crate::canvas::Object<$marker, M> {
            $($attr)+
            pub fn $name(self, value: impl Into<$crate::Input<M, $value>>) -> Self {
                self.property(
                    value,
                    motiongfx::path!($crate::canvas::Spawn::<$marker>.kind.$($path)+),
                    |handle| handle.$name().into(),
                )
            }
        }
    };
}
pub(crate) use setter;
