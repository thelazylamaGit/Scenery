//! What a slider sets, and which values it can be.

use std::sync::Arc;

use scenery_ui::{Binding, RwSignal, bind, bind_with};

mod sealed {
    /// What one thumb sets: an `f64` or an `f32`.
    pub trait Number: Copy + Into<f64> + 'static {
        /// The one nearest `number`.
        fn nearest(number: f64) -> Self;
    }

    impl Number for f64 {
        fn nearest(number: f64) -> Self {
            number
        }
    }

    impl Number for f32 {
        fn nearest(number: f64) -> Self {
            number as Self
        }
    }

    pub trait Sealed {}

    impl<T: Number> Sealed for T {}

    impl<T: Number, const N: usize> Sealed for [T; N] {}
}

/// What a [`Slider`](super::Slider) can set: a number (`f64` or `f32`), or
/// an array of them from the least to the most, which has a thumb for each.
pub trait SliderValue: Copy + sealed::Sealed + 'static {
    /// How many numbers it is, and so how many thumbs it has.
    const COUNT: usize;

    /// Number `at` of it, from 0.
    ///
    /// # Panics
    ///
    /// If it is an array with no such number.
    fn number(&self, at: usize) -> f64;

    /// This, with `to` for number `at` of it.
    #[doc(hidden)]
    #[must_use]
    fn with(self, at: usize, to: f64) -> Self;
}

impl<T: sealed::Number> SliderValue for T {
    const COUNT: usize = 1;

    fn number(&self, _: usize) -> f64 {
        (*self).into()
    }

    fn with(self, _: usize, to: f64) -> Self {
        T::nearest(to)
    }
}

impl<T: sealed::Number, const N: usize> SliderValue for [T; N] {
    const COUNT: usize = N;

    fn number(&self, at: usize) -> f64 {
        self[at].into()
    }

    fn with(mut self, at: usize, to: f64) -> Self {
        self[at] = T::nearest(to);
        self
    }
}

/// What a slider's value can be given as. What it is decides who may change
/// it, as for every property that is [bindable](scenery_ui::IntoBindable):
///
/// - **a value** is what it starts as;
/// - **a closure** that returns one goes one way. The slider shows what it
///   returns and nothing else, so what a person does shows once
///   [`on_change`](super::SliderBuilder::on_change) has made it so;
/// - **a [`Binding`]**, from [`bind`] or [`bind_with`], goes both ways.
///
/// `M` tells the kinds apart, so callers never name it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be what a slider is set to",
    note = "it takes an `f64`, an `f32` or an array of them, a closure \
            that returns one, or a binding: `bind(signal)`"
)]
pub trait IntoSliderValue<M> {
    /// What the slider sets.
    type Value: SliderValue;

    /// How the slider reads and sets it.
    fn into_binding(self) -> Binding<Self::Value>;
}

/// [`IntoSliderValue`]'s marker for values.
#[derive(Debug)]
pub struct Fixed(());

impl<V: SliderValue + Send + Sync> IntoSliderValue<Fixed> for V {
    type Value = V;

    fn into_binding(self) -> Binding<V> {
        bind(RwSignal::new(self))
    }
}

/// [`IntoSliderValue`]'s marker for closures.
#[derive(Debug)]
pub struct Follows(());

impl<V, F> IntoSliderValue<Follows> for F
where
    V: SliderValue,
    F: Fn() -> V + 'static,
{
    type Value = V;

    fn into_binding(self) -> Binding<V> {
        bind_with(self, |_| {})
    }
}

/// [`IntoSliderValue`]'s marker for bindings.
#[derive(Debug)]
pub struct Bound(());

impl<V: SliderValue> IntoSliderValue<Bound> for Binding<V> {
    type Value = V;

    fn into_binding(self) -> Self {
        self
    }
}

/// Which values between its ends a slider can have.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Step {
    /// Those this far apart, counted from the least, as HTML's `step`. The
    /// most is one only if it is a whole number of steps away.
    By(f64),
    /// All of them: HTML's `step="any"`. The arrow keys go a hundredth of
    /// the way, as in Chrome.
    Any,
    /// These alone, from the least to the most.
    Stops(Arc<[f64]>),
}

impl Default for Step {
    /// Whole numbers from the least, as in HTML.
    fn default() -> Self {
        Self::By(1.0)
    }
}

impl From<f64> for Step {
    fn from(step: f64) -> Self {
        Self::By(step)
    }
}

impl From<Vec<f64>> for Step {
    fn from(mut stops: Vec<f64>) -> Self {
        stops.sort_by(f64::total_cmp);
        Self::Stops(stops.into())
    }
}

impl<const N: usize> From<[f64; N]> for Step {
    fn from(stops: [f64; N]) -> Self {
        Vec::from(stops).into()
    }
}

/// How far a key goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stride {
    One,
    /// Page Up and Page Down.
    Page,
}

/// The ends something is between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub(super) min: f64,
    pub(super) max: f64,
}

impl Span {
    pub(super) fn length(self) -> f64 {
        self.max - self.min
    }

    /// How much of the way from its least to its most `value` is.
    pub(super) fn fraction(self, value: f64) -> f64 {
        let part = (value - self.min) / self.length();
        // It has no length, or isn't known.
        if part.is_nan() {
            0.0
        } else {
            part.clamp(0.0, 1.0)
        }
    }

    /// Whether `value` is in it, but for what adding fractions, or an `f32`,
    /// is off by: 0.2 and a gap of 0.1 have room for 0.3.
    pub(super) fn holds(self, value: f64) -> bool {
        let off = value.abs() * 2.0 * f64::from(f32::EPSILON);
        (self.min - off..=self.max + off).contains(&value)
    }
}

impl Step {
    /// The value nearest `to` that is `within` some part of the slider's
    /// `whole`, if there is one.
    pub(super) fn nearest(
        &self,
        to: f64,
        whole: Span,
        within: Span,
    ) -> Option<f64> {
        if to.is_nan() || within.min > within.max {
            return None;
        }
        let to = to.clamp(within.min, within.max);
        match self {
            Self::By(step) if *step > 0.0 => {
                let steps = ((to - whole.min) / step).round();
                let at = |steps: f64| {
                    tidy(whole.min + steps * step, *step, whole.min)
                };
                [steps, steps - 1.0, steps + 1.0]
                    .map(at)
                    .into_iter()
                    .find(|&value| within.holds(value))
                    .map(|value| value.clamp(whole.min, whole.max))
            }
            Self::By(_) | Self::Any => Some(to),
            Self::Stops(stops) => stops
                .iter()
                .copied()
                .filter(|&stop| within.holds(stop))
                .min_by(|a, b| {
                    (a - to).abs().total_cmp(&(b - to).abs())
                }),
        }
    }

    /// Where the two values `from` go if moved by about `by`: to values
    /// this allows, `within` some part of the slider's `whole`, and as far
    /// apart as they are, if there are any. Of stops, that is as many of
    /// them apart.
    pub(super) fn shift(
        &self,
        from: (f64, f64),
        by: f64,
        whole: Span,
        within: Span,
    ) -> Option<(f64, f64)> {
        let (start, end) = from;
        let to = start + by;
        if let Self::Stops(stops) = self {
            let far = |stop: f64, from: f64| (stop - from).abs();
            let nearest = |from: f64| {
                (0..stops.len()).min_by(|&a, &b| {
                    far(stops[a], from)
                        .total_cmp(&far(stops[b], from))
                })
            };
            let apart = nearest(end)?.saturating_sub(nearest(start)?);
            return stops
                .iter()
                .zip(stops.iter().skip(apart))
                .map(|(&a, &b)| (a, b))
                .filter(|&(a, b)| within.holds(a) && within.holds(b))
                .min_by(|a, b| {
                    far(a.0, to).total_cmp(&far(b.0, to))
                });
        }
        let length = end - start;
        let room = Span {
            min: within.min,
            max: tidy(within.max - length, length, within.max),
        };
        let start = self.nearest(to, whole, room)?;
        Some((start, tidy(start + length, length, start)))
    }

    /// Where a key takes `from`, towards the most or the least; perhaps
    /// not one of its values. As far as in Chrome.
    pub(super) fn along(
        &self,
        from: f64,
        up: bool,
        stride: Stride,
        whole: Span,
    ) -> f64 {
        let tenth = whole.length() / 10.0;
        let by = match (self, stride) {
            (Self::Stops(stops), _) => {
                let count = match stride {
                    Stride::One => 1,
                    Stride::Page => (stops.len() / 10).max(1),
                };
                let mut on = stops.iter().filter(|&&s| s > from);
                let mut back =
                    stops.iter().rev().filter(|&&s| s < from);
                let end = if up { whole.max } else { whole.min };
                let next = if up {
                    on.nth(count - 1)
                } else {
                    back.nth(count - 1)
                };
                return next.copied().unwrap_or(end);
            }
            (Self::By(step), Stride::One) if *step > 0.0 => *step,
            (Self::By(step), Stride::Page) => step.max(tenth),
            (_, Stride::One) => tenth / 10.0,
            (_, Stride::Page) => tenth,
        };
        if up { from + by } else { from - by }
    }
}

/// `value`, a number of `step`s from `min`, without what binary fractions
/// add: 0.3 rather than 0.30000000000000004.
fn tidy(value: f64, step: f64, min: f64) -> f64 {
    let whole = |scale: f64| {
        [step, min].iter().all(|number| {
            let scaled = number * scale;
            (scaled - scaled.round()).abs()
                <= 4.0 * f64::EPSILON * scaled.abs()
        })
    };
    let scale = (0..10).map(|digits| 10_f64.powi(digits));
    match scale.into_iter().find(|&scale| whole(scale)) {
        Some(scale) => (value * scale).round() / scale,
        None => value,
    }
}

/// A mark at a value beside a slider, with a label or without.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// The value it is at.
    pub value: f64,
    /// What is written by it.
    pub label: Option<Arc<str>>,
}

impl From<f64> for Tick {
    fn from(value: f64) -> Self {
        Self { value, label: None }
    }
}

impl<L: Into<Arc<str>>> From<(f64, L)> for Tick {
    fn from((value, label): (f64, L)) -> Self {
        Self {
            value,
            label: Some(label.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Span = Span { min: 0.0, max: 1.0 };

    fn nearest(step: impl Into<Step>, to: f64) -> Option<f64> {
        step.into().nearest(to, WHOLE, WHOLE)
    }

    #[test]
    fn steps_count_from_the_least() {
        let whole = Span {
            min: 1.0,
            max: 10.0,
        };
        let step = Step::By(4.0);
        assert_eq!(step.nearest(6.0, whole, whole), Some(5.0));
        // The most is no whole number of steps away.
        assert_eq!(step.nearest(10.0, whole, whole), Some(9.0));
    }

    #[test]
    fn steps_are_the_numbers_they_look_like() {
        assert_eq!(nearest(0.1, 0.31), Some(0.3));
        assert_eq!(nearest(0.05, 0.149), Some(0.15));
        let third = 1.0 / 3.0;
        assert_eq!(nearest(third, 0.6), Some(2.0 * third));
    }

    #[test]
    fn stops_are_the_only_values() {
        let stops = [1.0, 0.25, 0.5];
        assert_eq!(nearest(stops, 0.4), Some(0.5));
        assert_eq!(nearest(stops, 0.0), Some(0.25));
        let step = Step::from(stops);
        let on = |from, up| step.along(from, up, Stride::One, WHOLE);
        assert_eq!(on(0.25, true), 0.5);
        assert_eq!(on(0.6, false), 0.5);
        assert_eq!(on(1.0, true), 1.0);
    }

    #[test]
    fn what_has_no_value_there_has_none() {
        let gap = Span {
            min: 0.55,
            max: 0.65,
        };
        assert_eq!(Step::By(0.5).nearest(0.6, WHOLE, gap), None);
        assert_eq!(Step::By(0.1).nearest(0.6, WHOLE, gap), Some(0.6));
        let none = Span { min: 0.6, max: 0.4 };
        assert_eq!(Step::Any.nearest(0.5, WHOLE, none), None);
        assert_eq!(Step::Any.nearest(f64::NAN, WHOLE, WHOLE), None);
    }

    #[test]
    fn a_page_is_a_tenth_or_a_step() {
        let whole = Span {
            min: 0.0,
            max: 100.0,
        };
        let page =
            |step: Step| step.along(50.0, true, Stride::Page, whole);
        assert_eq!(page(Step::By(1.0)), 60.0);
        assert_eq!(page(Step::By(25.0)), 75.0);
        assert_eq!(page(Step::Any), 60.0);
    }

    #[test]
    fn a_slider_with_no_length_is_at_its_start() {
        let none = Span { min: 2.0, max: 2.0 };
        assert_eq!(none.fraction(2.0), 0.0);
        assert_eq!(WHOLE.fraction(f64::NAN), 0.0);
        assert_eq!(WHOLE.fraction(7.0), 1.0);
    }
}
