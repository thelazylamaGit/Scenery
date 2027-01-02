//! Spring settings and presets. Pass one to
//! [`Animation::spring`](crate::Animation::spring) to animate a change with
//! a spring instead of a tween:
//! `circle.scale().to(1.5).spring(presets::BOUNCY)`.
//!
//! A spring is described by how fast it moves and how much it bounces.
//! [`Spring::response`] sets its pace, and it ends when it settles;
//! [`Spring::timed`] sets when it has settled, and works out the pace.

use motiongfx::prelude::{Clip, Motion, Transition};
use std::{fmt, time::Duration};

/// The bounce of a spring that sets none: a slight overshoot.
const DEFAULT_BOUNCE: f64 = 0.25;

/// The shortest and longest response that the core's springs have.
const RESPONSES: (Duration, Duration) =
    (Duration::from_millis(1), Duration::from_secs(1000));

/// The longest a spring can take.
const LONGEST: Duration = Duration::from_secs(3600);

/// How a spring moves: its pace, or when it has settled, and its bounce.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pace: Pace,
    bounce: f64,
}

/// What sets how fast a spring is. Kept as it was asked for, since the
/// pace that settles in a given time depends on the bounce.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    Response(Duration),
    Timed(Duration),
}

impl Spring {
    /// A spring as quick as `response`, the time one swing would take if
    /// nothing slowed it down. It ends when it settles, which
    /// [`Spring::duration`] tells. Bounce defaults to 0.25.
    ///
    /// This is what SwiftUI calls a spring's `duration`.
    #[must_use]
    pub const fn response(response: Duration) -> Self {
        Self {
            pace: Pace::Response(response),
            bounce: DEFAULT_BOUNCE,
        }
    }

    /// A spring that settles in exactly `duration`, including its settling
    /// tail. More bounce takes a faster spring to settle in the same time.
    /// Bounce defaults to 0.25.
    #[must_use]
    pub const fn timed(duration: Duration) -> Self {
        Self {
            pace: Pace::Timed(duration),
            bounce: DEFAULT_BOUNCE,
        }
    }

    /// How much the spring overshoots: 0 settles without overshooting
    /// (critically damped), up to 1 for the most bounce; negative values
    /// are overdamped, approaching more slowly. Accepts `-1..=1`; the
    /// damping ratio, `1 - bounce` (or `1 / (1 + bounce)` below 0), is
    /// kept within `0.05..=20`.
    #[must_use]
    pub const fn bounce(mut self, value: f64) -> Self {
        self.bounce = value;
        self
    }

    /// The time the spring takes to settle, to time other animations by:
    /// `.over(spring.duration())`. Zero for settings that
    /// [`Spring::prepare`] refuses.
    #[must_use]
    pub fn duration(self) -> Duration {
        match (self.prepare(), self.pace) {
            (Err(_), _) => Duration::ZERO,
            (Ok(_), Pace::Timed(duration)) => duration,
            (Ok(curve), Pace::Response(_)) => curve.duration(),
        }
    }

    /// Validates the settings and works out how the spring moves and when
    /// it settles.
    ///
    /// # Errors
    ///
    /// [`SpringError::InvalidParameter`] for a response under a
    /// millisecond, a duration of zero or a bounce outside `-1..=1`;
    /// [`SpringError::UnrepresentableTiming`] if the spring would take
    /// longer than an hour to settle, or its response is over 1,000 s.
    pub fn prepare(self) -> Result<SpringCurve, SpringError> {
        use motiongfx::prelude::Spring as CoreSpring;

        let damping = damping(self.bounce)?;
        let core = match self.pace {
            Pace::Response(response) => {
                let (shortest, longest) = RESPONSES;
                if response < shortest {
                    return Err(SpringError::InvalidParameter(
                        "response (expected at least 1 ms)",
                    ));
                }
                if response > longest {
                    return Err(SpringError::UnrepresentableTiming);
                }
                CoreSpring::new(response.as_secs_f32(), damping)
            }
            Pace::Timed(duration) => {
                if duration.is_zero() {
                    return Err(SpringError::InvalidParameter(
                        "timed duration",
                    ));
                }
                if duration > LONGEST {
                    return Err(SpringError::UnrepresentableTiming);
                }
                CoreSpring::timed(duration, damping)
            }
        };
        if core.duration() > LONGEST + Duration::from_secs(1) {
            return Err(SpringError::UnrepresentableTiming);
        }
        Ok(SpringCurve(core))
    }
}

/// The damping ratio of a spring with this bounce.
fn damping(bounce: f64) -> Result<f32, SpringError> {
    if !(-1.0..=1.0).contains(&bounce) {
        return Err(SpringError::InvalidParameter(
            "bounce (expected -1 <= bounce <= 1)",
        ));
    }
    Ok(if bounce < 0.0 {
        1.0 / (1.0 + bounce).max(0.05)
    } else {
        (1.0 - bounce).max(0.05)
    } as f32)
}

/// Springs modelled on Apple's (SwiftUI's `.smooth`, `.snappy` and
/// `.bouncy`): a response of 0.5 s, with more bounce in each. Adjust one
/// like any spring: `presets::SNAPPY.bounce(0.2)`.
///
/// They end when they settle, after about 0.74 s, 0.87 s and 0.8 s. For an
/// exact end, use a timed spring with the same bounce, such as
/// `Spring::timed(ms(750)).bounce(0.15)`.
pub mod presets {
    use super::{Duration, Spring};

    const RESPONSE: Duration = Duration::from_millis(500);

    /// Moves to the target without overshooting (bounce 0).
    pub const SMOOTH: Spring = Spring::response(RESPONSE).bounce(0.0);
    /// Quick, with a slight overshoot (bounce 0.15).
    pub const SNAPPY: Spring =
        Spring::response(RESPONSE).bounce(0.15);
    /// Overshoots visibly, for playful entrances (bounce 0.3).
    pub const BOUNCY: Spring = Spring::response(RESPONSE).bounce(0.3);
}

/// The settings, for labels and logs.
impl fmt::Display for Spring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, time) = match self.pace {
            Pace::Response(time) => ("RESPONSE", time),
            Pace::Timed(time) => ("DURATION", time),
        };
        write!(
            f,
            "{name} {:.2}S / BOUNCE {:.2}",
            time.as_secs_f64(),
            self.bounce
        )
    }
}

/// Why spring settings couldn't be prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringError {
    /// The named setting is out of range.
    InvalidParameter(&'static str),
    /// The spring would take longer than an hour.
    UnrepresentableTiming,
}
impl fmt::Display for SpringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidParameter(name) => write!(
                f,
                "invalid spring {name}: expected a finite positive value unless otherwise specified"
            ),
            Self::UnrepresentableTiming => {
                f.write_str("a spring can take at most an hour")
            }
        }
    }
}
impl std::error::Error for SpringError {}

/// A validated spring going from 0 to 1, sampled at any time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringCurve(pub(crate) motiongfx::prelude::Spring);

impl SpringCurve {
    /// When the spring settles: the time it takes on a timeline.
    #[must_use]
    pub fn duration(self) -> Duration {
        self.0.duration()
    }

    /// Where a change with this spring is `time` after its start: 0 there,
    /// 1 at its target and above 1 while it overshoots.
    #[must_use]
    pub fn sample(self, time: Duration) -> f64 {
        let clip = Clip::new(Motion::Spring(self.0));
        let whole = Transition {
            from: 0.0,
            to: 1.0,
            lead: None,
        };
        f64::from(whole.at(&clip, time, |&a, &b, t| a + (b - a) * t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_out_of_range_are_errors() {
        for response in
            [Duration::ZERO, Duration::from_micros(999), LONGEST]
        {
            let spring = Spring::response(response);
            assert!(spring.prepare().is_err(), "{response:?}");
            assert_eq!(spring.duration(), Duration::ZERO);
        }
        for bounce in [-1.1, 1.1, f64::NAN] {
            let spring = presets::SMOOTH.bounce(bounce);
            assert!(spring.prepare().is_err(), "{bounce}");
        }
        assert!(Spring::timed(Duration::ZERO).prepare().is_err());
        assert!(Spring::timed(LONGEST * 2).prepare().is_err());
        assert!(Spring::timed(LONGEST).prepare().is_ok());
    }

    #[test]
    fn a_timed_spring_lasts_as_long_as_it_says() {
        for bounce in [-0.5, 0.0, 0.25, 0.8] {
            let time = Duration::from_millis(750);
            let spring = Spring::timed(time).bounce(bounce);
            assert_eq!(spring.duration(), time);
            let curve = spring.prepare().unwrap();
            assert!(
                curve.duration().abs_diff(time)
                    < Duration::from_micros(1)
            );
            assert_eq!(curve.sample(Duration::ZERO), 0.0);
            assert_eq!(curve.sample(curve.duration()), 1.0);
        }
    }

    #[test]
    fn more_bounce_overshoots_further() {
        let highest = |spring: Spring| {
            let curve = spring.prepare().unwrap();
            (0..1000)
                .map(|ms| curve.sample(Duration::from_millis(ms)))
                .fold(0.0, f64::max)
        };
        assert!(highest(presets::SMOOTH) <= 1.0);
        assert!(highest(presets::SNAPPY) > 1.0);
        assert!(highest(presets::BOUNCY) > highest(presets::SNAPPY));
    }
}
