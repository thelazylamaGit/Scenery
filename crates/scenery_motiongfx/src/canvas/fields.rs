//! Field markers, which name the type of each field a handle returns, such
//! as `Target<Id<scenery_2d::Circle>, scenery_2d::Circle, f64,
//! circle::radius::Marker>` for `circle.radius()`. Declared next to each
//! object, from one list per object.

pub use super::camera::fields as camera;
pub use super::chevron::fields as chevron;
pub use super::circle::fields as circle;
pub use super::group::fields as group;
#[cfg(feature = "layout")]
pub use super::layout::fields as layout;
pub use super::line::fields as line;
#[cfg(feature = "math")]
pub use super::math::fields as math;
pub use super::node::fields as node;
pub use super::path::fields as path;
pub use super::rectangle::fields as rectangle;
pub use super::shadow::fields as shadow;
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
// handle getter, for fields set through another setter, such as `width`
// through `size`. Doc comments on a `set` entry replace the setter's
// default docs. `new` fields interpolate; `discrete` ones jump.
//
// The optional `[..]` lists the fields the kind shares with others, which
// generic code reaches through traits: `fill` (`Fillable`), `gradient`,
// `stroke` (`Strokable`, and the setter `.stroke(color, width)`) and
// `stroke_options` (`line_cap` and `line_join`) and `shadow`
// (`Shadowed`). Each adds its fields,
// setters and trait impl, so a kind can't have one without the others.
//
// It also gives the kind's handle a getter for each field of its own.
macro_rules! object {
    ($marker:ident, $kind:ident $([$($shared:ident),* $(,)?])?;
        $($(#[$attr:meta])* $set:ident $name:ident: $value:ty => $method:ident($($path:tt)+);)*) => {
        #[doc = concat!("The animatable fields of [`", stringify!($marker), "`]s.")]
        pub mod fields {
            #[allow(unused_imports, reason = "used by some fields only")]
            use super::*;
            $crate::canvas::node::markers!($kind;
                $($name: $value => $method($kind.$($path)+);)*);
            $($($crate::canvas::fields::shared!(@markers $shared $kind);)*)?
        }
        $($crate::canvas::fields::setter!($set [$(#[$attr])*] $marker $name: $value => ($($path)+));)*
        $($crate::canvas::fields::getter!($marker $kind $name: $value);)*
        $($($crate::canvas::fields::shared!(@impls $shared $marker $kind);)*)?
    };
}
pub(crate) use object;

// The fields of one shared group in `object!`'s `[..]`: `@markers` declares
// them inside the kind's `fields` module, `@impls` adds the setters, the
// trait impl and any getters no trait provides.
macro_rules! shared {
    (@markers fill $kind:ident) => {
        $crate::canvas::node::markers!($kind;
            fill: $crate::canvas::Color => new($kind.fill););
    };
    (@impls fill $marker:ident $kind:ident) => {
        $crate::canvas::fields::setter!(set [] $marker fill: $crate::canvas::Color => (fill));
        impl $crate::canvas::Fillable for $marker {
            type Fill = fields::fill::Marker;
        }
    };
    // Stored per node, so its marker is every node's.
    (@markers gradient $kind:ident) => {};
    (@impls gradient $marker:ident $kind:ident) => {
        impl<M: $crate::canvas::Model2d> $crate::canvas::Object<$marker, M> {
            /// Fill with a gradient instead of the fill colour: a
            /// [`Gradient`](crate::canvas::Gradient), `None` for the colour
            /// again, or a source to follow. Its points are in the object's
            /// own canvas units, y up, with its position at the origin, so
            /// it moves, turns and scales with the object.
            pub fn gradient(
                self,
                gradient: impl Into<$crate::Input<M, Option<std::sync::Arc<$crate::canvas::Gradient>>>>,
            ) -> Self {
                self.fill_gradient(gradient.into())
            }
        }
        impl $crate::canvas::Handle<$marker> {
            /// The object's gradient, to set (`.set(..)`) or for other
            /// objects to follow.
            pub fn gradient(
                self,
            ) -> $crate::Target<
                scenery_2d::NodeId,
                Option<std::sync::Arc<$crate::canvas::Gradient>>,
                Option<std::sync::Arc<$crate::canvas::Gradient>>,
                $crate::canvas::fields::node::gradient::Marker,
            > {
                $crate::Target::new(self.id.into())
            }
        }
    };
    // Stored per node, with every shadowed kind's markers.
    (@markers shadow $kind:ident) => {};
    (@impls shadow $marker:ident $kind:ident) => {
        impl $crate::canvas::Shadowed for $marker {}
    };
    (@markers stroke $kind:ident) => {
        $crate::canvas::node::markers!($kind;
            stroke: $crate::canvas::Color => new($kind.stroke);
            stroke_width: f64 => new($kind.stroke_width););
    };
    (@impls stroke $marker:ident $kind:ident) => {
        $crate::canvas::fields::setter!(set [] $marker stroke_width: f64 => (stroke_width));
        impl<M: $crate::canvas::Model2d> $crate::canvas::Object<$marker, M> {
            /// Set the outline colour and width (fixed values or sources).
            pub fn stroke(
                self,
                color: impl Into<$crate::Input<M, $crate::canvas::Color>>,
                width: impl Into<$crate::Input<M, f64>>,
            ) -> Self {
                self.property(
                    color,
                    motiongfx::path!($crate::canvas::Spawn::<$marker>.kind.stroke),
                    |handle| handle.stroke().into(),
                )
                .stroke_width(width)
            }
        }
        impl $crate::canvas::Strokable for $marker {
            type Stroke = fields::stroke::Marker;
            type StrokeWidth = fields::stroke_width::Marker;
        }
    };
    (@markers stroke_options $kind:ident) => {
        $crate::canvas::node::markers!($kind;
            line_cap: $crate::canvas::Cap => discrete($kind.line_cap);
            line_join: $crate::canvas::Join => discrete($kind.line_join););
    };
    (@impls stroke_options $marker:ident $kind:ident) => {
        $crate::canvas::fields::setter!(set [
            /// How open stroke ends and dash ends are drawn: butt, square
            /// or round (the default). Closed outlines have no ends.
        ] $marker line_cap: $crate::canvas::Cap => (line_cap));
        $crate::canvas::fields::setter!(set [
            /// How stroke corners are drawn: miter, bevel or round (the
            /// default). The fill keeps its sharp corners.
        ] $marker line_join: $crate::canvas::Join => (line_join));
        $crate::canvas::fields::getter!($marker $kind line_cap: $crate::canvas::Cap);
        $crate::canvas::fields::getter!($marker $kind line_join: $crate::canvas::Join);
    };
}
pub(crate) use shared;

// The handle getter for one field of `object!`.
macro_rules! getter {
    ($marker:ident $kind:ident $name:ident: $value:ty) => {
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
