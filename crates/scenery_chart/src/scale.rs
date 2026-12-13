//! Continuous scales: [`Linear`], [`Pow`] and [`Log`], each a map from a
//! domain of data values onto a range of positions, as d3-scale's.

use crate::NumberFormat;
use crate::ticks::{self, js_round, pow10};

/// `x`'s place from `a` to `b`, 0 to 1; one half if they're equal.
fn normalize(a: f64, b: f64, x: f64) -> f64 {
    let span = b - a;
    if span == 0.0 {
        if span.is_nan() { f64::NAN } else { 0.5 }
    } else {
        (x - a) / span
    }
}

/// The value `t` of the way from `a` to `b`, as d3-interpolate's numbers.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// `x` from the transformed domain `(a, b)` onto `range`, as d3-scale's
/// `bimap`, which normalises in increasing order.
fn bimap(domain: (f64, f64), range: (f64, f64), x: f64) -> f64 {
    let ((a, b), (c, d)) = (domain, range);
    if b < a {
        lerp(d, c, normalize(b, a, x))
    } else {
        lerp(c, d, normalize(a, b, x))
    }
}

/// Maps a domain of data values linearly onto a range of positions:
/// `domain.0` onto `range.0`, `domain.1` onto `range.1`, and everything
/// else in proportion, extrapolating beyond them. Either may run
/// backwards, as a y range does on a y-down screen. As d3-scale's
/// `scaleLinear`.
///
/// ```
/// use scenery_chart::Linear;
///
/// let x = Linear::new((2000.0, 2020.0), (0.0, 800.0));
/// assert_eq!(x.map(2005.0), 200.0);
/// assert_eq!(x.invert(600.0), 2015.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linear {
    domain: (f64, f64),
    range: (f64, f64),
}

impl Linear {
    /// A scale from `domain` onto `range`.
    #[must_use]
    pub fn new(domain: (f64, f64), range: (f64, f64)) -> Self {
        Self { domain, range }
    }

    /// The data values it maps from.
    #[must_use]
    pub fn domain(&self) -> (f64, f64) {
        self.domain
    }

    /// The positions it maps onto.
    #[must_use]
    pub fn range(&self) -> (f64, f64) {
        self.range
    }

    /// This scale from `domain` instead.
    #[must_use]
    pub fn with_domain(self, domain: (f64, f64)) -> Self {
        Self { domain, ..self }
    }

    /// This scale onto `range` instead.
    #[must_use]
    pub fn with_range(self, range: (f64, f64)) -> Self {
        Self { range, ..self }
    }

    /// The position of `value`.
    #[must_use]
    pub fn map(&self, value: f64) -> f64 {
        bimap(self.domain, self.range, value)
    }

    /// The value at `position`: the inverse of [`map`](Self::map).
    #[must_use]
    pub fn invert(&self, position: f64) -> f64 {
        bimap(self.range, self.domain, position)
    }

    /// This scale with its domain widened to round values, for about
    /// `count` ticks: see [`nice`](crate::nice).
    #[must_use]
    pub fn nice(self, count: f64) -> Self {
        let (start, stop) = self.domain;
        self.with_domain(ticks::nice(start, stop, count))
    }

    /// About `count` round values in the domain, into `out`: see
    /// [`ticks`](crate::ticks).
    pub fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        let (start, stop) = self.domain;
        ticks::ticks(start, stop, count, out);
    }

    /// `format` with the precision [`ticks`](Self::ticks)`(count)` needs,
    /// unless it has one: enough decimals to tell the ticks apart and no
    /// more. An SI format also takes the prefix of the domain's largest
    /// value, so every label shares it. As d3-scale's `tickFormat`.
    #[must_use]
    pub fn tick_format(
        &self,
        count: f64,
        format: NumberFormat,
    ) -> NumberFormat {
        let (start, stop) = self.domain;
        format.for_ticks(start, stop, count)
    }
}

/// Maps a domain onto a range through a power: `value` raised to
/// `exponent` (its sign kept) is placed linearly. An exponent of 0.5,
/// [`Pow::sqrt`], makes a circle's area proportional to its value. Ticks
/// and nice domains are those of [`Linear`]. As d3-scale's `scalePow`.
///
/// ```
/// use scenery_chart::Pow;
///
/// let radius = Pow::sqrt((0.0, 100.0), (0.0, 20.0));
/// assert_eq!(radius.map(25.0), 10.0);
/// assert_eq!(radius.invert(10.0), 25.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pow {
    domain: (f64, f64),
    range: (f64, f64),
    exponent: f64,
}

impl Pow {
    /// A scale from `domain` onto `range` through `exponent`.
    #[must_use]
    pub fn new(
        domain: (f64, f64),
        range: (f64, f64),
        exponent: f64,
    ) -> Self {
        Self {
            domain,
            range,
            exponent,
        }
    }

    /// A scale through the square root: [`Pow::new`] with exponent 0.5.
    #[must_use]
    pub fn sqrt(domain: (f64, f64), range: (f64, f64)) -> Self {
        Self::new(domain, range, 0.5)
    }

    /// The data values it maps from.
    #[must_use]
    pub fn domain(&self) -> (f64, f64) {
        self.domain
    }

    /// The positions it maps onto.
    #[must_use]
    pub fn range(&self) -> (f64, f64) {
        self.range
    }

    /// The power values are raised to.
    #[must_use]
    pub fn exponent(&self) -> f64 {
        self.exponent
    }

    /// This scale from `domain` instead.
    #[must_use]
    pub fn with_domain(self, domain: (f64, f64)) -> Self {
        Self { domain, ..self }
    }

    /// This scale onto `range` instead.
    #[must_use]
    pub fn with_range(self, range: (f64, f64)) -> Self {
        Self { range, ..self }
    }

    /// The position of `value`.
    #[must_use]
    pub fn map(&self, value: f64) -> f64 {
        let (a, b) = self.domain;
        let raise = |x| raise(x, self.exponent);
        bimap((raise(a), raise(b)), self.range, raise(value))
    }

    /// The value at `position`: the inverse of [`map`](Self::map).
    #[must_use]
    pub fn invert(&self, position: f64) -> f64 {
        let (a, b) = self.domain;
        let raise = |x| raise(x, self.exponent);
        let raised =
            bimap(self.range, (raise(a), raise(b)), position);
        lower(raised, self.exponent)
    }

    /// This scale with its domain widened to round values, for about
    /// `count` ticks: see [`nice`](crate::nice).
    #[must_use]
    pub fn nice(self, count: f64) -> Self {
        let (start, stop) = self.domain;
        self.with_domain(ticks::nice(start, stop, count))
    }

    /// About `count` round values in the domain, into `out`: see
    /// [`ticks`](crate::ticks).
    pub fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        let (start, stop) = self.domain;
        ticks::ticks(start, stop, count, out);
    }

    /// `format` with the precision [`ticks`](Self::ticks)`(count)` needs,
    /// unless it has one: see [`Linear::tick_format`].
    #[must_use]
    pub fn tick_format(
        &self,
        count: f64,
        format: NumberFormat,
    ) -> NumberFormat {
        let (start, stop) = self.domain;
        format.for_ticks(start, stop, count)
    }
}

/// `x` to the power `exponent`, keeping its sign, as d3-scale's
/// `transformPow` and `transformSqrt`.
fn raise(x: f64, exponent: f64) -> f64 {
    let magnitude = if exponent == 0.5 {
        x.abs().sqrt()
    } else if exponent == 1.0 {
        x.abs()
    } else {
        x.abs().powf(exponent)
    };
    if x < 0.0 { -magnitude } else { magnitude }
}

/// The inverse of [`raise`].
fn lower(x: f64, exponent: f64) -> f64 {
    let magnitude = if exponent == 0.5 {
        x * x
    } else if exponent == 1.0 {
        x.abs()
    } else {
        x.abs().powf(1.0 / exponent)
    };
    if x < 0.0 { -magnitude } else { magnitude }
}

/// Maps a domain onto a range by the logarithm, so each power of the base
/// takes the same distance: for values spanning many orders of
/// magnitude, such as a share price over decades. The domain must not
/// include or cross zero; a negative one works as its mirror. As
/// d3-scale's `scaleLog`.
///
/// ```
/// use scenery_chart::Log;
///
/// let y = Log::new((1.0, 1000.0), (0.0, 300.0));
/// assert!((y.map(10.0) - 100.0).abs() < 1e-9);
/// // Over nine powers of ten, three ticks: every other power.
/// let mut ticks = Vec::new();
/// Log::new((1.0, 1e9), (0.0, 1.0)).ticks(3.0, &mut ticks);
/// assert_eq!(ticks, [1.0, 100.0, 1e4, 1e6, 1e8]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Log {
    domain: (f64, f64),
    range: (f64, f64),
    base: f64,
}

impl Log {
    /// A base-10 scale from `domain` onto `range`.
    ///
    /// # Panics
    ///
    /// If `domain` includes zero or runs from one sign to the other.
    #[must_use]
    #[track_caller]
    pub fn new(domain: (f64, f64), range: (f64, f64)) -> Self {
        Self {
            domain: checked(domain),
            range,
            base: 10.0,
        }
    }

    /// This scale with ticks at powers of `base` instead of 10. Positions
    /// don't change: every base spaces values alike.
    ///
    /// # Panics
    ///
    /// If `base` isn't finite and above 1.
    #[must_use]
    #[track_caller]
    pub fn with_base(self, base: f64) -> Self {
        assert!(
            base.is_finite() && base > 1.0,
            "a log scale's base must be finite and above 1, got {base}"
        );
        Self { base, ..self }
    }

    /// The data values it maps from.
    #[must_use]
    pub fn domain(&self) -> (f64, f64) {
        self.domain
    }

    /// The positions it maps onto.
    #[must_use]
    pub fn range(&self) -> (f64, f64) {
        self.range
    }

    /// The base its ticks are powers of.
    #[must_use]
    pub fn base(&self) -> f64 {
        self.base
    }

    /// This scale from `domain` instead.
    ///
    /// # Panics
    ///
    /// If `domain` includes zero or runs from one sign to the other.
    #[must_use]
    #[track_caller]
    pub fn with_domain(self, domain: (f64, f64)) -> Self {
        Self {
            domain: checked(domain),
            ..self
        }
    }

    /// This scale onto `range` instead.
    #[must_use]
    pub fn with_range(self, range: (f64, f64)) -> Self {
        Self { range, ..self }
    }

    /// Whether the domain is negative, so the scale works on its mirror.
    fn negative(&self) -> bool {
        self.domain.0 < 0.0
    }

    /// The natural logarithm the positions are placed by, mirrored for a
    /// negative domain.
    fn transform(&self, x: f64) -> f64 {
        if self.negative() { -(-x).ln() } else { x.ln() }
    }

    /// The logarithm in the scale's base, mirrored for a negative domain.
    fn log(&self, x: f64) -> f64 {
        let log = |x: f64| match self.base {
            10.0 => x.log10(),
            2.0 => x.log2(),
            std::f64::consts::E => x.ln(),
            base => x.ln() / base.ln(),
        };
        if self.negative() { -log(-x) } else { log(x) }
    }

    /// The base to the power `x`, mirrored for a negative domain.
    fn pow(&self, x: f64) -> f64 {
        let pow = |x: f64| match self.base {
            10.0 => pow10(x),
            std::f64::consts::E => x.exp(),
            base => base.powf(x),
        };
        if self.negative() { -pow(-x) } else { pow(x) }
    }

    /// The position of `value`.
    #[must_use]
    pub fn map(&self, value: f64) -> f64 {
        let (a, b) = self.domain;
        let domain = (self.transform(a), self.transform(b));
        bimap(domain, self.range, self.transform(value))
    }

    /// The value at `position`: the inverse of [`map`](Self::map).
    #[must_use]
    pub fn invert(&self, position: f64) -> f64 {
        let (a, b) = self.domain;
        let domain = (self.transform(a), self.transform(b));
        let t = bimap(self.range, domain, position);
        if self.negative() {
            -(-t).exp()
        } else {
            t.exp()
        }
    }

    /// This scale with its domain widened to whole powers of the base.
    #[must_use]
    pub fn nice(self) -> Self {
        let (start, stop) = self.domain;
        let reverse = stop < start;
        let (low, high) = if reverse {
            (stop, start)
        } else {
            (start, stop)
        };
        let low = self.pow(self.log(low).floor());
        let high = self.pow(self.log(high).ceil());
        let domain = if reverse { (high, low) } else { (low, high) };
        Self { domain, ..self }
    }

    /// About `count` ticks in the domain, into `out` (cleared first). Over
    /// fewer than `count` powers of an integer base, every multiple of
    /// each power (1, 2, … 9 × 10ⁿ), or plain linear ticks if those are
    /// too few; over more, powers spread evenly. As d3-scale's
    /// `log.ticks`.
    pub fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        out.clear();
        let (start, stop) = self.domain;
        let reverse = stop < start;
        let (low, high) = if reverse {
            (stop, start)
        } else {
            (start, stop)
        };
        let (i, j) = (self.log(low), self.log(high));
        if self.base.fract() == 0.0 && j - i < count {
            self.multiples(low, high, out);
            if (out.len() as f64) * 2.0 < count {
                ticks::ticks(low, high, count, out);
            }
        } else {
            ticks::ticks(i, j, (j - i).min(count), out);
            for tick in out.iter_mut() {
                *tick = self.pow(*tick);
            }
        }
        if reverse {
            out.reverse();
        }
    }

    /// Every multiple of each power of an integer base from `low` to
    /// `high` (1, 2, … 9 × 10ⁿ), in increasing order, into `out`.
    fn multiples(&self, low: f64, high: f64, out: &mut Vec<f64>) {
        let (mut i, j) =
            (self.log(low).floor(), self.log(high).ceil());
        let mut push = |k: f64, i: f64, inverse: bool| {
            let t = if inverse {
                k / self.pow(-i)
            } else {
                k * self.pow(i)
            };
            if t >= low && t <= high {
                out.push(t);
            }
            t > high
        };
        let multiples = 1..self.base as u32;
        'powers: while i <= j {
            if low > 0.0 {
                for k in multiples.clone() {
                    if push(f64::from(k), i, i < 0.0) {
                        break 'powers;
                    }
                }
            } else {
                for k in multiples.clone().rev() {
                    if push(f64::from(k), i, i > 0.0) {
                        break 'powers;
                    }
                }
            }
            i += 1.0;
        }
    }

    /// The step [`ticks`](Self::ticks)`(count)` takes; `None` if the
    /// domain or count give no ticks.
    #[must_use]
    pub fn tick_step(&self, count: f64) -> Option<LogStep> {
        let (low, high) = self.sorted();
        let (i, j) = (self.log(low), self.log(high));
        let positive = |step: f64| {
            let step = step.abs();
            (step.is_finite() && step > 0.0).then_some(step)
        };
        if count.is_nan()
            || count <= 0.0
            || !i.is_finite()
            || !j.is_finite()
        {
            return None;
        }
        if self.base.fract() == 0.0 && j - i < count {
            let mut multiples = Vec::new();
            self.multiples(low, high, &mut multiples);
            Some(if (multiples.len() as f64) * 2.0 < count {
                LogStep::Linear(positive(ticks::tick_step(
                    low, high, count,
                ))?)
            } else {
                LogStep::Multiples {
                    most: self.labels(count).most,
                }
            })
        } else {
            positive(ticks::tick_step(i, j, (j - i).min(count)))
                .map(LogStep::Powers)
        }
    }

    /// Every tick `step` apart in the domain, into `out` (cleared first),
    /// in domain order.
    pub fn ticks_every(&self, step: &LogStep, out: &mut Vec<f64>) {
        out.clear();
        let (low, high) = self.sorted();
        match *step {
            LogStep::Multiples { .. } => {
                self.multiples(low, high, out)
            }
            LogStep::Linear(step) => {
                ticks::every(low, high, step, out)
            }
            LogStep::Powers(n) => {
                ticks::every(self.log(low), self.log(high), n, out);
                for tick in out.iter_mut() {
                    *tick = self.pow(*tick);
                }
            }
        }
        if self.domain.1 < self.domain.0 {
            out.reverse();
        }
    }

    /// The domain, low end first.
    fn sorted(&self) -> (f64, f64) {
        let (a, b) = self.domain;
        (a.min(b), a.max(b))
    }

    /// `format` for the ticks: trimmed of trailing zeros for an integer
    /// base, unless it has a precision. D3 labels log ticks in SI
    /// ([`NumberFormat::si`]) by default.
    #[must_use]
    pub fn tick_format(&self, format: NumberFormat) -> NumberFormat {
        if self.base.fract() == 0.0 && !format.has_precision() {
            format.trim()
        } else {
            format
        }
    }

    /// Which of [`ticks`](Self::ticks)`(count)` to label: with many
    /// multiples per power the labels would crowd, so only those whose
    /// leading digit is small enough are, as d3-scale's `log.tickFormat`
    /// leaves the others blank.
    #[must_use]
    pub fn labels(&self, count: f64) -> LogLabels {
        let mut ticks = Vec::new();
        self.ticks(10.0, &mut ticks);
        LogLabels {
            scale: *self,
            most: (self.base * count / ticks.len() as f64).max(1.0),
        }
    }
}

/// How far apart a [`Log`] scale's ticks are, as
/// [`Log::tick_step`] chooses for a count: what
/// [`ticks`](Log::ticks) picks at that count, kept for another domain.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum LogStep {
    /// Every multiple of each power (1, 2, … 9 × 10ⁿ), labelling those
    /// whose leading digit is at most `most`: see [`Log::labels`].
    Multiples {
        /// The largest leading digit labelled.
        most: f64,
    },
    /// Every `n`th power: 1, 10, 100 in base ten for 1.
    Powers(f64),
    /// Every multiple of this step, as a linear scale's, for a domain
    /// within about a power.
    Linear(f64),
}

/// Which of a [`Log`] scale's ticks get a label: see [`Log::labels`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogLabels {
    scale: Log,
    /// The largest leading digit labelled.
    most: f64,
}

impl LogLabels {
    /// Whether the tick at `value` is labelled.
    #[must_use]
    pub fn shows(&self, value: f64) -> bool {
        let scale = &self.scale;
        let mut digit = value / scale.pow(js_round(scale.log(value)));
        if digit * scale.base < scale.base - 0.5 {
            digit *= scale.base;
        }
        digit <= self.most
    }
}

#[track_caller]
fn checked(domain: (f64, f64)) -> (f64, f64) {
    let (a, b) = domain;
    assert!(
        (a > 0.0 && b > 0.0) || (a < 0.0 && b < 0.0),
        "a log scale's domain can't include or cross zero, got {a}..{b}"
    );
    domain
}

/// A scale an axis can draw: where values go, which round values to tick
/// and how to label them. [`Linear`], [`Pow`] and [`Log`] are scales;
/// `Time`, with the `time` feature, supplies UTC date labels.
pub trait Scale {
    /// How its labels are written: [`NumberFormat`] for numbers.
    type Format;

    /// How far apart its ticks are: data units for [`Linear`] and
    /// [`Pow`], a [`LogStep`] for [`Log`], and a calendar `Interval` for
    /// `Time`.
    type Step: Clone
        + std::fmt::Debug
        + PartialEq
        + Send
        + Sync
        + 'static;

    /// The data values mapped from, in domain order.
    fn domain(&self) -> (f64, f64);

    /// The position of `value`.
    fn map(&self, value: f64) -> f64;

    /// The data value at `position`, extrapolating beyond the range.
    fn invert(&self, position: f64) -> f64;

    /// The positions it maps onto.
    fn range(&self) -> (f64, f64);

    /// This scale from `domain` instead, onto the same range.
    ///
    /// # Panics
    ///
    /// If the scale can't map `domain`, as a log scale can't one that
    /// includes zero.
    #[must_use]
    fn with_domain(self, domain: (f64, f64)) -> Self
    where
        Self: Sized;

    /// About `count` round values to tick, into `out` (cleared first).
    fn ticks(&self, count: f64, out: &mut Vec<f64>);

    /// The step [`ticks`](Self::ticks)`(count)` takes; `None` if the
    /// domain or count give no ticks.
    fn tick_step(&self, count: f64) -> Option<Self::Step>;

    /// Every tick `step` apart in the domain, into `out` (cleared first),
    /// in domain order: the same ticks however wide the domain is.
    fn ticks_every(&self, step: &Self::Step, out: &mut Vec<f64>);

    /// The format labels take unless one is given.
    fn default_format(&self) -> Self::Format;

    /// Each of `ticks`' labels in `format`, for about `count` ticks, into
    /// `out` (cleared first), in the same order and with one string per
    /// tick: empty for a tick the scale leaves unlabelled.
    fn tick_labels(
        &self,
        count: f64,
        format: &Self::Format,
        ticks: &[f64],
        out: &mut Vec<String>,
    );

    /// Each of `ticks`' labels in `format`, for ticks `step` apart, as
    /// [`tick_labels`](Self::tick_labels) labels them: the precision comes
    /// from the step, so a tick's label doesn't change with the domain's
    /// width.
    fn step_labels(
        &self,
        step: &Self::Step,
        format: &Self::Format,
        ticks: &[f64],
        out: &mut Vec<String>,
    );
}

/// Labels for a linear-like scale: `format` with its ticks' precision.
fn linear_labels(
    domain: (f64, f64),
    count: f64,
    format: &NumberFormat,
    ticks: &[f64],
    out: &mut Vec<String>,
) {
    let format = format.clone().for_ticks(domain.0, domain.1, count);
    out.clear();
    out.extend(ticks.iter().map(|&tick| format.format(tick)));
}

macro_rules! linear_like {
    ($($scale:ty),+) => {$(
        impl Scale for $scale {
            type Format = NumberFormat;
            type Step = f64;

            fn domain(&self) -> (f64, f64) { Self::domain(self) }

            fn map(&self, value: f64) -> f64 {
                Self::map(self, value)
            }

    fn invert(&self, position: f64) -> f64 { Self::invert(self, position) }

            fn range(&self) -> (f64, f64) {
                self.range
            }

            fn with_domain(self, domain: (f64, f64)) -> Self {
                Self::with_domain(self, domain)
            }

            fn ticks(&self, count: f64, out: &mut Vec<f64>) {
                Self::ticks(self, count, out);
            }

            fn tick_step(&self, count: f64) -> Option<f64> {
                let (start, stop) = self.domain;
                let step = ticks::tick_step(start, stop, count).abs();
                (count > 0.0 && step.is_finite() && step > 0.0)
                    .then_some(step)
            }

            fn ticks_every(&self, step: &f64, out: &mut Vec<f64>) {
                let (start, stop) = self.domain;
                ticks::every(start, stop, *step, out);
            }

            fn default_format(&self) -> NumberFormat {
                NumberFormat::fixed().grouped()
            }

            fn step_labels(
                &self,
                step: &f64,
                format: &NumberFormat,
                ticks: &[f64],
                out: &mut Vec<String>,
            ) {
                let (start, stop) = self.domain;
                let format = format.clone().for_step(*step, start, stop);
                out.clear();
                out.extend(ticks.iter().map(|&tick| format.format(tick)));
            }

            fn tick_labels(
                &self,
                count: f64,
                format: &NumberFormat,
                ticks: &[f64],
                out: &mut Vec<String>,
            ) {
                linear_labels(self.domain, count, format, ticks, out);
            }
        }
    )+};
}

linear_like!(Linear, Pow);

impl Scale for Log {
    type Format = NumberFormat;
    type Step = LogStep;

    fn with_domain(self, domain: (f64, f64)) -> Self {
        Self::with_domain(self, domain)
    }

    fn domain(&self) -> (f64, f64) {
        Self::domain(self)
    }

    fn map(&self, value: f64) -> f64 {
        Self::map(self, value)
    }

    fn invert(&self, position: f64) -> f64 {
        Self::invert(self, position)
    }

    fn range(&self) -> (f64, f64) {
        self.range
    }

    fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        Self::ticks(self, count, out);
    }

    fn tick_step(&self, count: f64) -> Option<LogStep> {
        Self::tick_step(self, count)
    }

    fn ticks_every(&self, step: &LogStep, out: &mut Vec<f64>) {
        Self::ticks_every(self, step, out);
    }

    /// SI prefixes, as D3 labels log scales.
    fn default_format(&self) -> NumberFormat {
        NumberFormat::si()
    }

    fn tick_labels(
        &self,
        count: f64,
        format: &NumberFormat,
        ticks: &[f64],
        out: &mut Vec<String>,
    ) {
        let format = self.tick_format(format.clone());
        let shown = Self::labels(self, count);
        out.clear();
        out.extend(ticks.iter().map(|&tick| {
            if shown.shows(tick) {
                format.format(tick)
            } else {
                String::new()
            }
        }));
    }

    fn step_labels(
        &self,
        step: &LogStep,
        format: &NumberFormat,
        ticks: &[f64],
        out: &mut Vec<String>,
    ) {
        let format = self.tick_format(format.clone());
        let shown = match *step {
            LogStep::Multiples { most } => {
                Some(LogLabels { scale: *self, most })
            }
            LogStep::Powers(_) | LogStep::Linear(_) => None,
        };
        out.clear();
        out.extend(ticks.iter().map(|&tick| {
            if shown.is_none_or(|shown| shown.shows(tick)) {
                format.format(tick)
            } else {
                String::new()
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `scale`'s ticks for `count`, then the ticks at the step it took.
    fn both<S: Scale>(scale: &S, count: f64) -> (Vec<f64>, Vec<f64>) {
        let (mut ticks, mut every) = (Vec::new(), Vec::new());
        scale.ticks(count, &mut ticks);
        let step =
            scale.tick_step(count).expect("the domain has ticks");
        scale.ticks_every(&step, &mut every);
        (ticks, every)
    }

    #[test]
    fn ticks_at_the_step_a_count_takes_are_the_ticks_for_that_count()
    {
        for count in [2.0, 3.5, 5.0, 10.0, 17.0] {
            for domain in
                [(0.0, 1.0), (-3.7, 12.2), (1e6, 3.4e6), (5.0, -5.0)]
            {
                let linear = Linear::new(domain, (0.0, 1.0));
                let (ticks, every) = both(&linear, count);
                assert_eq!(ticks, every, "linear {domain:?} {count}");
                let pow = Pow::new(domain, (0.0, 1.0), 0.5);
                let (ticks, every) = both(&pow, count);
                assert_eq!(ticks, every, "pow {domain:?} {count}");
            }
            // Multiples, linear and spread powers, and a negative domain.
            for domain in
                [(1.0, 100.0), (2.0, 5.0), (1.0, 1e12), (-1e3, -1.0)]
            {
                let log = Log::new(domain, (0.0, 1.0));
                let (ticks, every) = both(&log, count);
                assert_eq!(ticks, every, "log {domain:?} {count}");
            }
        }
    }

    #[test]
    fn a_step_keeps_its_ticks_and_labels_over_a_wider_domain() {
        let start = Linear::new((0.0, 10.0), (0.0, 400.0));
        let step = start.tick_step(5.0).unwrap();
        assert_eq!(step, 2.0);
        let wide = start.with_domain((-15.0, 33.0));
        let mut ticks = Vec::new();
        wide.ticks_every(&step, &mut ticks);
        assert_eq!(ticks.first(), Some(&-14.0));
        assert_eq!(ticks.last(), Some(&32.0));
        assert_eq!(ticks.len(), 24);
        // Precision follows the step, not the domain: 0.1 apart is one
        // decimal however few ticks the domain holds, and 0.3 is exact.
        let fine = Linear::new((0.0, 100.0), (0.0, 1.0));
        fine.ticks_every(&0.1, &mut ticks);
        assert_eq!(ticks[3], 0.3);
        let mut labels = Vec::new();
        Linear::new((0.0, 0.25), (0.0, 1.0)).step_labels(
            &0.1,
            &NumberFormat::fixed(),
            &[0.1, 0.2],
            &mut labels,
        );
        assert_eq!(labels, ["0.1", "0.2"]);
        // A log step labels the same multiples over a wider domain.
        let log = Log::new((1.0, 100.0), (0.0, 1.0));
        let step = log.tick_step(10.0).unwrap();
        assert!(matches!(step, LogStep::Multiples { .. }));
        let format = NumberFormat::si();
        let mut start = (Vec::new(), Vec::new());
        log.ticks(10.0, &mut start.0);
        log.tick_labels(10.0, &format, &start.0, &mut start.1);
        let wide = log.with_domain((1.0, 10_000.0));
        wide.ticks_every(&step, &mut ticks);
        assert_eq!(ticks.len(), 37);
        wide.step_labels(&step, &format, &ticks, &mut labels);
        let shown = |ticks: &[f64], labels: &[String]| -> Vec<f64> {
            ticks
                .iter()
                .zip(labels)
                .filter(|(tick, label)| {
                    **tick <= 100.0 && !label.is_empty()
                })
                .map(|(tick, _)| *tick)
                .collect()
        };
        assert_eq!(shown(&ticks, &labels), shown(&start.0, &start.1));
    }

    #[test]
    fn scales_supply_ticks_and_default_labels_generically() {
        fn check<S: Scale>(scale: S, expected: &[&str]) {
            let mut ticks = vec![f64::NAN];
            scale.ticks(3.0, &mut ticks);
            let mut labels = vec!["stale".to_owned()];
            scale.tick_labels(
                3.0,
                &scale.default_format(),
                &ticks,
                &mut labels,
            );
            assert_eq!(labels, expected);
            assert_eq!(scale.range(), (0.0, 100.0));
            assert_eq!(scale.map(ticks[0]), 0.0);
        }
        // d3.scaleLinear([0, 1], [0, 100]) and
        // d3.scalePow([0, 1], [0, 100]).exponent(2):
        // s.ticks(3).map(s.tickFormat(3)).
        check(
            Linear::new((0.0, 1.0), (0.0, 100.0)),
            &["0.0", "0.5", "1.0"],
        );
        check(
            Pow::new((0.0, 1.0), (0.0, 100.0), 2.0),
            &["0.0", "0.5", "1.0"],
        );
        // d3.scaleLog([1, 1000], [0, 100]): same calls.
        check(
            Log::new((1.0, 1000.0), (0.0, 100.0)),
            &["1", "10", "100", "1k"],
        );
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    fn ticks_of(scale: impl Fn(&mut Vec<f64>)) -> Vec<f64> {
        let mut out = vec![f64::NAN];
        scale(&mut out);
        out
    }

    /// Labels for `ticks` as `format` writes them, blank where `shows`
    /// says not.
    fn labels(
        ticks: &[f64],
        format: &NumberFormat,
        shows: impl Fn(f64) -> bool,
    ) -> Vec<String> {
        ticks
            .iter()
            .map(|&tick| {
                if shows(tick) {
                    format.format(tick)
                } else {
                    String::new()
                }
            })
            .collect()
    }

    /// Expected values from d3-scale 4.0, its calls in the comments.
    #[test]
    fn linear_matches_d3() {
        // d3.scaleLinear().domain([3.2, 487]).range([400, 0])
        let y = Linear::new((3.2, 487.0), (400.0, 0.0));
        assert_eq!(y.map(3.2), 400.0);
        assert!(close(y.map(250.0), 195.948_739_148_408_44));
        assert_eq!(y.map(487.0), 0.0);
        assert!(close(y.map(600.0), -93.427_035_965_274_83));
        assert!(close(y.invert(200.0), 245.1));
        let y = y.nice(5.0);
        assert_eq!(y.domain(), (0.0, 500.0));
        assert_eq!(y.map(250.0), 200.0);
        // y.ticks(5).map(y.tickFormat(5, "$~f"))
        let format = y.tick_format(
            5.0,
            NumberFormat::fixed().currency("$").trim(),
        );
        let ticks = ticks_of(|out| y.ticks(5.0, out));
        assert_eq!(
            labels(&ticks, &format, |_| true),
            ["$0", "$100", "$200", "$300", "$400", "$500"]
        );
    }

    #[test]
    fn tick_formats_match_d3() {
        let cases: [(f64, f64, f64, NumberFormat, &[&str]); 4] = [
            // tickFormat(5, "%") over [0, 0.3]
            (
                0.3,
                0.0,
                5.0,
                NumberFormat::percent(),
                &["0%", "5%", "10%", "15%", "20%", "25%", "30%"],
            ),
            // tickFormat(5, "s") over [0, 1.2e6]
            (
                1.2e6,
                0.0,
                5.0,
                NumberFormat::si(),
                &[
                    "0.0M", "0.2M", "0.4M", "0.6M", "0.8M", "1.0M",
                    "1.2M",
                ],
            ),
            // tickFormat(4, "s") over [-1e-3, 1e-3]
            (
                1e-3,
                -1e-3,
                4.0,
                NumberFormat::si(),
                &["−1.0m", "−0.5m", "0.0m", "0.5m", "1.0m"],
            ),
            // tickFormat(10, ",f") over [0, 1]
            (
                1.0,
                0.0,
                10.0,
                NumberFormat::fixed().grouped(),
                &[
                    "0.0", "0.1", "0.2", "0.3", "0.4", "0.5", "0.6",
                    "0.7", "0.8", "0.9", "1.0",
                ],
            ),
        ];
        for (stop, start, count, format, expected) in cases {
            let scale = Linear::new((start, stop), (0.0, 1.0));
            let format = scale.tick_format(count, format);
            let ticks = ticks_of(|out| scale.ticks(count, out));
            assert_eq!(labels(&ticks, &format, |_| true), expected);
        }
    }

    #[test]
    fn pow_and_sqrt_match_d3() {
        // d3.scalePow().exponent(2).domain([-2, 4]).range([0, 100])
        let square = Pow::new((-2.0, 4.0), (0.0, 100.0), 2.0);
        assert!(close(square.map(-1.0), 15.0));
        assert!(close(square.map(0.0), 20.0));
        assert!(close(square.map(3.0), 65.0));
        assert!(close(square.invert(50.0), 2.449_489_742_783_178));
        // d3.scaleSqrt().domain([0, 100]).range([0, 20])
        let root = Pow::sqrt((0.0, 100.0), (0.0, 20.0));
        assert_eq!(root.map(25.0), 10.0);
        assert!(close(root.map(50.0), 14.142_135_623_730_951));
        assert_eq!(root.invert(10.0), 25.0);
    }

    #[test]
    fn log_maps_and_nices_as_d3() {
        // d3.scaleLog().domain([1, 1000]).range([0, 300])
        let y = Log::new((1.0, 1000.0), (0.0, 300.0));
        assert!(close(y.map(10.0), 100.0));
        assert!(close(y.map(500.0), 269.897_000_433_601_9));
        assert!(close(y.invert(150.0), 31.622_776_601_683_79));
        let nice = |domain, base| {
            Log::new(domain, (0.0, 1.0))
                .with_base(base)
                .nice()
                .domain()
        };
        assert_eq!(nice((3.0, 870.0), 10.0), (1.0, 1000.0));
        assert_eq!(nice((870.0, 3.0), 10.0), (1000.0, 1.0));
        assert_eq!(nice((-870.0, -3.0), 10.0), (-1000.0, -1.0));
        assert_eq!(nice((3.0, 870.0), 2.0), (2.0, 1024.0));
    }

    /// Expected values from d3-scale 4.0:
    /// `d3.scaleLog().domain(domain).ticks(count)`.
    #[test]
    fn log_ticks_match_d3() {
        let ticks = |domain, count| {
            ticks_of(|out| {
                Log::new(domain, (0.0, 1.0)).ticks(count, out)
            })
        };
        let multiples = |powers: std::ops::Range<i32>| -> Vec<f64> {
            powers
                .flat_map(|power| {
                    (1..10).map(move |k| {
                        f64::from(k) * 10f64.powi(power)
                    })
                })
                .collect()
        };
        let mut up_to_100 = multiples(0..2);
        up_to_100.push(100.0);
        assert_eq!(ticks((1.0, 100.0), 3.0), up_to_100);
        assert_eq!(ticks((1.0, 100.0), 10.0), up_to_100);
        let mut up_to_1e9 = multiples(0..9);
        up_to_1e9.push(1e9);
        assert_eq!(ticks((1.0, 1e9), 10.0), up_to_1e9);
        assert_eq!(
            ticks((1.0, 1e9), 3.0),
            [1.0, 100.0, 1e4, 1e6, 1e8]
        );
        assert_eq!(
            ticks((0.5, 20.0), 10.0),
            [
                0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 2.0, 3.0, 4.0, 5.0,
                6.0, 7.0, 8.0, 9.0, 10.0, 20.0
            ]
        );
        let mut negative: Vec<f64> =
            up_to_100.iter().map(|tick| -tick).collect();
        negative.reverse();
        assert_eq!(ticks((-100.0, -1.0), 10.0), negative);
        let mut down: Vec<f64> = multiples(0..3);
        down.push(1000.0);
        down.reverse();
        assert_eq!(ticks((1000.0, 1.0), 10.0), down);
        assert_eq!(
            ticks((3.0, 7.0), 10.0),
            [3.0, 4.0, 5.0, 6.0, 7.0]
        );
        let base2 = |domain, count| {
            ticks_of(|out| {
                Log::new(domain, (0.0, 1.0))
                    .with_base(2.0)
                    .ticks(count, out);
            })
        };
        assert_eq!(
            base2((1.0, 100.0), 10.0),
            [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0]
        );
        assert_eq!(
            base2((1.0, 1e6), 5.0),
            [1.0, 32.0, 1024.0, 32768.0]
        );
    }

    /// Expected values from d3-scale 4.0:
    /// `scale.ticks(10).map(scale.tickFormat(count))`.
    #[test]
    fn log_labels_match_d3() {
        let labelled = |domain, count| {
            let scale = Log::new(domain, (0.0, 1.0));
            let ticks = ticks_of(|out| scale.ticks(10.0, out));
            let format = scale.tick_format(NumberFormat::si());
            let shown = scale.labels(count);
            labels(&ticks, &format, |tick| shown.shows(tick))
        };
        let blanks = |n| std::iter::repeat_n("", n);
        let expected =
            |groups: &[&[&str]], last: &str| -> Vec<String> {
                let mut out = Vec::new();
                for group in groups {
                    out.extend(
                        group
                            .iter()
                            .copied()
                            .chain(blanks(9 - group.len())),
                    );
                }
                out.push(last);
                out.into_iter().map(str::to_owned).collect()
            };
        assert_eq!(
            labelled((1.0, 1000.0), 10.0),
            expected(
                &[
                    &["1", "2", "3"],
                    &["10", "20", "30"],
                    &["100", "200", "300"]
                ],
                "1k"
            )
        );
        assert_eq!(
            labelled((1.0, 1000.0), 3.0),
            expected(&[&["1"], &["10"], &["100"]], "1k")
        );
        assert_eq!(
            labelled((0.01, 100.0), 10.0),
            expected(
                &[
                    &["10m", "20m"],
                    &["100m", "200m"],
                    &["1", "2"],
                    &["10", "20"]
                ],
                "100"
            )
        );
    }

    #[test]
    #[should_panic(expected = "can't include or cross zero")]
    fn a_log_domain_across_zero_is_refused() {
        let _ = Log::new((-1.0, 1.0), (0.0, 1.0));
    }
}
