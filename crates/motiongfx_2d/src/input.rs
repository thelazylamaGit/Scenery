//! [`Input`]: what 2D builder setters accept.
use crate::{
    Canvas, Computed, Model2d, Point, Signal, Size, Vec2, World,
};
use motiongfx::prelude::{SubjectSource, ThreadSafe};
use motiongfx::subject::SubjectId;
use scenery_motiongfx::{BindingPlan, Property, Simulated, Source};
use std::sync::Arc;
/// A value for a builder setter: fixed (`10.0`, `(1.0, 2.0)`, a colour)
/// or a source to follow (`&signal`, a computed value or another object's
/// property). Setters take `impl Into<Input<..>>`, so you rarely name it.
pub struct Input<T, M = Canvas>(
    pub(crate) scenery_motiongfx::Input<M, T>,
);
impl<M> From<f64> for Input<crate::FontWeight, M> {
    fn from(value: f64) -> Self {
        Self::fixed(value.into())
    }
}
impl<T: Clone, M> Clone for Input<T, M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T, M> Input<T, M> {
    fn fixed(value: T) -> Self {
        Self(scenery_motiongfx::Input::Fixed(value))
    }
    /// The value, if this input is fixed.
    pub fn as_fixed(&self) -> Option<&T> {
        self.0.as_fixed()
    }
}
impl<T: Clone + PartialEq + ThreadSafe, M: Model2d> Input<T, M> {
    fn mapped<S, F>(source: S, convert: F) -> Self
    where
        S: Source<World<M>>,
        F: Fn(S::Value) -> T + ThreadSafe,
    {
        Self(scenery_motiongfx::Input::mapped(source, convert))
    }
}
impl<T, M> From<T> for Input<T, M> {
    fn from(value: T) -> Self {
        Self::fixed(value)
    }
}
impl<T, M> From<Signal<T>> for Input<T, M> {
    fn from(value: Signal<T>) -> Self {
        Self(scenery_motiongfx::Input::Signal(value))
    }
}
impl<T: Clone, M> From<&Signal<T>> for Input<T, M> {
    fn from(value: &Signal<T>) -> Self {
        value.clone().into()
    }
}
impl<T: Clone + PartialEq + ThreadSafe, M: Model2d> From<Simulated<T>>
    for Input<T, M>
{
    fn from(value: Simulated<T>) -> Self {
        Self::mapped(value, std::convert::identity)
    }
}
impl<T: Clone + PartialEq + ThreadSafe, M: Model2d>
    From<&Simulated<T>> for Input<T, M>
{
    fn from(value: &Simulated<T>) -> Self {
        (*value).into()
    }
}
impl<T, M> From<Computed<T, M>> for Input<T, M> {
    fn from(value: Computed<T, M>) -> Self {
        Self(scenery_motiongfx::Input::Computed(value))
    }
}
impl<T, M> From<&Computed<T, M>> for Input<T, M> {
    fn from(value: &Computed<T, M>) -> Self {
        value.clone().into()
    }
}
impl<
    M: Model2d,
    I: SubjectId,
    S: 'static,
    T: Clone + PartialEq + ThreadSafe,
> From<Property<I, S, T>> for Input<T, M>
where
    World<M>: SubjectSource<I, S>,
{
    fn from(value: Property<I, S, T>) -> Self {
        Self::mapped(value, std::convert::identity)
    }
}
impl<T: Clone + PartialEq + ThreadSafe, M: Model2d> Source<World<M>>
    for Input<T, M>
{
    type Value = T;
    type Owned = Self;
    type Prepared = scenery_motiongfx::PreparedInput<M, T>;
    fn owned(&self) -> Self {
        self.clone()
    }
    fn register(
        &self,
        world: &mut World<M>,
        plan: &mut BindingPlan<World<M>>,
    ) -> Self::Prepared {
        self.0.register(world, plan)
    }
}
impl<M: Model2d> From<(f64, f64)> for Input<Point, M> {
    fn from(value: (f64, f64)) -> Self {
        Self::fixed(value.into())
    }
}
impl<M: Model2d> From<Vec2> for Input<Point, M> {
    fn from(value: Vec2) -> Self {
        Self::fixed(Point::new(value.x, value.y))
    }
}
impl<M: Model2d> From<(f64, f64)> for Input<Size, M> {
    fn from(value: (f64, f64)) -> Self {
        Self::fixed(Size::new(value.0, value.1))
    }
}
impl<M: Model2d> From<&str> for Input<Arc<str>, M> {
    fn from(value: &str) -> Self {
        Self::fixed(value.into())
    }
}
impl<M: Model2d> From<String> for Input<Arc<str>, M> {
    fn from(value: String) -> Self {
        Self::fixed(value.into())
    }
}
impl<M: Model2d, const N: usize> From<[f64; N]>
    for Input<Arc<[f64]>, M>
{
    fn from(value: [f64; N]) -> Self {
        Self::fixed(Arc::from(value))
    }
}
impl<M: Model2d> From<Vec<f64>> for Input<Arc<[f64]>, M> {
    fn from(value: Vec<f64>) -> Self {
        Self::fixed(value.into())
    }
}
impl<M: Model2d> From<Computed<(f64, f64), M>> for Input<Point, M> {
    fn from(value: Computed<(f64, f64), M>) -> Self {
        Self::mapped(value, Point::from)
    }
}
impl<M: Model2d> From<Signal<(f64, f64)>> for Input<Point, M> {
    fn from(value: Signal<(f64, f64)>) -> Self {
        Self::mapped(value, Point::from)
    }
}
impl<M: Model2d> From<&Computed<(f64, f64), M>> for Input<Point, M> {
    fn from(value: &Computed<(f64, f64), M>) -> Self {
        Self::mapped(value, Point::from)
    }
}
impl<M: Model2d> From<&Signal<(f64, f64)>> for Input<Point, M> {
    fn from(value: &Signal<(f64, f64)>) -> Self {
        Self::mapped(value, Point::from)
    }
}

impl<
    M: Model2d,
    I: SubjectId,
    S: 'static,
    T: Clone + PartialEq + ThreadSafe,
    F: scenery_motiongfx::Field<S, T>,
> From<scenery_motiongfx::Target<I, S, T, F>> for Input<T, M>
where
    World<M>: SubjectSource<I, S>,
{
    fn from(value: scenery_motiongfx::Target<I, S, T, F>) -> Self {
        Self::mapped(value, std::convert::identity)
    }
}
