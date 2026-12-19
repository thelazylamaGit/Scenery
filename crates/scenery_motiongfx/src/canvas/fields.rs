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

// Parse once for marker-only subjects, direct and deferred getters, and
// node builders.
macro_rules! descriptors {
    (node $node:ident; $($fields:tt)*) => {
        $crate::canvas::fields::descriptors!([node $node] <$node as $crate::canvas::Node2d>::Kind; $($fields)*);
    };
    // Group a receiver's fields by the type that stores them.
    ($access:tt { $($state:ty { $($fields:tt)* })+ }) => {
        $($crate::canvas::fields::descriptors!($access $state; $($fields)*);)+
    };
    ($access:tt $state:ty; $(
        $(#[$attr:ident $(= $doc:literal)? $(($strategy:ty))?])*
        $name:ident: $value:ty $(=> $first:ident $(.$rest:ident)*)?
    ),* $(,)?) => {
        $(
            $crate::canvas::fields::descriptors!(@path $access $state, $name: $value,
                [$($(#[doc = $doc])?)*]
                [$(#[$attr $(= $doc)? $(($strategy))?])*] $($first $(.$rest)*)?);
        )*
    };
    (@path $access:tt $state:ty, $name:ident: $value:ty, $docs:tt $attrs:tt) => {
        $crate::canvas::fields::descriptors!(@path $access $state, $name: $value, $docs $attrs $name);
    };
    (@path $access:tt $state:ty, $name:ident: $value:ty, $docs:tt $attrs:tt $($path:tt)+) => {
        $crate::properties!(@marker [pub] $name);
        $crate::properties!(@field $name::Marker, $state, $name: $value, $attrs $($path)+);
        $crate::canvas::fields::descriptors!(@access $access $name: $value, $docs $($path)+);
    };
    (@access markers $($field:tt)*) => {};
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
