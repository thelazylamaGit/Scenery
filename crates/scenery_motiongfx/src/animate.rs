//! [`Animate`]: the changes every animatable value shares.
use std::ops::{Add, Mul};
use std::time::Duration;

use motiongfx::prelude::ThreadSafe;

use crate::Animation;
use crate::animation::{Change, NoCalculation};

/// Changing a value over time: an object's field ([`Property`],
/// [`Target`]), a text selection's field or a [`Signal`]. Each method
/// returns an [`Animation`] of the scene's model `M`, inferred from where
/// it is used; time it with `.over(..)` and `.ease(..)`.
///
/// In the preludes, so `circle.radius().to(20.0)` needs no other import.
/// Generic code can take any value of one type:
///
/// ```
/// use scenery_motiongfx::canvas::prelude::*;
///
/// /// Overshoot by a tenth, then settle back.
/// fn pulse<M: 'static>(
///     value: impl Animate<M, Value = f64> + Clone,
/// ) -> scenery_motiongfx::Animation<M> {
///     chain([value.clone().multiply(1.1), value.multiply(1.0 / 1.1)])
/// }
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(10.0));
/// let progress = signal(0.0);
/// scene.compile([pulse(dot.radius()), pulse(&progress)]);
/// ```
///
/// [`Property`]: crate::Property
/// [`Target`]: crate::Target
/// [`Signal`]: crate::Signal
pub trait Animate<M: 'static>: Sized + sealed::Build<M> {
    /// Animate to a target calculated from the value at the change's
    /// start. Runs once while compiling, never per frame.
    #[track_caller]
    fn to_with(
        self,
        target: impl Fn(&Self::Value) -> Self::Value + Clone + ThreadSafe,
    ) -> Animation<M> {
        self.build(Change::With(target))
    }

    /// Animate to `value`.
    #[track_caller]
    fn to(self, value: impl Into<Self::Value>) -> Animation<M> {
        self.build::<NoCalculation<Self::Value>>(Change::To(
            value.into(),
        ))
    }

    /// Animate from `start` to the value at the change's start: an
    /// entrance. If this is the value's first change in time, it holds
    /// `start` from the beginning of the scene, so an object can wait
    /// hidden or out of place for its turn.
    #[track_caller]
    fn from(self, start: impl Into<Self::Value>) -> Animation<M> {
        self.build::<NoCalculation<Self::Value>>(Change::From(
            start.into(),
        ))
    }

    /// Replace the value instantly at the point where this is scheduled.
    #[track_caller]
    fn set(self, value: impl Into<Self::Value>) -> Animation<M> {
        self.to(value).over(Duration::ZERO)
    }

    /// Animate by adding `delta` to the value at the change's start.
    #[track_caller]
    fn offset<D>(self, delta: D) -> Animation<M>
    where
        Self::Value: Add<D, Output = Self::Value>,
        D: Copy + ThreadSafe,
    {
        self.to_with(move |previous: &Self::Value| {
            previous.clone() + delta
        })
    }

    /// Animate by multiplying the value at the change's start by
    /// `factor`.
    #[track_caller]
    fn multiply<D>(self, factor: D) -> Animation<M>
    where
        Self::Value: Mul<D, Output = Self::Value>,
        D: Copy + ThreadSafe,
    {
        self.to_with(move |previous: &Self::Value| {
            previous.clone() * factor
        })
    }
}

impl<M: 'static, A: sealed::Build<M>> Animate<M> for A {}

pub(crate) mod sealed {
    use motiongfx::prelude::ThreadSafe;

    use crate::Animation;
    use crate::animation::Change;

    /// How an animatable value turns a [`Change`] into an animation: the
    /// one thing each kind of value does its own way. Sealed, so the
    /// changes [`Animate`](super::Animate) offers stay this crate's.
    pub trait Build<M> {
        /// The type of the value.
        type Value: Clone + ThreadSafe;

        /// The animation of `change`.
        #[track_caller]
        fn build<A>(
            self,
            change: Change<Self::Value, A>,
        ) -> Animation<M>
        where
            A: Fn(&Self::Value) -> Self::Value + Clone + ThreadSafe;
    }
}
