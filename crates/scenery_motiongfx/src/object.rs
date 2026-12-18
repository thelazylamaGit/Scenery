//! [`ObjectDefinition`]: an object's initial state plus the bindings its
//! reactive inputs need, shared by model crates' object builders.
use crate::{Input, Property, Scene, World};
use motiongfx::prelude::{Path, SubjectSource, ThreadSafe};
use motiongfx::subject::SubjectId;
use scenery_2d::{Insert, NodeId};
use std::sync::Arc;

// Wires one field of a newly added object, for example by binding it to a
// signal. Shared so a cloned definition can register it again.
type Register<T, M> = Arc<
    dyn Fn(&mut Scene<M>, <T as Insert<Scene<M>>>::Output)
        + Send
        + Sync,
>;
/// An object being described: its initial state, plus how to bind any
/// fields set from signals or computed values once it is added to a scene.
///
/// Model crates wrap this in their own builder type (such as
/// [`canvas::Object`](crate::canvas::Object)) to add methods like
/// `.fill(..)`.
pub struct ObjectDefinition<T: Insert<Scene<M>>, M> {
    state: T,
    // What to run once the object is added, in order: each field's
    // binding, keyed by the field so setting it again replaces it, and
    // unkeyed steps such as adding children.
    bindings: Vec<(
        Option<motiongfx::field_path::field::UntypedField>,
        Register<T, M>,
    )>,
}
impl<T: Insert<Scene<M>>, M> std::fmt::Debug
    for ObjectDefinition<T, M>
{
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("ObjectDefinition")
            .field("bindings", &self.bindings.len())
            .finish_non_exhaustive()
    }
}
impl<T: Insert<Scene<M>> + Clone, M> Clone
    for ObjectDefinition<T, M>
{
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            bindings: self.bindings.clone(),
        }
    }
}
impl<T: Insert<Scene<M>>, M: 'static> ObjectDefinition<T, M> {
    /// Start from `state`, with no fields bound.
    pub fn new(state: T) -> Self {
        Self {
            state,
            bindings: Vec::new(),
        }
    }
    /// The state being built, as it will be when added.
    pub fn state(&self) -> &T {
        &self.state
    }
    /// The state being built, mutably. Writing a field here sets its
    /// initial value only: a binding that a setter registered for the same
    /// field still applies. Use [`property`](Self::property) to replace a
    /// field's input.
    pub fn state_mut(&mut self) -> &mut T {
        &mut self.state
    }
    pub(crate) fn is_bound(
        &self,
        field: motiongfx::field_path::field::UntypedField,
    ) -> bool {
        self.bindings.iter().any(|(key, _)| *key == Some(field))
    }

    /// Run `register` with the scene and the object's handle when the
    /// object is added, for example to bind a field to a signal. Replaces
    /// any earlier hook for `field`; each added copy of the definition runs
    /// it once.
    pub fn on_insert(
        &mut self,
        field: motiongfx::field_path::field::UntypedField,
        register: impl Fn(&mut Scene<M>, T::Output)
        + Send
        + Sync
        + 'static,
    ) {
        self.bindings
            .retain(|(previous, _)| *previous != Some(field));
        self.bindings.push((Some(field), Arc::new(register)));
    }
    /// Run `step` with the scene and the object's handle each time the
    /// object is added, after the steps added before it; for example to
    /// add other objects under it.
    pub fn after_insert(
        &mut self,
        step: impl Fn(&mut Scene<M>, T::Output) + Send + Sync + 'static,
    ) {
        self.bindings.push((None, Arc::new(step)));
    }
    /// Set the field at `path` from `value`. A fixed value becomes initial
    /// state; a signal, computed value or property binds the field when the
    /// object is added, through the property `target` returns for its
    /// handle. Setting a field again replaces the earlier input.
    ///
    /// The target's state `S` may differ from `T`: a builder can hold
    /// several parts of an object that the model stores apart, such as a
    /// shape and its transform.
    pub fn property<I, S, V>(
        mut self,
        value: Input<M, V>,
        path: Path<T, V>,
        target: impl Fn(T::Output) -> Property<I, S, V> + ThreadSafe,
    ) -> Self
    where
        T: 'static,
        T::Output: Copy,
        I: SubjectId,
        S: 'static,
        V: Clone + PartialEq + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        if let Input::Fixed(value) = value {
            self.bindings.retain(|(previous, _)| {
                *previous != Some(path.field.untyped())
            });
            *path.lens.get_mut(&mut self.state) = value;
        } else {
            self.on_insert(
                path.field.untyped(),
                move |scene, handle| {
                    scene.bind(
                        target(handle),
                        value.clone(),
                        std::convert::identity,
                    );
                },
            );
        }
        self
    }
}
impl<T: Insert<Scene<M>>, M: 'static> Insert<Scene<M>>
    for ObjectDefinition<T, M>
where
    T::Output: Copy + ThreadSafe,
{
    type Output = T::Output;
    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Self::Output {
        let handle = self.state.insert(scene, parent);
        for (_, register) in self.bindings {
            register(scene, handle);
        }
        handle
    }
}
