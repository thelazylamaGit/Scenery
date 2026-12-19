//! Field declarations for handles owned by the caller.

/// The identity used by getters declared with [`properties!`](crate::properties).
pub trait PropertyHandle {
    /// The identifier used to look up the stored object.
    type Id: motiongfx::subject::SubjectId;
    /// Return this object's identifier.
    fn property_id(&self) -> Self::Id;
}

/// Declare typed getters on a local [`PropertyHandle`](crate::PropertyHandle).
///
/// Each field uses its own name as its storage path unless `=>` supplies
/// a relative path. Fields use [`DefaultInterpolation`](crate::DefaultInterpolation)
/// by default. Select a MotionGfx strategy with `#[interpolate(Strategy)]`
/// or switch at the end with `#[discrete]`.
///
/// The generated `fields` module contains a named marker for every getter.
/// Prefix a declaration with `mod other_fields;` to choose another module.
/// Use `pub` before the handle to export getters and markers. The state,
/// value and interpolation types must then be public too.
///
/// # Examples
///
/// ```
/// use scenery_motiongfx::{properties, PropertyHandle, Target};
/// pub struct Meter { level: f64, enabled: bool }
/// pub struct Gauge(u32);
/// impl PropertyHandle for Gauge {
///     type Id = u32;
///     fn property_id(&self) -> u32 { self.0 }
/// }
/// properties!(pub Gauge => Meter {
///     value: f64 => level,
///     #[discrete]
///     enabled: bool,
/// });
/// let level: Target<u32, fields::value::Marker> = Gauge(1).value();
/// ```
///
/// Selecting a strategy without a matching interpolation implementation
/// fails at the declaration.
///
/// ```compile_fail
/// use scenery_motiongfx::{properties, PropertyHandle};
/// struct Missing;
/// struct Meter { level: f64 }
/// struct Gauge;
/// impl PropertyHandle for Gauge {
///     type Id = u32;
///     fn property_id(&self) -> u32 { 1 }
/// }
/// properties!(Gauge => Meter {
///     #[interpolate(Missing)]
///     level: f64,
/// });
/// ```
#[macro_export]
macro_rules! properties {
    (mod $module:ident; $($input:tt)+) => {
        $crate::properties!(@handle $module; $($input)+);
    };
    (@handle $module:ident; pub $($input:tt)+) => {
        $crate::properties!(@declare $module [pub] pub $($input)+);
    };
    (@handle $module:ident; $($input:tt)+) => {
        // A public marker would leak a private state through Field::State.
        $crate::properties!(@declare $module [pub(in super::super)] $($input)+);
    };
    (@declare $module:ident [$marker:vis] $vis:vis $handle:ident => $state:ty {
        $(
            $(#[$attr:ident $(= $doc:literal)? $(($strategy:ty))?])*
            $name:ident: $value:ty $(=> $first:ident $(.$rest:ident)*)?
        ),* $(,)?
    }) => {
        #[doc = concat!("Field markers for `", stringify!($handle), "`.")]
        $vis mod $module {
            $(
                $crate::properties!(@marker [$marker] $name);
            )*
        }
        $(
            $crate::properties!(@field $module::$name::Marker, $state, $name: $value,
                [$(#[$attr $(= $doc)? $(($strategy))?])*] $($first $(.$rest)*)?);
        )*
        impl $handle {
            $(
                #[doc = concat!("The object's `", stringify!($name), "` field.")]
                $($(#[doc = $doc])?)*
                $vis fn $name(&self) -> $crate::Target<
                    <Self as $crate::PropertyHandle>::Id, $module::$name::Marker
                > {
                    $crate::Target::new($crate::PropertyHandle::property_id(self))
                }
            )*
        }
    };
    (@marker [$vis:vis] $name:ident) => {
        #[doc = concat!("The `", stringify!($name), "` field.")]
        pub mod $name {
            #[doc = concat!("Identifies the `", stringify!($name), "` field.")]
            #[derive(Debug)]
            $vis struct Marker;
        }
    };
    (@field $marker:ty, $state:ty, $name:ident: $value:ty, $attrs:tt) => {
        $crate::properties!(@field $marker, $state, $name: $value, $attrs $name);
    };
    (@field $marker:ty, $state:ty, $name:ident: $value:ty, $attrs:tt $($path:tt)+) => {
        impl $crate::Field for $marker {
            type State = $state;
            type Value = $value;
            type Behaviour = $crate::properties!(@behaviour [$value] $attrs);
            fn path() -> $crate::__motiongfx::prelude::Path<Self::State, Self::Value> {
                type Stored = <$marker as $crate::Field>::State;
                $crate::properties!(@path Stored; $($path)+)
            }
        }
    };
    // Some subjects store the entire value directly.
    (@path $root:ident; self) => { $crate::__motiongfx::path!($root) };
    (@path $root:ident; $($path:tt)+) => { $crate::__motiongfx::path!($root.$($path)+) };
    (@behaviour [$value:ty] [#[doc = $doc:literal] $($rest:tt)*]) => {
        $crate::properties!(@behaviour [$value] [$($rest)*])
    };
    (@behaviour [$value:ty] []) => {
        $crate::Continuous<<$value as $crate::DefaultInterpolation>::Marker>
    };
    (@behaviour [$value:ty] [#[discrete]]) => { $crate::Discrete };
    (@behaviour [$value:ty] [#[interpolate($strategy:ty)]]) => {
        $crate::Continuous<$strategy>
    };
    (@behaviour [$value:ty] $attrs:tt) => {
        compile_error!("expected at most one of #[discrete] or #[interpolate(Strategy)]")
    };
    ($handle:ident $($input:tt)*) => {
        $crate::properties!(@handle fields; $handle $($input)*);
    };
}
