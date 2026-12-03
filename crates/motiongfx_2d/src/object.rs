//! Typed model builders delegate common property wiring to authoring.
use crate::{Canvas, Input, Model2d, SceneObject, World};
use motiongfx::prelude::{Path, SubjectSource, ThreadSafe};
use motiongfx::subject::SubjectId;
use scenery_motiongfx::{ObjectDefinition, Property};
/// An object description being built, such as `Circle::new(10.0).fill(..)`.
#[must_use = "an object is only drawn after it is passed to `scene.add(..)`"]
pub struct Object<T: SceneObject<M>, M: Model2d = Canvas>(
    ObjectDefinition<T, M>,
);
impl<T: SceneObject<M> + Clone, M: Model2d> Clone for Object<T, M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: SceneObject<M>, M: Model2d> Object<T, M> {
    pub(crate) fn new(state: T) -> Self {
        Self(ObjectDefinition::new(state))
    }
    /// An object a scene has one of: adding another replaces it.
    pub(crate) fn unique<K: 'static>(state: T) -> Self {
        Self(ObjectDefinition::unique::<K>(state))
    }
    pub(crate) fn insert_with(
        self,
        scene: &mut scenery_motiongfx::Scene<M>,
        insert: impl FnOnce(
            T,
            &mut scenery_motiongfx::Scene<M>,
        ) -> T::Handle,
    ) -> T::Handle
    where
        T::Handle: Copy + ThreadSafe,
    {
        self.0.insert_with(scene, insert)
    }
    pub(crate) fn on_insert(
        &mut self,
        field: motiongfx::field_path::field::UntypedField,
        register: impl Fn(&mut scenery_motiongfx::Scene<M>, T::Handle)
        + Send
        + Sync
        + 'static,
    ) {
        self.0.on_insert(field, register);
    }
    /// The state being built, as it will be when added: the fixed values
    /// set so far, with defaults for the rest.
    pub fn state(&self) -> &T {
        self.0.state()
    }
    /// The state being built, mutably; for fields no setter binds.
    pub(crate) fn state_mut(&mut self) -> &mut T {
        self.0.state_mut()
    }
    pub(crate) fn property<I, V>(
        self,
        value: impl Into<Input<V, M>>,
        path: Path<T, V>,
        target: impl Fn(T::Handle) -> Property<I, T, V> + ThreadSafe,
    ) -> Self
    where
        T: 'static,
        T::Handle: Copy + ThreadSafe,
        I: SubjectId,
        V: Clone + PartialEq + ThreadSafe,
        World<M>: SubjectSource<I, T>,
    {
        Self(self.0.property(value.into().0, path, target))
    }
}
impl<T: SceneObject<M>, M: Model2d> SceneObject<M> for Object<T, M>
where
    T::Handle: Copy + ThreadSafe,
{
    type Handle = T::Handle;
    fn insert_into(
        self,
        scene: &mut scenery_motiongfx::Scene<M>,
    ) -> T::Handle {
        self.0.insert_into(scene)
    }
}
macro_rules! stroke {
    ($state:ident) => {
        impl<M: crate::Model2d> crate::Object<$state, M> {
            /// Set the outline colour and width (fixed values or sources).
            pub fn stroke(
                self,
                color: impl Into<crate::Input<crate::Color, M>>,
                width: impl Into<crate::Input<f64, M>>,
            ) -> Self {
                self.property(
                    color,
                    motiongfx::path!($state.stroke),
                    |handle| handle.stroke().into(),
                )
                .property(
                    width,
                    motiongfx::path!($state.stroke_width),
                    |handle| handle.stroke_width().into(),
                )
            }
        }
    };
}
pub(crate) use stroke;

// Cap and join setters, for shapes whose strokes have ends or corners.
macro_rules! stroke_options {
    ($state:ident) => {
        impl<M: crate::Model2d> crate::Object<$state, M> {
            /// How open stroke ends and dash ends are drawn: butt, square or
            /// round (the default). Closed outlines have no ends.
            pub fn line_cap(
                self,
                value: impl Into<crate::Input<crate::Cap, M>>,
            ) -> Self {
                self.property(
                    value,
                    motiongfx::path!($state.line_cap),
                    |handle| handle.line_cap().into(),
                )
            }
            /// How stroke corners are drawn: miter, bevel or round (the
            /// default). The fill keeps its sharp corners.
            pub fn line_join(
                self,
                value: impl Into<crate::Input<crate::Join, M>>,
            ) -> Self {
                self.property(
                    value,
                    motiongfx::path!($state.line_join),
                    |handle| handle.line_join().into(),
                )
            }
        }
    };
}
pub(crate) use stroke_options;
