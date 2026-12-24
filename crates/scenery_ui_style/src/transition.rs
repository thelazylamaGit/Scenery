//! `transition`: which properties move to a new value rather than jump,
//! as it is declared, and as a node has it.

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use motiongfx_interp::css::{CubicBezier, Jump, Steps, Stop, linear};

use super::calc::{Amount, Calc, Kind, finite};
use super::items::Items;
use super::property::{Declaration, Properties, Property};
use super::uses::Uses;
use super::value::{
    Context, IntoValue, Keyword, Specified, Value, Var, VarValue,
    calculated,
};

/// A time, as CSS's `<time>`; made with [`ms`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Time {
    /// Thousandths of a second.
    Ms(f64),
}

/// `value` thousandths of a second.
#[must_use]
pub const fn ms(value: f64) -> Time {
    Time::Ms(value)
}

impl From<Duration> for Time {
    fn from(duration: Duration) -> Self {
        Self::Ms(duration.as_secs_f64() * 1000.0)
    }
}

/// How a transition's progress goes with time, as CSS's
/// `<easing-function>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// Along a curve: CSS's `cubic-bezier()`.
    CubicBezier(CubicBezier),
    /// In jumps: CSS's `steps()`.
    Steps(Steps),
    /// Along straight lines between stops, in order of time: CSS's
    /// `linear()`.
    Linear(&'static [Stop]),
}

impl Easing {
    /// CSS's `linear`.
    pub const LINEAR: Self = Self::CubicBezier(CubicBezier::LINEAR);
    /// CSS's `ease`, what a transition has unless it says.
    pub const EASE: Self = Self::CubicBezier(CubicBezier::EASE);
    /// CSS's `ease-in`.
    pub const EASE_IN: Self = Self::CubicBezier(CubicBezier::EASE_IN);
    /// CSS's `ease-out`.
    pub const EASE_OUT: Self =
        Self::CubicBezier(CubicBezier::EASE_OUT);
    /// CSS's `ease-in-out`.
    pub const EASE_IN_OUT: Self =
        Self::CubicBezier(CubicBezier::EASE_IN_OUT);

    /// CSS's `cubic-bezier(x1, y1, x2, y2)`.
    ///
    /// # Panics
    ///
    /// As [`CubicBezier::new`], if `x1` or `x2` is outside `0.0..=1.0`.
    #[must_use]
    pub const fn cubic_bezier(
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    ) -> Self {
        Self::CubicBezier(CubicBezier::new(x1, y1, x2, y2))
    }

    /// CSS's `steps(count, jump)`.
    ///
    /// # Panics
    ///
    /// As [`Steps::new`], if there are too few to jump between.
    #[must_use]
    pub const fn steps(count: u32, jump: Jump) -> Self {
        Self::Steps(Steps::new(count, jump))
    }

    /// The progress at `time`, a part of the whole.
    #[must_use]
    pub fn sample(self, time: f64) -> f64 {
        match self {
            Self::CubicBezier(curve) => curve.sample(time),
            Self::Steps(steps) => steps.sample(time),
            Self::Linear(stops) => linear(stops, time),
        }
    }
}

/// Whether a property with nothing between its values takes part in a
/// transition, as CSS's `transition-behavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionBehavior {
    /// It changes at once.
    #[default]
    Normal,
    /// It changes part of the way through, or for `display` to or from
    /// `none`, at the end that has it there the longest, as it does for
    /// `overlay`. Only those two do so yet.
    AllowDiscrete,
}

impl Specified for Time {
    /// In seconds.
    type Computed = f64;

    fn compute(&self, _: &Context<'_>) -> f64 {
        let Self::Ms(value) = self;
        value / 1000.0
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Time(time) => Some(time),
            _ => None,
        }
    }

    fn from_amount(kind: Kind, amount: Amount) -> Option<f64> {
        match amount {
            Amount::Linear(linear) if kind == Kind::TIME => {
                Some(finite(linear.ms) / 1000.0)
            }
            _ => None,
        }
    }
}

impl Specified for Easing {
    type Computed = Self;

    fn compute(&self, _: &Context<'_>) -> Self {
        *self
    }

    fn from_var(value: &VarValue) -> Option<Self> {
        match *value {
            VarValue::Easing(easing) => Some(easing),
            _ => None,
        }
    }
}

/// Values no variable can hold.
macro_rules! plain {
    ($($ty:ty),+) => {$(
        impl Specified for $ty {
            type Computed = Self;

            fn compute(&self, _: &Context<'_>) -> Self {
                *self
            }

            fn from_var(_: &VarValue) -> Option<Self> {
                None
            }
        }
    )+};
}

plain!(Properties, TransitionBehavior);

/// A list of values, one for each transition of a node: what
/// [`transition_duration`](super::Styled::transition_duration) and the
/// like take. Made from one value, or an array or `Vec` of them.
///
/// As in CSS, a list shorter than that of the properties starts again.
#[derive(Clone, Debug, PartialEq)]
pub struct List<T: 'static>(Items<Value<T>>);

impl<T> List<T> {
    /// These values.
    #[must_use]
    pub const fn new(items: &'static [Value<T>]) -> Self {
        Self(Items::Static(items))
    }
}

impl<T> Deref for List<T> {
    type Target = [Value<T>];

    fn deref(&self) -> &[Value<T>] {
        &self.0
    }
}

impl<T> From<Vec<Value<T>>> for List<T> {
    fn from(items: Vec<Value<T>>) -> Self {
        Self(Items::Shared(items.into()))
    }
}

impl<T, V: IntoValue<T>, const N: usize> IntoValue<List<T>>
    for [V; N]
{
    fn into_value(self) -> Value<List<T>> {
        let items = self.map(IntoValue::into_value);
        Value::Is(List(Items::Shared(items.into())))
    }
}

impl<T, V: IntoValue<T>> IntoValue<List<T>> for Vec<V> {
    fn into_value(self) -> Value<List<T>> {
        let items = self.into_iter().map(IntoValue::into_value);
        Value::Is(List(Items::Shared(items.collect())))
    }
}

/// Lets a list be set to one value, or to a keyword.
macro_rules! lists {
    ($($to:ty: $($from:ty),+;)+) => {$(
        $(impl IntoValue<$to> for $from {
            fn into_value(self) -> Value<$to> {
                Value::Is(self.into())
            }
        }

        impl IntoValue<List<$to>> for $from {
            fn into_value(self) -> Value<List<$to>> {
                [self].into_value()
            }
        })+

        impl IntoValue<List<$to>> for Keyword {
            fn into_value(self) -> Value<List<$to>> {
                Value::Keyword(self)
            }
        }
    )+};
}

lists! {
    Properties: Properties, Property;
    Time: Time, Duration;
    Easing: Easing, CubicBezier, Steps;
    TransitionBehavior: TransitionBehavior;
}

calculated!(Time);

impl IntoValue<List<Time>> for Calc {
    fn into_value(self) -> Value<List<Time>> {
        [self].into_value()
    }
}

impl From<CubicBezier> for Easing {
    fn from(curve: CubicBezier) -> Self {
        Self::CubicBezier(curve)
    }
}

impl From<Steps> for Easing {
    fn from(steps: Steps) -> Self {
        Self::Steps(steps)
    }
}

/// Lets a value in a list, or the list, be a variable.
macro_rules! variables {
    ($($ty:ty),+) => {$(
        impl IntoValue<$ty> for Var {
            fn into_value(self) -> Value<$ty> {
                Value::Var(self, None)
            }
        }

        impl IntoValue<List<$ty>> for Var {
            fn into_value(self) -> Value<List<$ty>> {
                [self].into_value()
            }
        }
    )+};
}

variables!(Time, Easing);

/// Some properties moving to new values over a time, as CSS's
/// `transition` writes one.
///
/// ```
/// use scenery_ui_style::{
///     Easing, Property, Style, Styled, Transition, ms, var,
/// };
///
/// // transition: background 150ms ease-out, opacity var(--fast)
/// let fading = Style::new().transition([
///     Transition::new(Property::BackgroundColor, ms(150.0))
///         .easing(Easing::EASE_OUT),
///     Transition::new(Property::Opacity, var("fast")),
/// ]);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Transition {
    pub(crate) properties: Properties,
    pub(crate) duration: Value<Time>,
    pub(crate) easing: Value<Easing>,
    pub(crate) delay: Value<Time>,
    pub(crate) behavior: TransitionBehavior,
}

impl Transition {
    /// `properties` moving over `duration`, eased as CSS's `ease`.
    pub fn new(
        properties: impl Into<Properties>,
        duration: impl IntoValue<Time>,
    ) -> Self {
        Self {
            properties: properties.into(),
            duration: duration.into_value(),
            easing: Value::Is(Easing::EASE),
            delay: Value::Is(ms(0.0)),
            behavior: TransitionBehavior::Normal,
        }
    }

    /// This, going with time as `easing` says.
    pub fn easing(self, easing: impl IntoValue<Easing>) -> Self {
        Self {
            easing: easing.into_value(),
            ..self
        }
    }

    /// This, starting `delay` after the change; if negative, that far
    /// through.
    pub fn delay(self, delay: impl IntoValue<Time>) -> Self {
        Self {
            delay: delay.into_value(),
            ..self
        }
    }

    /// This, with `display` and `overlay` taking part too, as CSS's
    /// `allow-discrete` has it: a node going away stays until this ends.
    pub fn allow_discrete(self) -> Self {
        Self {
            behavior: TransitionBehavior::AllowDiscrete,
            ..self
        }
    }

    /// What `transition` set to `all` declares.
    pub(crate) fn declare(all: &[Self]) -> [Declaration; 5] {
        fn list<T>(
            all: &[Transition],
            part: impl Fn(&Transition) -> Value<T>,
        ) -> Value<List<T>> {
            // Without any, `none`, the rest are as they are unless set.
            if all.is_empty() {
                return Value::Keyword(Keyword::Initial);
            }
            let items: Vec<_> = all.iter().map(part).collect();
            Value::Is(items.into())
        }
        let properties: Vec<_> =
            all.iter().map(|t| Value::Is(t.properties)).collect();
        [
            Declaration::TransitionProperty(Value::Is(
                properties.into(),
            )),
            Declaration::TransitionDuration(list(all, |t| {
                t.duration.clone()
            })),
            Declaration::TransitionTimingFunction(list(all, |t| {
                t.easing.clone()
            })),
            Declaration::TransitionDelay(list(all, |t| {
                t.delay.clone()
            })),
            Declaration::TransitionBehavior(list(all, |t| {
                Value::Is(t.behavior)
            })),
        ]
    }
}

/// Some of a node's properties moving to new values, in seconds: a
/// [`Transition`] worked out.
#[derive(Clone, Copy, PartialEq)]
pub struct BoxTransition {
    /// What moves. Of those with a property, the last says how it moves.
    pub properties: Properties,
    /// How long it moves for.
    pub duration: f64,
    /// How it goes with time.
    pub easing: Easing,
    /// How long after the change it starts.
    pub delay: f64,
    /// Whether properties with nothing between their values take part.
    pub behavior: TransitionBehavior,
}

impl fmt::Debug for BoxTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            properties,
            duration,
            easing,
            delay,
            behavior,
        } = self;
        write!(f, "{properties:?} {duration}s {easing:?} {delay}s")?;
        write!(f, " {behavior:?}")
    }
}

impl BoxTransition {
    /// What each part is unless set: nothing takes any time.
    const INITIAL: Self = Self {
        properties: Properties::ALL,
        duration: 0.0,
        easing: Easing::EASE,
        delay: 0.0,
        behavior: TransitionBehavior::Normal,
    };

    /// Whether it takes any time, so that what changes moves: CSS's
    /// combined duration is more than zero.
    #[must_use]
    pub fn moves(&self) -> bool {
        self.duration.max(0.0) + self.delay > 0.0
    }
}

/// What a node's `transition` longhands are set to, gathered while its
/// style is worked out, as they only mean something together.
#[derive(Default)]
pub(super) struct Declared<'a> {
    pub(super) property: Option<&'a Value<List<Properties>>>,
    pub(super) duration: Option<&'a Value<List<Time>>>,
    pub(super) timing_function: Option<&'a Value<List<Easing>>>,
    pub(super) delay: Option<&'a Value<List<Time>>>,
    pub(super) behavior: Option<&'a Value<List<TransitionBehavior>>>,
}

impl Declared<'_> {
    /// The node's transitions, whose parent has `parent`'s; `None` if
    /// none would move anything.
    pub(super) fn compute(
        &self,
        parent: Option<&[BoxTransition]>,
        cx: &Context<'_>,
    ) -> Option<Arc<[BoxTransition]>> {
        let Self {
            property,
            duration,
            timing_function,
            delay,
            behavior,
        } = *self;
        // Without a time nothing moves, and few have one.
        if duration.is_none() && delay.is_none() {
            return None;
        }
        let parent = parent.unwrap_or_default();
        let initial = &BoxTransition::INITIAL;
        let properties =
            Column::new(property, parent, |t| t.properties, cx);
        let duration =
            Column::new(duration, parent, |t| t.duration, cx);
        let easing =
            Column::new(timing_function, parent, |t| t.easing, cx);
        let delay = Column::new(delay, parent, |t| t.delay, cx);
        let behavior =
            Column::new(behavior, parent, |t| t.behavior, cx);
        let item = |at| BoxTransition {
            properties: properties.get(at, initial, cx),
            duration: duration.get(at, initial, cx).max(0.0),
            easing: easing.get(at, initial, cx),
            delay: delay.get(at, initial, cx),
            behavior: behavior.get(at, initial, cx),
        };
        let count = properties.len();
        // One that takes no time stays beside others that do, as it may
        // stand over them.
        (0..count)
            .any(|at| item(at).moves())
            .then(|| (0..count).map(item).collect())
    }
}

/// One of the longhands, by the transition each value is for.
struct Column<'a, T: 'static, C> {
    values: Values<'a, T>,
    /// The part of a transition it is.
    part: fn(&BoxTransition) -> C,
}

enum Values<'a, T: 'static> {
    Set(&'a List<T>),
    Parents(&'a [BoxTransition]),
    Initial,
}

impl<'a, T, C> Column<'a, T, C>
where
    T: Specified<Computed = C>,
{
    fn new(
        value: Option<&'a Value<List<T>>>,
        parent: &'a [BoxTransition],
        part: fn(&BoxTransition) -> C,
        cx: &Context<'_>,
    ) -> Self {
        let values = match value {
            // As in CSS, one that can't be worked out unsets them all.
            Some(Value::Is(list))
                if list.iter().all(|v| cx.part(v).is_some()) =>
            {
                Values::Set(list)
            }
            Some(Value::Keyword(Keyword::Inherit)) => {
                cx.uses.add(Uses::BOX);
                Values::Parents(parent)
            }
            _ => Values::Initial,
        };
        Self { values, part }
    }

    /// How many there are.
    fn len(&self) -> usize {
        match self.values {
            Values::Set(list) => list.len(),
            Values::Parents(parent) => parent.len(),
            Values::Initial => 1,
        }
    }

    /// The value for transition `at`.
    fn get(
        &self,
        at: usize,
        initial: &BoxTransition,
        cx: &Context<'_>,
    ) -> C {
        let set = match self.values {
            Values::Set(list) if !list.is_empty() => {
                cx.part(&list[at % list.len()])
            }
            Values::Parents(parent) if !parent.is_empty() => {
                Some((self.part)(&parent[at % parent.len()]))
            }
            _ => None,
        };
        set.unwrap_or_else(|| (self.part)(initial))
    }
}
