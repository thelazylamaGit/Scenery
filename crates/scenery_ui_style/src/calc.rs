//! CSS's `calc()`, `min()`, `max()` and `clamp()`.
//!
//! A [`Calc`] is kept as steps in postfix order (`100% 20px -`), so a
//! stylesheet's is one static slice and one made in Rust a single
//! allocation. Working one out for a node has three stages:
//!
//! 1. [`kind`] checks that its parts go together, which only a node's
//!    variables settle.
//! 2. [`reduce`] adds up all that is known there: nearly always to so many
//!    pixels and a percentage.
//! 3. [`Calc::at`] is left to layout, for what has a percentage.

use std::ops::{Add, Div, Mul, Sub};
use std::sync::Arc;

use super::Dimension;
use super::anchor::{Anchor, AnchorName, AnchorPart};
use super::items::Items;
use super::transition::Time;
use super::value::{
    Angle, Context, Extent, Length, ROOT_FONT_SIZE, Var, VarValue,
};

/// The most steps one may have. Variables could double it many times over,
/// and it is read by recursion.
const MOST: usize = 256;

/// The farthest a result goes from zero, as `infinity` or a division by
/// nothing would: what browsers stop near.
const FARTHEST: f64 = 33_554_400.0;

/// A length, percentage, angle, time or number worked out from others, as
/// CSS's `calc()`, [`min()`](min), [`max()`](max) and
/// [`clamp()`](clamp).
///
/// Made with `+`, `-`, `*` and `/` from [`px`](super::px),
/// [`pct`](super::pct), [`em`](super::em), [`var`](super::var) and the
/// like. As in CSS, a sum's sides are of one kind, but for percentages,
/// which go with lengths and with a conic gradient's angles; one side of a
/// product is a number, and what divides is one.
///
/// ```
/// use scenery_ui_style::{Style, Styled, clamp, pct, px, var};
///
/// let style = Style::new()
///     // calc(100% - 20px)
///     .width(pct(100.0) - px(20.0))
///     // calc(var(--gap) * 2)
///     .padding(var("gap") * 2.0)
///     // clamp(200px, 50%, 600px)
///     .max_width(clamp(px(200.0), pct(50.0), px(600.0)));
/// ```
///
/// A result a property can't take, such as a negative width, becomes the
/// nearest it can. If a variable in it isn't set or is of the wrong kind,
/// the property is unset.
#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct Calc(Items<CalcOp>);

/// One step of a [`Calc`]: a value, or what to do with those before it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CalcOp {
    Value(f64, CalcUnit),
    Var(Var),
    /// A variable, or the value before it if it isn't set.
    VarOr(Var),
    /// Part of an anchor: the node's own, or the one of this name.
    Anchor(Option<AnchorName>, AnchorPart),
    /// The same, or the value before it if there is no such anchor.
    AnchorOr(Option<AnchorName>, AnchorPart),
    Add,
    Subtract,
    Multiply,
    Divide,
    Min,
    Max,
    /// The least, the value and the most.
    Clamp,
}

/// What a value in a [`Calc`] counts.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcUnit {
    Number,
    Px,
    Em,
    Rem,
    /// Hundredths.
    Percent,
    Deg,
    Ms,
}

use CalcOp as Op;
use CalcUnit as Unit;

impl Calc {
    /// What `ops` work out, which must be whole: for macros to write.
    #[doc(hidden)]
    pub const fn new(ops: &'static [CalcOp]) -> Self {
        Self(Items::Static(ops))
    }

    /// Its steps.
    pub(crate) fn ops(&self) -> &[Op] {
        &self.0
    }

    /// What `ops` work out, unless there are too many.
    pub(crate) fn from_ops(ops: Vec<Op>) -> Option<Self> {
        (ops.len() <= MOST).then(|| Self(Items::Shared(ops.into())))
    }

    /// This with `op`, which takes one value, after it.
    #[track_caller]
    pub(crate) fn followed_by(self, op: Op) -> Self {
        Self::joined(&[self], op)
    }

    /// `self` and `other` with `op` between them.
    #[track_caller]
    fn with(self, other: Self, op: Op) -> Self {
        Self::joined(&[self, other], op)
    }

    #[track_caller]
    fn joined(parts: &[Self], op: Op) -> Self {
        let ops = parts.iter().flat_map(|part| part.ops());
        let ops: Vec<_> = ops.copied().chain([op]).collect();
        if let Err(why) = kind(&ops, None) {
            panic!("{why}");
        }
        Self::from_ops(ops).unwrap_or_else(|| {
            panic!("a calculation has at most {MOST} steps")
        })
    }

    /// What it is of; `None` if only its variables will tell.
    #[cfg(feature = "parse")]
    pub(crate) fn kind(&self) -> Result<Option<Kind>, &'static str> {
        kind(self.ops(), None)
    }

    /// It as one value, if it is that wherever it is used.
    pub(crate) fn single(&self) -> Option<(f64, Unit)> {
        let kind = kind(self.ops(), None).ok()??;
        match reduce(self.ops(), None) {
            Amount::Linear(linear) => linear.single(kind),
            Amount::Ops(_) => None,
        }
    }

    /// It for a node, and of what kind; `None` if its variables don't
    /// make it any.
    pub(crate) fn amount(
        &self,
        cx: &Context<'_>,
    ) -> Option<(Kind, Amount)> {
        cx.calculated.set(true);
        let kind = kind(self.ops(), Some(cx)).ok()??;
        Some((kind, reduce(self.ops(), Some(cx))))
    }

    /// Whether what it comes to depends on variables.
    pub(crate) fn has_vars(&self) -> bool {
        let is_var =
            |op: &Op| matches!(op, Op::Var(_) | Op::VarOr(_));
        self.ops().iter().any(is_var)
    }

    /// It with what `held` says each variable holds in its place; `None`
    /// if one isn't set or is of no kind it takes.
    pub(crate) fn with_vars(
        &self,
        held: impl Fn(Var) -> Option<VarValue>,
    ) -> Option<Self> {
        let ops = fold(self.ops(), &mut |step| match step {
            Step::Var(var, or) => match held(var) {
                Some(VarValue::Calc(calc)) => {
                    Some(calc.ops().to_vec())
                }
                Some(value) => Some(vec![op_of(&value)?]),
                None => or?,
            },
            step => step.join(),
        })?;
        Self::from_ops(ops)
    }

    /// What it comes to where a percentage is of `whole`, in logical
    /// pixels or degrees. Only for one worked out for a node.
    #[must_use]
    pub fn at(&self, whole: f64) -> f64 {
        finite(fold(self.ops(), &mut |step| match step {
            Step::Value(value, Unit::Percent) => {
                value / 100.0 * whole
            }
            Step::Value(value, Unit::Rem) => value * ROOT_FONT_SIZE,
            Step::Value(value, _) => value,
            // None of these is left in one worked out.
            Step::Var(_, or) | Step::Anchor(_, _, or) => {
                or.unwrap_or(0.0)
            }
            Step::Two(op, a, b) => match op {
                Op::Add => a + b,
                Op::Subtract => a - b,
                Op::Multiply => a * b,
                Op::Divide => a / b,
                Op::Min => a.min(b),
                _ => a.max(b),
            },
            // The least wins over the most.
            Step::Clamp([least, value, most]) => {
                value.min(most).max(least)
            }
        }))
    }
}

/// `parts` one after another, then `op`; `None` if that is too much.
fn join<const N: usize>(
    parts: [Vec<Op>; N],
    op: Op,
) -> Option<Vec<Op>> {
    let mut ops = parts.concat();
    ops.push(op);
    (ops.len() <= MOST).then_some(ops)
}

/// `value` as CSS keeps a result: not a number is zero, and the infinite
/// is only very far.
pub(crate) fn finite(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-FARTHEST, FARTHEST)
    }
}

/// A step, with what those it takes came to.
pub(crate) enum Step<T> {
    Value(f64, Unit),
    /// A variable, and what to use without it.
    Var(Var, Option<T>),
    /// Part of an anchor, and what to use without it.
    Anchor(Option<AnchorName>, AnchorPart, Option<T>),
    Two(Op, T, T),
    Clamp([T; 3]),
}

impl Step<Option<Vec<Op>>> {
    /// This step again, after what those it takes became; `None` if one
    /// became nothing, or it is too much.
    pub(crate) fn join(self) -> Option<Vec<Op>> {
        match self {
            Self::Value(value, unit) => {
                Some(vec![Op::Value(value, unit)])
            }
            Self::Var(var, None) => Some(vec![Op::Var(var)]),
            Self::Var(var, Some(or)) => join([or?], Op::VarOr(var)),
            Self::Anchor(name, part, None) => {
                Some(vec![Op::Anchor(name, part)])
            }
            Self::Anchor(name, part, Some(or)) => {
                join([or?], Op::AnchorOr(name, part))
            }
            Self::Two(op, a, b) => join([a?, b?], op),
            Self::Clamp([a, b, c]) => join([a?, b?, c?], Op::Clamp),
        }
    }
}

/// What `ops` come to, by `f` for each step.
pub(crate) fn fold<T>(
    ops: &[Op],
    f: &mut impl FnMut(Step<T>) -> T,
) -> T {
    let mut left = ops;
    let whole = last(&mut left, f);
    debug_assert!(left.is_empty(), "every step is used: {ops:?}");
    whole
}

/// What the last of `ops` comes to, taking it and what it uses off.
fn last<T>(ops: &mut &[Op], f: &mut impl FnMut(Step<T>) -> T) -> T {
    let (&op, before) =
        ops.split_last().expect("each step has what it uses");
    *ops = before;
    let step = match op {
        Op::Value(value, unit) => Step::Value(value, unit),
        Op::Var(var) => Step::Var(var, None),
        Op::VarOr(var) => Step::Var(var, Some(last(ops, f))),
        Op::Anchor(name, part) => Step::Anchor(name, part, None),
        Op::AnchorOr(name, part) => {
            Step::Anchor(name, part, Some(last(ops, f)))
        }
        Op::Clamp => {
            let most = last(ops, f);
            let value = last(ops, f);
            Step::Clamp([last(ops, f), value, most])
        }
        op => {
            let right = last(ops, f);
            Step::Two(op, last(ops, f), right)
        }
    };
    f(step)
}

/// What a calculation is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    /// The unit of its kind; `None` if it is only a percentage.
    pub(crate) unit: Option<Unit>,
    /// Whether it has a percentage in it.
    pub(crate) percent: bool,
}

impl Kind {
    pub(crate) const NUMBER: Self = Self::of(Unit::Number);
    pub(crate) const LENGTH: Self = Self::of(Unit::Px);
    pub(crate) const ANGLE: Self = Self::of(Unit::Deg);
    pub(crate) const TIME: Self = Self::of(Unit::Ms);

    const fn of(unit: Unit) -> Self {
        let unit = match unit {
            Unit::Em | Unit::Rem => Unit::Px,
            unit => unit,
        };
        match unit {
            Unit::Percent => Self {
                unit: None,
                percent: true,
            },
            unit => Self {
                unit: Some(unit),
                percent: false,
            },
        }
    }

    /// Whether it is lengths, percentages or both.
    pub(crate) fn is_extent(self) -> bool {
        matches!(self.unit, None | Some(Unit::Px))
    }

    /// Of the sum of these.
    fn beside(self, other: Self) -> Result<Self, &'static str> {
        let unit = match (self.unit, other.unit) {
            (a, b) if a == b => a,
            (None, Some(unit)) | (Some(unit), None)
                if matches!(unit, Unit::Px | Unit::Deg) =>
            {
                Some(unit)
            }
            _ => {
                return Err(
                    "only values of one kind can be added or \
                            compared: a length with a length or \
                            percentage, not with a number",
                );
            }
        };
        Ok(Self {
            unit,
            percent: self.percent || other.percent,
        })
    }
}

/// What `ops` are of for a node, or for any: then `None` if it depends on
/// a variable. An error if its parts don't go together.
fn kind(
    ops: &[Op],
    cx: Option<&Context<'_>>,
) -> Result<Option<Kind>, &'static str> {
    fold(ops, &mut |step| {
        let beside = |a: Option<Kind>, b: Option<Kind>| match (a, b) {
            (Some(a), Some(b)) => a.beside(b).map(Some),
            _ => Ok(None),
        };
        match step {
            Step::Value(_, unit) => Ok(Some(Kind::of(unit))),
            Step::Anchor(_, _, None) => Ok(Some(Kind::LENGTH)),
            Step::Anchor(_, _, Some(or)) => {
                let or: Option<Kind> = or?;
                if or.is_some_and(|or| !or.is_extent()) {
                    return Err(
                        "what an anchor falls back on must be a \
                                length or a percentage",
                    );
                }
                beside(Some(Kind::LENGTH), or)
            }
            Step::Var(var, or) => {
                let Some(cx) = cx else { return Ok(None) };
                match cx.held(var) {
                    Some(VarValue::Calc(calc)) => {
                        kind(calc.ops(), None)
                    }
                    Some(value) => match op_of(value) {
                        Some(op) => kind(&[op], None),
                        None => Err("a variable isn't a number"),
                    },
                    None => or.unwrap_or(Err("a variable isn't set")),
                }
            }
            Step::Two(op @ (Op::Multiply | Op::Divide), a, b) => {
                let (a, b) = (a?, b?);
                if op == Op::Divide
                    && b.is_some_and(|b| b != Kind::NUMBER)
                {
                    return Err("only a number can divide");
                }
                Ok(match (a, b) {
                    (Some(a), Some(b)) if a == Kind::NUMBER => {
                        Some(b)
                    }
                    (Some(a), Some(b)) if b == Kind::NUMBER => {
                        Some(a)
                    }
                    (Some(_), Some(_)) => {
                        return Err(
                            "one side of a product must be a \
                                    number",
                        );
                    }
                    _ => None,
                })
            }
            Step::Two(_, a, b) => beside(a?, b?),
            Step::Clamp([a, b, c]) => beside(beside(a?, b?)?, c?),
        }
    })
}

/// So many of each unit, added together.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Linear {
    pub(crate) number: f64,
    pub(crate) px: f64,
    /// Only where no node says how much one is.
    em: f64,
    /// Hundredths.
    pub(crate) percent: f64,
    pub(crate) deg: f64,
    pub(crate) ms: f64,
}

impl Linear {
    fn of(value: f64, unit: Unit) -> Self {
        let mut out = Self::default();
        match unit {
            Unit::Number => out.number = value,
            Unit::Px => out.px = value,
            Unit::Em => out.em = value,
            Unit::Rem => out.px = value * ROOT_FONT_SIZE,
            Unit::Percent => out.percent = value,
            Unit::Deg => out.deg = value,
            Unit::Ms => out.ms = value,
        }
        out
    }

    /// `f` of each part of these.
    fn zip(self, other: Self, f: impl Fn(f64, f64) -> f64) -> Self {
        Self {
            number: f(self.number, other.number),
            px: f(self.px, other.px),
            em: f(self.em, other.em),
            percent: f(self.percent, other.percent),
            deg: f(self.deg, other.deg),
            ms: f(self.ms, other.ms),
        }
    }

    /// Each part there is some of; a percentage first, as it is usually
    /// written.
    fn parts(self) -> impl Iterator<Item = (f64, Unit)> {
        [
            (self.percent, Unit::Percent),
            (self.number, Unit::Number),
            (self.em, Unit::Em),
            (self.px, Unit::Px),
            (self.deg, Unit::Deg),
            (self.ms, Unit::Ms),
        ]
        .into_iter()
        .filter(|(value, _)| *value != 0.0)
    }

    /// This, of `kind`, as one value, if it is.
    fn single(self, kind: Kind) -> Option<(f64, Unit)> {
        let mut parts = self.parts();
        match (parts.next(), parts.next()) {
            (None, _) => {
                Some((0.0, kind.unit.unwrap_or(Unit::Percent)))
            }
            (Some((value, unit)), None) => {
                Some((finite(value), unit))
            }
            _ => None,
        }
    }

    /// Whether this is no more than `other` wherever it is used; `None`
    /// if that depends on where.
    fn is_least(self, other: Self) -> Option<bool> {
        let less = self.zip(other, |a, b| b - a);
        if less.percent != 0.0 {
            // What it is of may be negative, as space to spare is.
            return None;
        }
        let all = |is: fn(f64) -> bool| {
            less.parts().all(|(value, _)| is(value))
        };
        if all(|value| value >= 0.0) {
            Some(true)
        } else if all(|value| value <= 0.0) {
            Some(false)
        } else {
            None
        }
    }

    fn ops(self) -> Vec<Op> {
        let mut ops = Vec::new();
        for (value, unit) in self.parts() {
            if ops.is_empty() {
                ops.push(Op::Value(value, unit));
            } else if value < 0.0 {
                ops.extend([Op::Value(-value, unit), Op::Subtract]);
            } else {
                ops.extend([Op::Value(value, unit), Op::Add]);
            }
        }
        if ops.is_empty() {
            ops.push(Op::Value(0.0, Unit::Px));
        }
        ops
    }
}

/// What a calculation comes to where only what percentages are of is
/// left to say.
#[derive(Debug)]
pub(crate) enum Amount {
    Linear(Linear),
    /// With a comparison that depends on it.
    Ops(Vec<Op>),
}

impl Amount {
    fn into_ops(self) -> Vec<Op> {
        match self {
            Self::Linear(linear) => linear.ops(),
            Self::Ops(ops) => ops,
        }
    }

    /// These with `op` after them.
    fn then<const N: usize>(parts: [Self; N], op: Op) -> Self {
        let mut ops = parts.map(Self::into_ops).concat();
        ops.push(op);
        Self::Ops(ops)
    }

    fn scale(self, by: f64) -> Self {
        match self {
            Self::Linear(linear) => Self::Linear(
                linear.zip(linear, |value, _| value * by),
            ),
            Self::Ops(mut ops) => {
                ops.extend([
                    Op::Value(by, Unit::Number),
                    Op::Multiply,
                ]);
                Self::Ops(ops)
            }
        }
    }

    fn plus(self, other: Self) -> Self {
        match (self, other) {
            (Self::Linear(a), Self::Linear(b)) => {
                Self::Linear(a.zip(b, |a, b| a + b))
            }
            (a, b) => Self::then([a, b], Op::Add),
        }
    }

    fn min(self, other: Self) -> Self {
        match self.is_least(&other) {
            Some(true) => self,
            Some(false) => other,
            None => Self::then([self, other], Op::Min),
        }
    }

    fn max(self, other: Self) -> Self {
        match self.is_least(&other) {
            Some(true) => other,
            Some(false) => self,
            None => Self::then([self, other], Op::Max),
        }
    }

    fn is_least(&self, other: &Self) -> Option<bool> {
        match (self, other) {
            (Self::Linear(a), Self::Linear(b)) => a.is_least(*b),
            _ => None,
        }
    }

    /// It, if it is lengths, percentages or both, as a node's style has
    /// it; `None` if it is too much.
    pub(crate) fn into_dimension(self) -> Option<Dimension> {
        Some(match self {
            Self::Linear(Linear {
                px, percent: 0.0, ..
            }) => Dimension::Px(finite(px)),
            Self::Linear(Linear {
                px: 0.0, percent, ..
            }) => Dimension::Percent(finite(percent) / 100.0),
            amount => {
                let calc = Calc::from_ops(amount.into_ops())?;
                Dimension::Calc(Arc::new(calc))
            }
        })
    }

    /// It in degrees, where a percentage is of a turn.
    pub(crate) fn into_degrees(self) -> f64 {
        const TURN: f64 = 360.0;
        match self {
            Self::Linear(linear) => {
                finite(linear.deg + linear.percent / 100.0 * TURN)
            }
            Self::Ops(ops) => {
                Calc(Items::Shared(ops.into())).at(TURN)
            }
        }
    }
}

/// What `ops`, whose [`kind`] was checked, add up to for a node, or for
/// any.
pub(crate) fn reduce(ops: &[Op], cx: Option<&Context<'_>>) -> Amount {
    fold(ops, &mut |step| match step {
        Step::Anchor(name, part, None) => {
            Amount::Ops(vec![Op::Anchor(name, part)])
        }
        Step::Anchor(name, part, Some(or)) => {
            Amount::then([or], Op::AnchorOr(name, part))
        }
        Step::Value(value, unit) => {
            Amount::Linear(match (unit, cx) {
                (Unit::Em, Some(cx)) => {
                    Linear::of(value * cx.font_size(), Unit::Px)
                }
                _ => Linear::of(value, unit),
            })
        }
        Step::Var(var, or) => {
            let held = cx.and_then(|cx| cx.held(var));
            match held {
                Some(VarValue::Calc(calc)) => reduce(calc.ops(), cx),
                Some(value) => match op_of(value) {
                    Some(op) => reduce(&[op], cx),
                    None => Amount::Linear(Linear::default()),
                },
                None => {
                    or.unwrap_or(Amount::Linear(Linear::default()))
                }
            }
        }
        Step::Two(op, a, b) => match op {
            Op::Add => a.plus(b),
            Op::Subtract => a.plus(b.scale(-1.0)),
            Op::Multiply => match (a, b) {
                // Whichever is the number.
                (Amount::Linear(by), of) if is_number(by) => {
                    of.scale(by.number)
                }
                (of, Amount::Linear(by)) => of.scale(by.number),
                (of, Amount::Ops(_)) => of,
            },
            Op::Divide => match b {
                Amount::Linear(by) => a.scale(1.0 / by.number),
                Amount::Ops(_) => a,
            },
            Op::Min => a.min(b),
            _ => a.max(b),
        },
        Step::Clamp([least, value, most]) => {
            match (least.is_least(&value), value.is_least(&most)) {
                (Some(_), Some(_)) => value.min(most).max(least),
                _ => Amount::then([least, value, most], Op::Clamp),
            }
        }
    })
}

/// Whether `linear` is a number, or nothing at all.
fn is_number(linear: Linear) -> bool {
    linear
        == Linear {
            number: linear.number,
            ..Linear::default()
        }
}

/// `value` as a step; `None` if it isn't one that can be calculated with,
/// or is one already.
fn op_of(value: &VarValue) -> Option<Op> {
    Some(match *value {
        VarValue::Length(length) => length.into(),
        VarValue::Angle(angle) => angle.into(),
        VarValue::Number(number) => Op::Value(number, Unit::Number),
        VarValue::Time(time) => time.into(),
        VarValue::Color(_)
        | VarValue::Easing(_)
        | VarValue::Calc(_)
        | VarValue::Var(_) => return None,
    })
}

impl VarValue {
    /// `calc`, as one plain value if it is one.
    pub(crate) fn from_calc(calc: Calc) -> Self {
        match calc.single() {
            Some((value, unit)) => match unit {
                Unit::Number => Self::Number(value),
                Unit::Px => Self::Length(Length::Px(value)),
                Unit::Em => Self::Length(Length::Em(value)),
                Unit::Rem => Self::Length(Length::Rem(value)),
                Unit::Deg => Self::Angle(Angle::Deg(value)),
                Unit::Ms => Self::Time(Time::Ms(value)),
                Unit::Percent => Self::Calc(calc),
            },
            None => Self::Calc(calc),
        }
    }
}

impl Dimension {
    /// The one `progress` of the way from this to `to`; `None` if nothing
    /// is between them, as when one is `auto`, or if only layout knows
    /// them, as where an anchor is.
    pub(crate) fn blend(
        &self,
        to: &Self,
        progress: f64,
    ) -> Option<Self> {
        let number = |a: f64, b: f64| a + (b - a) * progress;
        match (self, to) {
            (Self::Px(a), Self::Px(b)) => {
                Some(Self::Px(number(*a, *b)))
            }
            (Self::Percent(a), Self::Percent(b)) => {
                Some(Self::Percent(number(*a, *b)))
            }
            (from, to) if from.has_anchors() || to.has_anchors() => {
                None
            }
            _ => {
                let from = self.amount()?.scale(1.0 - progress);
                let to = to.amount()?.scale(progress);
                from.plus(to).into_dimension()
            }
        }
    }

    fn amount(&self) -> Option<Amount> {
        Some(match self {
            Self::Auto | Self::Content(_) => return None,
            Self::Px(px) => Amount::Linear(Linear::of(*px, Unit::Px)),
            Self::Percent(part) => Amount::Linear(Linear::of(
                part * 100.0,
                Unit::Percent,
            )),
            Self::Calc(calc) => reduce(calc.ops(), None),
        })
    }

    /// This in logical pixels where the whole is `whole` long; `None` for
    /// what only layout knows, such as `auto`.
    #[must_use]
    pub fn at(&self, whole: f64) -> Option<f64> {
        match self {
            Self::Auto | Self::Content(_) => None,
            Self::Px(px) => Some(*px),
            Self::Percent(part) => Some(part * whole),
            Self::Calc(calc) => Some(calc.at(whole)),
        }
    }
}

impl From<Length> for Op {
    fn from(length: Length) -> Self {
        match length {
            Length::Px(value) => Self::Value(value, Unit::Px),
            Length::Em(value) => Self::Value(value, Unit::Em),
            Length::Rem(value) => Self::Value(value, Unit::Rem),
        }
    }
}

impl From<Angle> for Op {
    fn from(Angle::Deg(value): Angle) -> Self {
        Self::Value(value, Unit::Deg)
    }
}

impl From<Time> for Op {
    fn from(Time::Ms(value): Time) -> Self {
        Self::Value(value, Unit::Ms)
    }
}

impl From<Op> for Calc {
    fn from(op: Op) -> Self {
        Self(Items::Shared([op].into()))
    }
}

impl From<f64> for Calc {
    fn from(number: f64) -> Self {
        Op::Value(number, Unit::Number).into()
    }
}

impl From<Var> for Calc {
    fn from(var: Var) -> Self {
        Op::Var(var).into()
    }
}

/// `auto` is no length to calculate with, nor is a size its content
/// decides.
///
/// # Panics
///
/// If `extent` is [`Extent::Auto`] or [`Extent::Content`].
impl From<Extent> for Calc {
    #[track_caller]
    fn from(extent: Extent) -> Self {
        match extent {
            Extent::Auto => {
                panic!("`auto` can't be calculated with, as in CSS")
            }
            Extent::Content(size) => {
                panic!("{size:?}-content can't be calculated with")
            }
            Extent::Length(length) => length.into(),
            Extent::Percent(value) => {
                Op::Value(value, Unit::Percent).into()
            }
        }
    }
}

macro_rules! from_op {
    ($($ty:ty),+) => {$(
        impl From<$ty> for Calc {
            fn from(value: $ty) -> Self {
                Op::from(value).into()
            }
        }
    )+};
}

from_op!(Length, Angle, Time, Anchor);

/// Lets each type be calculated with, as CSS's `calc()` does.
macro_rules! arithmetic {
    ($($ty:ty),+) => {$(
        arithmetic!($ty: Add add Add, Sub sub Subtract, Mul mul Multiply,
            Div div Divide);
    )+};
    ($ty:ty: $($trait:ident $method:ident $op:ident),+) => {$(
        /// # Panics
        ///
        /// If CSS has no such calculation, as of a length and a number.
        impl<T: Into<Calc>> $trait<T> for $ty {
            type Output = Calc;

            #[track_caller]
            fn $method(self, other: T) -> Calc {
                Calc::from(self).with(other.into(), Op::$op)
            }
        }
    )+};
}

arithmetic!(Length, Extent, Angle, Time, Var, Calc, Anchor);

/// Lets a number be on the left too.
macro_rules! numbers_times {
    ($($ty:ty),+) => {$(
        impl Mul<$ty> for f64 {
            type Output = Calc;

            #[track_caller]
            fn mul(self, other: $ty) -> Calc {
                Calc::from(self).with(other.into(), Op::Multiply)
            }
        }
    )+};
}

numbers_times!(Length, Extent, Angle, Time, Var, Calc, Anchor);

/// The least of two values, as CSS's `min()`: `min(pct(100.0), px(600.0))`
/// is a width that stops growing.
///
/// # Panics
///
/// If they are of different kinds, as a length and a number are.
#[track_caller]
pub fn min(a: impl Into<Calc>, b: impl Into<Calc>) -> Calc {
    a.into().with(b.into(), Op::Min)
}

/// The most of two values, as CSS's `max()`.
///
/// # Panics
///
/// If they are of different kinds, as a length and a number are.
#[track_caller]
pub fn max(a: impl Into<Calc>, b: impl Into<Calc>) -> Calc {
    a.into().with(b.into(), Op::Max)
}

/// `value` kept between `least` and `most`, as CSS's `clamp()`. If they
/// cross, `least` wins.
///
/// # Panics
///
/// If they are of different kinds, as a length and a number are.
#[track_caller]
pub fn clamp(
    least: impl Into<Calc>,
    value: impl Into<Calc>,
    most: impl Into<Calc>,
) -> Calc {
    let parts = [least.into(), value.into(), most.into()];
    Calc::joined(&parts, Op::Clamp)
}

#[cfg(test)]
mod tests {
    use super::super::{em, ms, pct, px, var};
    use super::*;

    #[test]
    fn a_result_is_worked_out_where_a_percentage_is_known() {
        let all = pct(100.0);
        for (calc, expected) in [
            (all - px(20.0), 180.0),
            ((all - px(20.0)) / 3.0, 60.0),
            (2.0 * (px(1.0) + pct(1.0)), 6.0),
            (min(all, px(150.0)), 150.0),
            (max(pct(10.0), px(5.0)), 20.0),
            (clamp(px(10.0), pct(1.0), px(50.0)), 10.0),
            // The least wins where they cross.
            (clamp(px(10.0), all, px(5.0)), 10.0),
            // Neither is a number, so CSS says what they are.
            (all * 0.0 / 0.0, 0.0),
            (all / 0.0, FARTHEST),
        ] {
            assert_eq!(calc.at(200.0), expected, "{calc:?}");
        }
    }

    #[test]
    fn what_is_one_value_everywhere_is_found() {
        for (calc, expected) in [
            (px(1.0) + px(2.0), Some((3.0, Unit::Px))),
            (em(1.0) * 2.0, Some((2.0, Unit::Em))),
            (pct(50.0) - pct(50.0), Some((0.0, Unit::Percent))),
            (max(pct(1.0), pct(2.0)), None),
            (ms(1.0) / 2.0, Some((0.5, Unit::Ms))),
            (px(1.0) + em(1.0), None),
            (px(1.0) + pct(1.0), None),
            (var("a") + px(1.0), None),
        ] {
            assert_eq!(calc.single(), expected, "{calc:?}");
        }
    }

    #[test]
    #[should_panic(expected = "only values of one kind")]
    fn a_length_and_a_number_have_no_sum() {
        let _ = px(1.0) + Calc::from(1.0);
    }

    #[test]
    fn a_dimension_stays_two_words() {
        assert_eq!(size_of::<Dimension>(), 16);
    }
}
