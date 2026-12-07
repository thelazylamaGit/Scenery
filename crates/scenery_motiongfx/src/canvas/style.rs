//! Styles: reusable sets of builder settings, such as
//! [`TextStyle`](super::TextStyle).
use super::{Model2d, Node2d, Object};

/// A style that can be applied to objects of type `T` with `.style(..)`.
pub trait ApplyStyle<T: Node2d, M: Model2d> {
    /// Set the style's fields on `object`, as if its setters were called.
    fn apply(&self, object: Object<T, M>) -> Object<T, M>;
}

impl<T: Node2d, M: Model2d> Object<T, M> {
    /// Apply the fields set in `style`. Later setters or styles override
    /// earlier ones, as if each setter were called here.
    ///
    /// ```
    /// use motiongfx::prelude::s;
    /// use scenery_motiongfx::canvas::{Scene, Text, TextStyle};
    /// use scenery_motiongfx::Animate;
    /// use scenery_motiongfx::signal;
    ///
    /// let size = signal(24.0);
    /// let labels = TextStyle::new().font_size(&size);
    /// let mut scene = Scene::new();
    /// let title = scene.add(Text::new("Title").style(&labels));
    /// let mut compiled = scene.compile([size.to(48.0)]);
    /// compiled.sample(s(1));
    /// assert_eq!(compiled[title.font_size()], 48.0);
    /// ```
    ///
    /// Incompatible styles fail at compile time:
    ///
    /// ```compile_fail
    /// use scenery_motiongfx::canvas::{Circle, Scene, TextStyle};
    /// let mut scene = Scene::new();
    /// scene.add(Circle::new(10.0).style(&TextStyle::new()));
    /// ```
    pub fn style(self, style: &impl ApplyStyle<T, M>) -> Self {
        style.apply(self)
    }
}

// Generates a style type whose setters mirror an object's, and applies
// them through the object's own setters.
macro_rules! partial_style {
    ($marker:ident, $style:ident; $($field:ident: $value:ty),* $(,)?) => {
        /// Reusable settings to apply with `.style(..)`; only the fields
        /// you set are applied. Values can be fixed or follow signals, so
        /// animating a shared signal changes every object using it.
        /// Changing a style afterwards doesn't change objects already built
        /// with it.
        pub struct $style<M: $crate::canvas::Model2d = scenery_2d::World> {
            $($field: Option<$crate::Input<M, $value>>,)*
        }
        impl<M: $crate::canvas::Model2d> Default for $style<M> {
            fn default() -> Self {
                Self { $($field: None,)* }
            }
        }
        impl<M: $crate::canvas::Model2d> ::std::fmt::Debug for $style<M> {
            fn fmt(
                &self,
                f: &mut ::std::fmt::Formatter<'_>,
            ) -> ::std::fmt::Result {
                f.debug_struct(stringify!($style))
                    $(.field(stringify!($field), &self.$field))*
                    .finish()
            }
        }
        impl<M: $crate::canvas::Model2d> Clone for $style<M> {
            fn clone(&self) -> Self {
                Self { $($field: self.$field.clone(),)* }
            }
        }
        impl<M: $crate::canvas::Model2d> $style<M> {
            pub(super) fn is_fixed(&self) -> bool {
                true $(&& self.$field.as_ref().is_none_or(|input| input.as_fixed().is_some()))*
            }
            /// A style with no fields set.
            pub fn new() -> Self {
                Self::default()
            }
            $(
            #[doc = concat!("Set `", stringify!($field), "` (fixed, or a source to follow).")]
            pub fn $field(mut self, value: impl Into<$crate::Input<M, $value>>) -> Self {
                self.$field = Some(value.into());
                self
            }
            )*
        }
        impl<M: $crate::canvas::Model2d>
            $crate::canvas::ApplyStyle<$marker, M> for $style<M>
        {
            fn apply(
                &self,
                mut object: $crate::canvas::Object<$marker, M>,
            ) -> $crate::canvas::Object<$marker, M> {
                $(if let Some(value) = &self.$field {
                    object = object.$field(value.clone());
                })*
                object
            }
        }
    };
}
pub(crate) use partial_style;
