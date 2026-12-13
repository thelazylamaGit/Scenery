//! UTC calendar scales and labels, with values expressed as Unix milliseconds.

use std::sync::Arc;

use jiff::{Timestamp, civil::DateTime, fmt::strtime, tz::Offset};

use crate::{Linear, Scale, tick_step};

const SECOND: f64 = 1_000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
// D3 uses approximate durations only to select a calendar interval.
const MONTH: f64 = 30.0 * DAY;
const YEAR: f64 = 365.0 * DAY;

/// Maps Unix milliseconds onto positions, with ticks aligned to the UTC calendar.
///
/// Like D3's `scaleUtc`, mapping is linear and ticks range from milliseconds
/// to years. Weeks begin on Sunday; two-day ticks align to the Unix epoch.
/// Calendar operations use Jiff's supported timestamp range (years -9999
/// through 9999). Invalid or out-of-range domains yield no ticks.
///
/// # Examples
///
/// ```
/// use scenery_chart::{Time, jiff::Timestamp};
/// let start: Timestamp = "2024-01-01T00:00:00Z".parse()?;
/// let end: Timestamp = "2025-01-01T00:00:00Z".parse()?;
/// let x = Time::new((start.as_millisecond() as f64, end.as_millisecond() as f64), (0.0, 800.0));
/// let mut ticks = Vec::new();
/// x.ticks(4.0, &mut ticks);
/// assert_eq!(ticks.len(), 5); // January, April, July, October, January.
/// # Ok::<(), scenery_chart::jiff::Error>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Time {
    linear: Linear,
}

impl Time {
    /// A scale from `domain` in Unix milliseconds onto `range` in canvas units.
    #[must_use]
    pub fn new(domain: (f64, f64), range: (f64, f64)) -> Self {
        Self {
            linear: Linear::new(domain, range),
        }
    }

    /// The domain in Unix milliseconds.
    #[must_use]
    pub fn domain(&self) -> (f64, f64) {
        self.linear.domain()
    }

    /// The positions mapped onto.
    #[must_use]
    pub fn range(&self) -> (f64, f64) {
        self.linear.range()
    }

    /// This scale from `domain` in Unix milliseconds instead.
    #[must_use]
    pub fn with_domain(self, domain: (f64, f64)) -> Self {
        Self {
            linear: self.linear.with_domain(domain),
        }
    }

    /// This scale onto `range` instead.
    #[must_use]
    pub fn with_range(self, range: (f64, f64)) -> Self {
        Self {
            linear: self.linear.with_range(range),
        }
    }

    /// The position of `value`, in Unix milliseconds, extrapolating beyond the domain.
    #[must_use]
    pub fn map(&self, value: f64) -> f64 {
        self.linear.map(value)
    }

    /// The Unix milliseconds at `position`, including fractional milliseconds.
    #[must_use]
    pub fn invert(&self, position: f64) -> f64 {
        self.linear.invert(position)
    }

    /// About `count` UTC calendar ticks, into `out` (cleared first).
    ///
    /// Both ends are inclusive. Reversed domains produce reversed ticks;
    /// nonpositive or nonfinite counts produce none.
    pub fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        out.clear();
        let (a, b) = self.domain();
        if !a.is_finite() || !b.is_finite() {
            return;
        }
        let (start, stop) = (a.min(b), a.max(b));
        let Some(interval) = Calendar::select(start, stop, count)
        else {
            return;
        };
        self.every(interval, out);
    }

    /// The interval [`ticks`](Self::ticks)`(count)` takes; `None` if the
    /// domain or count give no ticks.
    #[must_use]
    pub fn tick_step(&self, count: f64) -> Option<Interval> {
        let (a, b) = self.domain();
        if !a.is_finite() || !b.is_finite() {
            return None;
        }
        Calendar::select(a.min(b), a.max(b), count).map(Interval)
    }

    /// Every tick `interval` apart in the domain, into `out` (cleared
    /// first), in domain order.
    pub fn ticks_every(
        &self,
        interval: &Interval,
        out: &mut Vec<f64>,
    ) {
        out.clear();
        let (a, b) = self.domain();
        if a.is_finite() && b.is_finite() {
            self.every(interval.0, out);
        }
    }

    /// Every tick `interval` apart in the finite domain, into `out`.
    fn every(&self, interval: Calendar, out: &mut Vec<f64>) {
        let (a, b) = self.domain();
        let (start, stop) = (a.min(b), a.max(b));
        let Some(mut at) = interval.ceil(start) else {
            return;
        };
        while at <= stop {
            // An interval too fine for the domain gives nothing rather
            // than millions of ticks.
            if out.len() > 100_000 {
                out.clear();
                return;
            }
            out.push(at);
            let Some(next) = interval.next(at) else { break };
            if next <= at {
                break;
            }
            at = next;
        }
        if b < a {
            out.reverse();
        }
    }

    /// Widens the domain to the calendar interval selected for `count` ticks.
    ///
    /// Keeps the domain when the count or dates are invalid, or rounding would
    /// leave Jiff's supported timestamp range.
    #[must_use]
    pub fn nice(self, count: f64) -> Self {
        let (a, b) = self.domain();
        if !a.is_finite() || !b.is_finite() {
            return self;
        }
        let Some(interval) =
            Calendar::select(a.min(b), a.max(b), count)
        else {
            return self;
        };
        let (Some(low), Some(high)) =
            (interval.floor(a.min(b)), interval.ceil(a.max(b)))
        else {
            return self;
        };
        self.with_domain(if b < a {
            (high, low)
        } else {
            (low, high)
        })
    }
}

/// UTC tick labels: D3's multi-scale format, or a validated Jiff strftime pattern.
///
/// The default chooses milliseconds, seconds, time, weekday, month or year
/// according to each tick's calendar boundary. A custom pattern can include
/// context, such as `%b %Y` for `Mar 2007` or `%d %b` for `14 Mar`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeFormat {
    pattern: Option<Arc<str>>,
}

impl TimeFormat {
    /// Uses a Jiff strftime `pattern` for every label.
    ///
    /// # Errors
    ///
    /// Returns an error if the pattern cannot format a UTC timestamp.
    pub fn new(
        pattern: impl Into<Arc<str>>,
    ) -> Result<Self, jiff::Error> {
        let pattern = pattern.into();
        strtime::format(pattern.as_ref(), Timestamp::UNIX_EPOCH)?;
        Ok(Self {
            pattern: Some(pattern),
        })
    }

    /// Labels `value` in Unix milliseconds, or an empty string for an invalid date.
    #[must_use]
    pub fn format(&self, value: f64) -> String {
        let Some(ts) = timestamp(value) else {
            return String::new();
        };
        let dt = Offset::UTC.to_datetime(ts);
        let pattern = if let Some(pattern) = &self.pattern {
            pattern.as_ref()
        } else if dt.millisecond() != 0 {
            return format!(".{:03}", dt.millisecond());
        } else if dt.second() != 0 {
            ":%S"
        } else if dt.minute() != 0 {
            "%I:%M"
        } else if dt.hour() != 0 {
            "%I %p"
        } else if dt.day() != 1 {
            if dt.weekday().to_sunday_zero_offset() == 0 {
                "%b %d"
            } else {
                "%a %d"
            }
        } else if dt.month() != 1 {
            "%B"
        } else {
            "%Y"
        };
        strtime::format(pattern, ts)
            .expect("pattern was validated for a UTC timestamp")
    }
}

impl Scale for Time {
    type Format = TimeFormat;
    type Step = Interval;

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
        Self::range(self)
    }
    fn ticks(&self, count: f64, out: &mut Vec<f64>) {
        Self::ticks(self, count, out);
    }
    fn tick_step(&self, count: f64) -> Option<Interval> {
        Self::tick_step(self, count)
    }
    fn ticks_every(&self, step: &Interval, out: &mut Vec<f64>) {
        Self::ticks_every(self, step, out);
    }
    fn default_format(&self) -> TimeFormat {
        TimeFormat::default()
    }
    fn tick_labels(
        &self,
        _count: f64,
        format: &TimeFormat,
        ticks: &[f64],
        out: &mut Vec<String>,
    ) {
        out.clear();
        out.extend(ticks.iter().map(|&value| format.format(value)));
    }
    fn step_labels(
        &self,
        _step: &Interval,
        format: &TimeFormat,
        ticks: &[f64],
        out: &mut Vec<String>,
    ) {
        self.tick_labels(0.0, format, ticks, out);
    }
}

fn timestamp(value: f64) -> Option<Timestamp> {
    if !value.is_finite() {
        return None;
    }
    Timestamp::from_millisecond(value.floor() as i64).ok()
}

fn millis(dt: DateTime) -> Option<f64> {
    Some(Offset::UTC.to_timestamp(dt).ok()?.as_millisecond() as f64)
}

/// How far apart a [`Time`] scale's ticks are: a number of calendar
/// units, in UTC. Months count from January and years from year 0;
/// shorter units count from the Unix epoch, except weeks, which start on
/// Sunday, as the time scale's own ticks do.
///
/// ```
/// use scenery_chart::{Interval, Scale, Time, jiff::Timestamp};
/// let start: Timestamp = "2024-01-01T00:00:00Z".parse()?;
/// let end: Timestamp = "2025-01-01T00:00:00Z".parse()?;
/// let x = Time::new((start.as_millisecond() as f64, end.as_millisecond() as f64), (0.0, 800.0));
/// let mut ticks = Vec::new();
/// x.ticks_every(&Interval::months(3), &mut ticks);
/// assert_eq!(ticks.len(), 5); // January, April, July, October, January.
/// # Ok::<(), scenery_chart::jiff::Error>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval(Calendar);

impl Interval {
    /// Every `n` seconds.
    ///
    /// # Panics
    ///
    /// If `n` is zero.
    #[must_use]
    #[track_caller]
    pub fn seconds(n: u32) -> Self {
        Self::fixed(n, SECOND, 0.0)
    }

    /// Every `n` minutes.
    ///
    /// # Panics
    ///
    /// If `n` is zero.
    #[must_use]
    #[track_caller]
    pub fn minutes(n: u32) -> Self {
        Self::fixed(n, MINUTE, 0.0)
    }

    /// Every `n` hours.
    ///
    /// # Panics
    ///
    /// If `n` is zero.
    #[must_use]
    #[track_caller]
    pub fn hours(n: u32) -> Self {
        Self::fixed(n, HOUR, 0.0)
    }

    /// Every `n` days, at midnight.
    ///
    /// # Panics
    ///
    /// If `n` is zero.
    #[must_use]
    #[track_caller]
    pub fn days(n: u32) -> Self {
        Self::fixed(n, DAY, 0.0)
    }

    /// Every `n` weeks, on Sunday at midnight.
    ///
    /// # Panics
    ///
    /// If `n` is zero.
    #[must_use]
    #[track_caller]
    pub fn weeks(n: u32) -> Self {
        // The Unix epoch was a Thursday; Sundays are three days later.
        Self::fixed(n, 7.0 * DAY, 3.0 * DAY)
    }

    /// Every `n` months, on the first at midnight.
    ///
    /// # Panics
    ///
    /// If `n` is zero or above `i32::MAX`.
    #[must_use]
    #[track_caller]
    pub fn months(n: u32) -> Self {
        Self(Calendar::Months(Self::count(n)))
    }

    /// Every `n` years, on 1 January at midnight.
    ///
    /// # Panics
    ///
    /// If `n` is zero or above `i32::MAX`.
    #[must_use]
    #[track_caller]
    pub fn years(n: u32) -> Self {
        Self(Calendar::Years(Self::count(n)))
    }

    #[track_caller]
    fn fixed(n: u32, unit: f64, offset: f64) -> Self {
        Self::count(n);
        Self(Calendar::Fixed {
            step: f64::from(n) * unit,
            offset,
        })
    }

    #[track_caller]
    fn count(n: u32) -> i32 {
        assert!(n > 0, "an interval needs at least one unit");
        i32::try_from(n).expect("an interval's count fits an i32")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Calendar {
    Fixed { step: f64, offset: f64 },
    Months(i32),
    Years(i32),
}

impl Calendar {
    fn select(start: f64, stop: f64, count: f64) -> Option<Self> {
        timestamp(start)?;
        timestamp(stop)?;
        if !count.is_finite() || count <= 0.0 {
            return None;
        }
        let target = (stop - start) / count;
        let fixed = |step| Self::Fixed { step, offset: 0.0 };
        let intervals = [
            (SECOND, fixed(SECOND)),
            (5.0 * SECOND, fixed(5.0 * SECOND)),
            (15.0 * SECOND, fixed(15.0 * SECOND)),
            (30.0 * SECOND, fixed(30.0 * SECOND)),
            (MINUTE, fixed(MINUTE)),
            (5.0 * MINUTE, fixed(5.0 * MINUTE)),
            (15.0 * MINUTE, fixed(15.0 * MINUTE)),
            (30.0 * MINUTE, fixed(30.0 * MINUTE)),
            (HOUR, fixed(HOUR)),
            (3.0 * HOUR, fixed(3.0 * HOUR)),
            (6.0 * HOUR, fixed(6.0 * HOUR)),
            (12.0 * HOUR, fixed(12.0 * HOUR)),
            (DAY, fixed(DAY)),
            (2.0 * DAY, fixed(2.0 * DAY)),
            (
                7.0 * DAY,
                Self::Fixed {
                    step: 7.0 * DAY,
                    offset: 3.0 * DAY,
                },
            ),
            (MONTH, Self::Months(1)),
            (3.0 * MONTH, Self::Months(3)),
            (YEAR, Self::Years(1)),
        ];
        let index = intervals
            .partition_point(|&(duration, _)| duration <= target);
        Some(if index == 0 {
            fixed(tick_step(start, stop, count).max(1.0))
        } else if index == intervals.len() {
            Self::Years(
                tick_step(start / YEAR, stop / YEAR, count).max(1.0)
                    as i32,
            )
        } else if target / intervals[index - 1].0
            < intervals[index].0 / target
        {
            intervals[index - 1].1
        } else {
            intervals[index].1
        })
    }

    fn floor(self, value: f64) -> Option<f64> {
        let dt = Offset::UTC.to_datetime(timestamp(value)?);
        let at = match self {
            Self::Fixed { step, offset } => {
                ((value - offset) / step).floor() * step + offset
            }
            Self::Months(step) => millis(
                DateTime::new(
                    dt.year(),
                    (((i32::from(dt.month()) - 1) / step) * step + 1)
                        as i8,
                    1,
                    0,
                    0,
                    0,
                    0,
                )
                .ok()?,
            )?,
            Self::Years(step) => millis(
                DateTime::new(
                    (i32::from(dt.year()).div_euclid(step) * step)
                        .try_into()
                        .ok()?,
                    1,
                    1,
                    0,
                    0,
                    0,
                    0,
                )
                .ok()?,
            )?,
        };
        timestamp(at)?;
        Some(at)
    }

    fn ceil(self, value: f64) -> Option<f64> {
        let floor = self.floor(value)?;
        if floor < value {
            self.next(floor)
        } else {
            Some(floor)
        }
    }

    fn next(self, value: f64) -> Option<f64> {
        let dt = Offset::UTC.to_datetime(timestamp(value)?);
        let at = match self {
            Self::Fixed { step, .. } => value + step,
            Self::Months(step) => millis(
                dt.checked_add(jiff::Span::new().months(step))
                    .ok()?,
            )?,
            Self::Years(step) => millis(
                dt.checked_add(
                    jiff::Span::new().try_years(step).ok()?,
                )
                .ok()?,
            )?,
        };
        timestamp(at)?;
        Some(at)
    }
}
