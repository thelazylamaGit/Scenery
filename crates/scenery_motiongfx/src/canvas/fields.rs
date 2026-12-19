//! Field markers, which name the type of each field a handle returns, such
//! as `Target<Id<scenery_2d::Circle>,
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

// Collect leading opt-ins before parsing the field list. One module owns
// all markers, including fields supplied by capabilities.
macro_rules! properties {
    ($node:ident { $($body:tt)* }) => {
        $crate::canvas::fields::properties!(@node $node [] $($body)*);
    };
    (@node $node:ident [$($caps:ident)*] impl $cap:ident; $($rest:tt)*) => {
        $crate::canvas::fields::properties!(@node $node [$($caps)* $cap] $($rest)*);
    };
    (@node $node:ident [$($caps:ident)*] $($fields:tt)*) => {
        #[doc = concat!("The animatable fields of `", stringify!($node), "`.")]
        pub mod fields {
            #[allow(unused_imports)]
            use super::*;
            $($crate::canvas::fields::capability!($node, $caps);)*
            $crate::canvas::fields::descriptors!(node $node; $($fields)*);
        }
    };
}
pub(crate) use properties;

// Declares fields and the methods that return them, from one list.
//
//     descriptors!([ShadowTarget as ShadowId] {
//         Shadow {
//             /// How far its edge blurs.
//             blur: f64,
//             #[custom_method]
//             shadow: Shadow => self,
//         }
//     });
//
// The header says which type gets the methods and which ID finds its data;
// a generic type adds its bound, as `[Handle<T> as NodeId where T: Node2d]`.
// Each block is named after the type the world stores the data in, found by
// that ID, and holds its fields. A field's path in that type is its own name
// unless `=>` gives another; `=> self` is the whole value. So a node's
// opacity, stored as a plain number, is `f64 { opacity: f64 => self }`.
//
// Every field expands to its description, which is what MotionGfx reads,
// writes and animates it by:
//
//     pub mod blur { pub struct Marker; }
//     impl Field for blur::Marker {
//         type State = Shadow;
//         type Value = f64;
//         type Behaviour = ..; // it blends, or switches if `#[discrete]`
//         fn path() -> .. { path!(Shadow.blur) }
//     }
//
// and to the method that returns it, with the field's docs:
//
//     impl ShadowTarget {
//         pub fn blur(self) -> Target<ShadowId, blur::Marker> { .. }
//     }
//
// `#[custom_method]` leaves the method out because it is written by hand:
// `Handle::shadow(index)` needs an argument. The description is the same.
//
// Other headers: none, for internal fields without methods; `[deferred T]`,
// whose methods keep a query to resolve later; and `node T;`, which
// `properties!` uses to add a builder method for each field as well.
macro_rules! descriptors {
    (node $node:ident; $($fields:tt)*) => {
        $crate::canvas::fields::descriptors!([node $node] <$node as $crate::canvas::Node2d>::Kind; $($fields)*);
    };
    ({ $($blocks:tt)+ }) => {
        $crate::canvas::fields::descriptors!([no methods] { $($blocks)+ });
    };
    ($access:tt { $($state:ty { $($fields:tt)* })+ }) => {
        $($crate::canvas::fields::descriptors!($access $state; $($fields)*);)+
    };
    ($access:tt $state:ty; $(
        $(#[$attr:ident $(= $doc:literal)? $(($strategy:ty))?])*
        $name:ident: $value:ty $(=> $first:ident $(.$rest:ident)*)?
    ),* $(,)?) => {
        $(
            $crate::canvas::fields::descriptors!(@method $access []
                [$(#[$attr $(= $doc)? $(($strategy))?])*]
                $state, $name: $value, [$($(#[doc = $doc])?)*] $($first $(.$rest)*)?);
        )*
    };
    // Take `#[custom_method]` out of the attributes the field understands.
    (@method $access:tt [$($kept:tt)*] [#[custom_method] $($rest:tt)*] $($field:tt)+) => {
        $crate::canvas::fields::descriptors!(@method [no methods] [$($kept)*] [$($rest)*] $($field)+);
    };
    (@method $access:tt [$($kept:tt)*] [#$attr:tt $($rest:tt)*] $($field:tt)+) => {
        $crate::canvas::fields::descriptors!(@method $access [$($kept)* #$attr] [$($rest)*] $($field)+);
    };
    (@method $access:tt $attrs:tt [] $($field:tt)+) => {
        $crate::canvas::fields::descriptors!(@path $access $attrs $($field)+);
    };
    (@path $access:tt $attrs:tt $state:ty, $name:ident: $value:ty, $docs:tt) => {
        $crate::canvas::fields::descriptors!(@path $access $attrs $state, $name: $value, $docs $name);
    };
    (@path $access:tt $attrs:tt $state:ty, $name:ident: $value:ty, $docs:tt $($path:tt)+) => {
        $crate::properties!(@marker [pub] $name);
        $crate::properties!(@field $name::Marker, $state, $name: $value, $attrs $($path)+);
        $crate::canvas::fields::descriptors!(@access $access $name: $value, $docs $($path)+);
    };
    (@access [no methods] $($field:tt)*) => {};
    (@access [deferred $handle:ident] $name:ident: $value:ty, [$($docs:tt)*] $($path:tt)+) => {
        impl $handle {
            $($docs)*
            pub fn $name(&self) -> $crate::DeferredTarget<Self, $name::Marker> {
                $crate::DeferredTarget::new(self.clone())
            }
        }
    };
    (@access [node $node:ident] $name:ident: $value:ty, [$($docs:tt)*] $($path:tt)+) => {
        impl $crate::canvas::Handle<$node> {
            #[doc = concat!("The object's `", stringify!($name), "` field.")]
            pub fn $name(self) -> $crate::canvas::fields::KindField<$node, $name::Marker> {
                $crate::Target::new(self.id)
            }
        }
        impl<M: $crate::canvas::Model2d> $crate::canvas::Object<$node, M> {
            #[doc = concat!("Set `", stringify!($name), "` from a value or source.")]
            $($docs)*
            pub fn $name(self, value: impl Into<$crate::Input<M, $value>>) -> Self {
                self.property(value,
                    motiongfx::path!($crate::canvas::Spawn::<$node>.kind.$($path)+),
                    |handle| handle.$name().into())
            }
        }
    };
    // `id()` is the receiver's own ID. Naming the subject's ID picks between
    // a handle's typed ID and its node, which address different storage.
    (@access [$handle:ty as $id:ty $(where $param:ident: $bound:path)?] $name:ident: $value:ty, [$($docs:tt)*] $($path:tt)+) => {
        impl$(<$param: $bound>)? $handle {
            $($docs)*
            pub fn $name(self) -> $crate::Target<$id, $name::Marker> {
                $crate::Target::new(self.id().into())
            }
        }
    };
}
pub(crate) use descriptors;

/// A typed field stored directly on a node's kind.
pub type KindField<T, F> =
    crate::Target<scenery_2d::Id<<T as super::Node2d>::Kind>, F>;

// Shared node storage needs only an opt-in. Inline storage uses the
// same generator as local fields and forwards traits to concrete getters.
macro_rules! capability {
    ($node:ident, Shadowable) => { impl $crate::canvas::Shadowable for $node {} };
    ($node:ident, GradientFillable) => {
        impl $crate::canvas::GradientFillable for $crate::canvas::Handle<$node> {}
    };
    ($node:ident, Fillable) => {
        $crate::canvas::fields::descriptors!(node $node; fill: $crate::canvas::Color);
        impl<M: $crate::canvas::Model2d> $crate::canvas::Fillable<M> for $crate::canvas::Handle<$node> {
            type Fill = $crate::canvas::fields::KindField<$node, fill::Marker>;
            fn fill(&self) -> Self::Fill { Self::fill(*self) }
        }
    };
    ($node:ident, Strokable) => {
        $crate::canvas::fields::descriptors!(node $node;
            stroke_color: $crate::canvas::Color, stroke_width: f64);
        impl<M: $crate::canvas::Model2d> $crate::canvas::Strokable<M> for $crate::canvas::Handle<$node> {
            type StrokeColor = $crate::canvas::fields::KindField<$node, stroke_color::Marker>;
            type StrokeWidth = $crate::canvas::fields::KindField<$node, stroke_width::Marker>;
            fn stroke_color(&self) -> Self::StrokeColor { Self::stroke_color(*self) }
            fn stroke_width(&self) -> Self::StrokeWidth { Self::stroke_width(*self) }
        }
        impl<M: $crate::canvas::Model2d> $crate::canvas::Object<$node, M> {
            /// Set the outline colour and width from values or sources.
            pub fn stroke(self, color: impl Into<$crate::Input<M, $crate::canvas::Color>>,
                width: impl Into<$crate::Input<M, f64>>) -> Self {
                self.stroke_color(color).stroke_width(width)
            }
        }
    };
    ($node:ident, LineCaps) => {
        $crate::canvas::fields::descriptors!(node $node; #[discrete] line_cap: $crate::canvas::Cap);
        impl<M: $crate::canvas::Model2d> $crate::canvas::LineCaps<M> for $crate::canvas::Handle<$node> {
            fn line_cap(&self) -> impl $crate::Animate<M, Value = $crate::canvas::Cap> { Self::line_cap(*self) }
        }
    };
    ($node:ident, LineJoins) => {
        $crate::canvas::fields::descriptors!(node $node; #[discrete] line_join: $crate::canvas::Join);
        impl<M: $crate::canvas::Model2d> $crate::canvas::LineJoins<M> for $crate::canvas::Handle<$node> {
            fn line_join(&self) -> impl $crate::Animate<M, Value = $crate::canvas::Join> { Self::line_join(*self) }
        }
    };
    ($node:ident, $unknown:ident) => {
        compile_error!(concat!("unknown canvas capability: ", stringify!($unknown)));
    };
}
pub(crate) use capability;
