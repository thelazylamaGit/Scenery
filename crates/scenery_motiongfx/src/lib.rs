//! Scene authoring for MotionGfx: scenes, animations and bindings over any
//! object model, and [`canvas`], the 2D objects of a `scenery_2d` world.
//!
//! Add objects to a [`Scene`], describe [`Animation`]s as values (combined
//! with [`chain`], [`all`], [`any`], [`flow`], [`wait`], [`marker`] and
//! [`event`]), then
//! [`Scene::compile`] them into a [`CompiledScene`] that can be sampled at
//! any time. [`signal`]s and [`computed()`] values drive object fields that
//! follow other values. A model supplies the objects; [`canvas`] has a
//! complete 2D example.
#![warn(missing_docs)]

#[cfg(feature = "audio")]
pub mod audio;
pub mod canvas;

use motiongfx::prelude::*;
use motiongfx::subject::SubjectId;
use std::ops::{Add, Mul};
use std::time::Duration;

mod animation;
mod background;
pub use background::{Background, BackgroundId, BackgroundProperty};
pub mod bindings;
mod input;
pub use animation::{
    Animation, AnimationError, AnimationErrorKind, MarkerName,
    ReturnKey, Step, Timing, all, any, chain, event, flow,
    lower_change, lower_return, marker, wait,
};
mod macros;
mod object;
mod scene;
pub use input::{Input, PreparedInput};
pub use object::ObjectDefinition;
/// What `scene.add(..)` and `scene.add_to(..)` accept: an object
/// description, a component, or an array or tuple of them.
pub use scenery_2d::Insert;
mod values;
pub use scene::{
    BindMutTargets, BindMutWriter, CompileContext, CompileError,
    CompiledScene, Event, Scene, World, WorldObject,
};
pub use values::SampleTime;
mod signals;
mod simulation;
pub use simulation::Simulated;
mod source;
pub mod spring;
mod target;
pub use bindings::{
    BindingDependency, BindingError, BindingPlan, BindingSource,
    PreparedBindings,
};
pub use signals::{
    Signal, SignalId, SignalValues, SignalWorld, signal,
};
pub use source::{Computed, Source, computed};
pub use spring::{
    Spring, SpringCurve, SpringError, SpringSample, SpringValue,
};
pub use target::{Field, Target};

/// Duration and ease for changes that don't set their own; see
/// [`Scene::defaults`].
#[derive(Clone, Copy)]
pub(crate) struct AnimationDefaults {
    pub(crate) duration: Duration,
    pub(crate) ease: EaseFn,
}

impl Default for AnimationDefaults {
    fn default() -> Self {
        Self {
            duration: s(1),
            ease: smooth,
        }
    }
}

/// Manim's default easing: a sigmoid curve, rescaled to run exactly from
/// 0 to 1. The default ease for every scene.
pub fn smooth(t: f32) -> f32 {
    let error = 1.0 / (1.0 + 5.0_f32.exp());
    let sigmoid = 1.0 / (1.0 + (-10.0 * (t - 0.5)).exp());
    ((sigmoid - error) / (1.0 - 2.0 * error)).clamp(0.0, 1.0)
}

/// One field of one object, such as a circle's radius: the object's ID,
/// the path to the field, and how the field interpolates.
///
/// Built-in objects return the more compact [`Target`] from their handles;
/// use `Property` for fields chosen at runtime or custom models.
pub struct Property<I, S, T> {
    id: I,
    path: Path<S, T>,
    interp: Interp<T>,
}

/// How a property moves from its start value to its target.
pub(crate) enum Interp<T> {
    /// Along the value type's interpolation. Can spring.
    Smooth(InterpFn<T>),
    /// Jumps to the target at the end of the change (text, caps/joins),
    /// so it cannot spring.
    Discrete,
}
impl<T> Copy for Interp<T> {}
impl<T> Clone for Interp<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Clone> Interp<T> {
    pub(crate) fn function(self) -> InterpFn<T> {
        match self {
            Self::Smooth(interp) => interp,
            Self::Discrete => jump,
        }
    }
}
fn jump<T: Clone>(start: &T, end: &T, progress: f32) -> T {
    if progress < 1.0 {
        start.clone()
    } else {
        end.clone()
    }
}

/// Shows the object ID and whether the property is discrete.
impl<I: std::fmt::Debug, S, T> std::fmt::Debug for Property<I, S, T> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        let discrete = matches!(self.interp, Interp::Discrete);
        f.debug_struct("Property")
            .field("id", &self.id)
            .field("discrete", &discrete)
            .finish_non_exhaustive()
    }
}
impl<I: Copy, S, T> Copy for Property<I, S, T> {}
impl<I: Copy, S, T> Clone for Property<I, S, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<I: Copy, S, T> Property<I, S, T> {
    /// The field at `path` of object `id`, interpolated smoothly.
    pub fn new<M>(id: I, path: Path<S, T>) -> Self
    where
        T: Interpolation<M>,
    {
        Self {
            id,
            path,
            interp: Interp::Smooth(T::interp),
        }
    }

    /// The field at `path` of object `id`, which jumps to its new value at
    /// the end of a change; for text and other values that can't blend.
    /// Discrete properties can't spring.
    pub fn discrete(id: I, path: Path<S, T>) -> Self
    where
        T: Clone,
    {
        Self {
            id,
            path,
            interp: Interp::Discrete,
        }
    }
}

/// Animating the property. Each method returns an [`Animation`]; `M`, the
/// scene's model, is inferred from where the animation is used.
impl<I, S, T> Property<I, S, T>
where
    I: SubjectId,
    S: Clone + ThreadSafe,
    T: Clone + ThreadSafe,
{
    /// Animate to a target calculated from the value at the change's
    /// start. Runs once while compiling, never per frame.
    #[track_caller]
    pub fn to_with<M: 'static>(
        self,
        target: impl Fn(&T) -> T + Clone + ThreadSafe,
    ) -> Animation<M>
    where
        World<M>: SubjectSource<I, S>,
    {
        animation::change(
            self,
            crate::animation::Change::With(target),
        )
    }

    /// Animate to `value`.
    #[track_caller]
    pub fn to<M: 'static>(self, value: impl Into<T>) -> Animation<M>
    where
        World<M>: SubjectSource<I, S>,
    {
        animation::change::<M, _, crate::animation::NoCalculation<T>>(
            self,
            crate::animation::Change::To(value.into()),
        )
    }

    /// Animate from `start` to the value at the change's start: an
    /// entrance. If this is the property's first change in time, it holds
    /// `start` from the beginning of the scene, so an object can wait
    /// hidden or out of place for its turn.
    #[track_caller]
    pub fn from<M: 'static>(self, start: impl Into<T>) -> Animation<M>
    where
        World<M>: SubjectSource<I, S>,
    {
        animation::change::<M, _, crate::animation::NoCalculation<T>>(
            self,
            crate::animation::Change::From(start.into()),
        )
    }

    /// Replace the value instantly at the point where this is scheduled.
    #[track_caller]
    pub fn set<M: 'static>(self, value: impl Into<T>) -> Animation<M>
    where
        World<M>: SubjectSource<I, S>,
    {
        self.to(value).over(Duration::ZERO)
    }

    /// Animate by adding `delta` to the value at the change's start.
    #[track_caller]
    pub fn offset<M: 'static, D>(self, delta: D) -> Animation<M>
    where
        T: Add<D, Output = T>,
        D: Copy + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        self.to_with(move |previous: &T| previous.clone() + delta)
    }

    /// Animate by multiplying the value at the change's start by `factor`.
    #[track_caller]
    pub fn multiply<M: 'static, D>(self, factor: D) -> Animation<M>
    where
        T: Mul<D, Output = T>,
        D: Copy + ThreadSafe,
        World<M>: SubjectSource<I, S>,
    {
        self.to_with(move |previous: &T| previous.clone() * factor)
    }
}

impl<I, S, T> Property<I, S, T> {
    /// The property's value in `world`, if its object is there.
    pub(crate) fn get<'w, W: SubjectSource<I, S>>(
        &self,
        world: &'w W,
    ) -> Option<&'w T>
    where
        I: SubjectId,
        S: 'static,
    {
        world
            .get_source(self.id)
            .map(|source| self.path.lens.get_ref(source))
    }
    /// The ID of the property's object.
    pub(crate) fn id(&self) -> I
    where
        I: Copy,
    {
        self.id
    }
    /// A value calculated from this property, for other objects to follow.
    pub fn map<W: 'static, U, F>(
        &self,
        calculate: F,
    ) -> Computed<W, U>
    where
        Self: Source<W>,
        U: Clone + PartialEq + ThreadSafe,
        F: Fn(<Self as Source<W>>::Value) -> U + ThreadSafe,
    {
        Computed::new(self, calculate)
    }
}
