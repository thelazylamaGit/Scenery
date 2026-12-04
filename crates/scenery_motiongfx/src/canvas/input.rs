//! Conversions into [`Input`] for 2D values: tuples as points and sizes,
//! strings as text, arrays as dash patterns; and from simulations.
use super::{Point, Size, Vec2};
use crate::{Computed, Input, Signal, Simulated, World};
use motiongfx::prelude::ThreadSafe;
use std::sync::Arc;

impl<M: 'static, T: Clone + PartialEq + ThreadSafe> From<Simulated<T>>
    for Input<M, T>
{
    fn from(value: Simulated<T>) -> Self {
        Self::mapped(value, std::convert::identity)
    }
}
impl<M: 'static, T: Clone + PartialEq + ThreadSafe>
    From<&Simulated<T>> for Input<M, T>
{
    fn from(value: &Simulated<T>) -> Self {
        (*value).into()
    }
}

impl<M: 'static> From<(f64, f64)> for Input<M, Point> {
    fn from(value: (f64, f64)) -> Self {
        Self::Fixed(value.into())
    }
}
impl<M: 'static> From<Vec2> for Input<M, Point> {
    fn from(value: Vec2) -> Self {
        Self::Fixed(value.to_point())
    }
}
impl<M: 'static> From<(f64, f64)> for Input<M, Size> {
    fn from(value: (f64, f64)) -> Self {
        Self::Fixed(value.into())
    }
}
impl<M: 'static> From<&str> for Input<M, Arc<str>> {
    fn from(value: &str) -> Self {
        Self::Fixed(value.into())
    }
}
impl<M: 'static> From<String> for Input<M, Arc<str>> {
    fn from(value: String) -> Self {
        Self::Fixed(value.into())
    }
}
impl<M: 'static, const N: usize> From<[f64; N]>
    for Input<M, Arc<[f64]>>
{
    fn from(value: [f64; N]) -> Self {
        Self::Fixed(Arc::from(value))
    }
}
impl<M: 'static> From<Vec<f64>> for Input<M, Arc<[f64]>> {
    fn from(value: Vec<f64>) -> Self {
        Self::Fixed(value.into())
    }
}
impl<M: 'static> From<Computed<World<M>, (f64, f64)>>
    for Input<M, Point>
{
    fn from(value: Computed<World<M>, (f64, f64)>) -> Self {
        Self::mapped(value, Point::from)
    }
}
impl<M: 'static> From<&Computed<World<M>, (f64, f64)>>
    for Input<M, Point>
{
    fn from(value: &Computed<World<M>, (f64, f64)>) -> Self {
        Self::mapped(value.clone(), Point::from)
    }
}
impl<M: 'static> From<Signal<(f64, f64)>> for Input<M, Point> {
    fn from(value: Signal<(f64, f64)>) -> Self {
        Self::mapped(value, Point::from)
    }
}
impl<M: 'static> From<&Signal<(f64, f64)>> for Input<M, Point> {
    fn from(value: &Signal<(f64, f64)>) -> Self {
        Self::mapped(value.clone(), Point::from)
    }
}
