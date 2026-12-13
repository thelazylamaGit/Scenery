//! Round tick values across an interval, as d3-array's `ticks`,
//! `tickIncrement` and `tickStep` choose them, and d3-scale's `nice`.

/// Where the step's leading digit switches from 1 to 2, 2 to 5 and 5 to
/// 10: the geometric midpoints, so the chosen step is the one nearest the
/// requested count. `Math.sqrt(2)`, `Math.sqrt(10)` and `Math.sqrt(50)`.
const E2: f64 = std::f64::consts::SQRT_2;
const E5: f64 = 3.162_277_660_168_379_5;
const E10: f64 = 7.071_067_811_865_475_5;

/// About `count` round values from `start` to `stop`, both included if
/// round, into `out` (cleared first): multiples of 1, 2 or 5 times a power
/// of ten, in the interval's direction. `count` may be fractional, as a
/// plot's length over a spacing is. As d3-array's `ticks`.
///
/// ```
/// let mut out = Vec::new();
/// scenery_chart::ticks(0.0, 1.0, 5.0, &mut out);
/// assert_eq!(out, [0.0, 0.2, 0.4, 0.6, 0.8, 1.0]);
/// scenery_chart::ticks(10.0, -10.0, 4.0, &mut out);
/// assert_eq!(out, [10.0, 5.0, 0.0, -5.0, -10.0]);
/// ```
pub fn ticks(start: f64, stop: f64, count: f64, out: &mut Vec<f64>) {
    out.clear();
    if count.is_nan() || count <= 0.0 {
        return;
    }
    if start == stop {
        out.push(start);
        return;
    }
    let reverse = stop < start;
    let (low, high) = if reverse {
        (stop, start)
    } else {
        (start, stop)
    };
    let Spec { first, last, step } = spec(low, high, count);
    if first.is_nan() || last.is_nan() || last < first {
        return;
    }
    // At most a little over `count` (the step is the nearest round one),
    // so the conversion to a length can't overflow for a sane count.
    let n = (last - first) as usize + 1;
    out.extend((0..n).map(|i| {
        let index = if reverse {
            last - i as f64
        } else {
            first + i as f64
        };
        step.value(index)
    }));
}

/// Every multiple of `step` from `start` to `stop`, both included if
/// multiples, into `out` (cleared first), in the interval's direction.
/// A step dividing 1 (0.1, 0.25) is stepped by its inverse, so 0.3 comes
/// out as 3 / 10 rather than 3 × 0.1. Nothing for a step that isn't finite
/// and positive.
pub(crate) fn every(
    start: f64,
    stop: f64,
    step: f64,
    out: &mut Vec<f64>,
) {
    out.clear();
    if !(step.is_finite()
        && step > 0.0
        && start.is_finite()
        && stop.is_finite())
    {
        return;
    }
    let (low, high) = (start.min(stop), start.max(stop));
    let inverse = (1.0 / step).round();
    let exact =
        step < 1.0 && (1.0 / inverse - step).abs() <= step * 1e-9;
    let (first, last) = if exact {
        ((low * inverse).ceil(), (high * inverse).floor())
    } else {
        ((low / step).ceil(), (high / step).floor())
    };
    // A step too fine for the interval gives nothing rather than
    // millions of ticks.
    if last.is_nan()
        || first.is_nan()
        || last < first
        || last - first > 1e5
    {
        return;
    }
    let n = (last - first) as usize + 1;
    out.extend((0..n).map(|i| {
        let k = first + i as f64;
        if exact { k / inverse } else { k * step }
    }));
    if stop < start {
        out.reverse();
    }
}

/// The distance between the ticks [`ticks`] picks from `start` to `stop`
/// (`start <= stop`) as an increment: positive for a step of 1 or more, and
/// for a fraction the negated number of steps in 1 (-10 for 0.1), which
/// stays exact where 0.1 isn't. As d3-array's `tickIncrement`.
///
/// ```
/// assert_eq!(scenery_chart::tick_increment(0.0, 100.0, 10.0), 10.0);
/// assert_eq!(scenery_chart::tick_increment(0.0, 1.0, 10.0), -10.0);
/// ```
#[must_use]
pub fn tick_increment(start: f64, stop: f64, count: f64) -> f64 {
    match spec(start, stop, count).step {
        Step::Times(step) => step,
        Step::Over(steps) => -steps,
    }
}

/// The distance between the ticks [`ticks`] picks, negative if `stop` is
/// below `start`. As d3-array's `tickStep`.
///
/// ```
/// assert_eq!(scenery_chart::tick_step(0.0, 1.0, 10.0), 0.1);
/// assert_eq!(scenery_chart::tick_step(100.0, 0.0, 10.0), -10.0);
/// ```
#[must_use]
pub fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let reverse = stop < start;
    let increment = if reverse {
        tick_increment(stop, start, count)
    } else {
        tick_increment(start, stop, count)
    };
    let step = if increment < 0.0 {
        1.0 / -increment
    } else {
        increment
    };
    if reverse { -step } else { step }
}

/// The interval from `start` to `stop` widened to the nearest ticks
/// outside it, for about `count` ticks, so it starts and ends on round
/// values. Keeps the interval's direction. As d3-scale's
/// `continuous.nice`.
///
/// ```
/// assert_eq!(scenery_chart::nice(3.2, 487.0, 5.0), (0.0, 500.0));
/// assert_eq!(scenery_chart::nice(0.93, 0.12, 10.0), (1.0, 0.1));
/// ```
#[must_use]
pub fn nice(start: f64, stop: f64, count: f64) -> (f64, f64) {
    let reverse = stop < start;
    let (mut low, mut high) = if reverse {
        (stop, start)
    } else {
        (start, stop)
    };
    let mut previous = None;
    // Widening can change the step; D3 keeps the widened interval only
    // once the step settles, within ten rounds, and the given one if it
    // doesn't (as for an empty interval, whose step isn't finite).
    for _ in 0..10 {
        let increment = tick_increment(low, high, count);
        if previous == Some(increment) {
            return if reverse { (high, low) } else { (low, high) };
        }
        if increment > 0.0 {
            low = (low / increment).floor() * increment;
            high = (high / increment).ceil() * increment;
        } else if increment < 0.0 {
            low = (low * increment).ceil() / increment;
            high = (high * increment).floor() / increment;
        } else {
            break;
        }
        previous = Some(increment);
    }
    (start, stop)
}

/// A tick step, kept so the ticks it makes are exact: a round step times
/// an index, or an index over a number of steps per unit.
#[derive(Clone, Copy, Debug)]
enum Step {
    Times(f64),
    Over(f64),
}

impl Step {
    fn value(self, index: f64) -> f64 {
        match self {
            Self::Times(step) => index * step,
            Self::Over(steps) => index / steps,
        }
    }
}

/// The ticks from `start` to `stop`: indices `first..=last` of `step`.
#[derive(Clone, Copy, Debug)]
struct Spec {
    first: f64,
    last: f64,
    step: Step,
}

/// d3-array's `tickSpec`, for `start <= stop`.
fn spec(start: f64, stop: f64, count: f64) -> Spec {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= E10 {
        10.0
    } else if error >= E5 {
        5.0
    } else if error >= E2 {
        2.0
    } else {
        1.0
    };
    let (mut first, mut last, step);
    if power < 0.0 {
        let steps = 10f64.powf(-power) / factor;
        first = js_round(start * steps);
        last = js_round(stop * steps);
        if first / steps < start {
            first += 1.0;
        }
        if last / steps > stop {
            last -= 1.0;
        }
        step = Step::Over(steps);
    } else {
        let size = 10f64.powf(power) * factor;
        first = js_round(start / size);
        last = js_round(stop / size);
        if first * size < start {
            first += 1.0;
        }
        if last * size > stop {
            last -= 1.0;
        }
        step = Step::Times(size);
    }
    // Too few ticks fit: halve the step once.
    if last < first && (0.5..2.0).contains(&count) {
        return spec(start, stop, count * 2.0);
    }
    Spec { first, last, step }
}

/// JavaScript's `Math.round`: halves round up, not away from zero.
pub(crate) fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// Ten to the power `x`, exact for whole `x` where `10f64.powf` isn't
/// guaranteed to be, as D3 parses `1e` followed by the exponent.
pub(crate) fn pow10(x: f64) -> f64 {
    if x.fract() == 0.0 && x.abs() <= 22.0 {
        // Every power of ten up to 10^22 is exactly representable.
        let exact = 10f64.powi(x.abs() as i32);
        if x < 0.0 { 1.0 / exact } else { exact }
    } else {
        10f64.powf(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks_of(start: f64, stop: f64, count: f64) -> Vec<f64> {
        let mut out = vec![f64::NAN];
        ticks(start, stop, count, &mut out);
        out
    }

    /// Expected values from d3-array 3.2: `d3.ticks(start, stop, count)`.
    #[test]
    fn ticks_match_d3() {
        assert_eq!(
            ticks_of(0.0, 1.0, 10.0),
            [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]
        );
        assert_eq!(
            ticks_of(-10.0, 10.0, 10.0),
            [
                -10.0, -8.0, -6.0, -4.0, -2.0, 0.0, 2.0, 4.0, 6.0,
                8.0, 10.0
            ]
        );
        assert_eq!(
            ticks_of(3.2, 487.0, 5.0),
            [100.0, 200.0, 300.0, 400.0]
        );
        assert_eq!(
            ticks_of(0.0, 0.3, 5.0),
            [0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3]
        );
        assert_eq!(ticks_of(1.0, 0.0, 2.0), [1.0, 0.5, 0.0]);
        assert_eq!(
            ticks_of(1e-7, 5e-7, 4.0),
            [1e-7, 2e-7, 3e-7, 4e-7, 5e-7]
        );
        assert_eq!(
            ticks_of(1234.5, 98765.4, 5.05),
            [20000.0, 40000.0, 60000.0, 80000.0]
        );
        // Too few fit at the requested count, so the step halves.
        assert_eq!(ticks_of(0.1, 0.9, 1.0), [0.5]);
        assert_eq!(ticks_of(2.0, 2.0, 10.0), [2.0]);
        assert_eq!(ticks_of(0.0, 1.0, 0.0), [] as [f64; 0]);
        assert_eq!(ticks_of(0.0, 1.0, f64::NAN), [] as [f64; 0]);
    }

    /// Expected values from d3-array 3.2 `tickIncrement` and `tickStep`.
    #[test]
    fn steps_match_d3() {
        assert_eq!(tick_increment(0.0, 1.0, 10.0), -10.0);
        assert_eq!(tick_increment(0.0, 1.0, 3.0), -2.0);
        assert_eq!(tick_increment(0.0, 487.0, 5.0), 100.0);
        assert_eq!(tick_increment(0.0, 49.0, 5.0), 10.0);
        assert_eq!(tick_step(0.0, 0.3, 5.0), 0.05);
        assert_eq!(tick_step(487.0, 3.2, 5.0), -100.0);
    }

    /// Expected values from d3-scale 4.0:
    /// `d3.scaleLinear().domain([start, stop]).nice(count).domain()`.
    #[test]
    fn nice_matches_d3() {
        assert_eq!(nice(3.2, 487.0, 5.0), (0.0, 500.0));
        assert_eq!(nice(3.2, 487.0, 10.0), (0.0, 500.0));
        assert_eq!(nice(0.12, 0.93, 10.0), (0.1, 1.0));
        assert_eq!(nice(0.93, 0.12, 10.0), (1.0, 0.1));
        assert_eq!(nice(-13.0, 87.0, 4.0), (-20.0, 100.0));
        assert_eq!(nice(1.1, 10.9, 10.0), (1.0, 11.0));
        // The step never settles, so the interval stays as given.
        assert_eq!(nice(5.0, 5.0, 10.0), (5.0, 5.0));
    }

    #[test]
    fn js_round_rounds_halves_up() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
    }
}
