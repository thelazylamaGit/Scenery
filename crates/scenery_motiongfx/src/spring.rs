//! Spring settings and presets. Pass one to
//! [`Animation::spring`](crate::Animation::spring) to animate a change with
//! a spring instead of a tween:
//! `circle.scale().to(1.5).spring(presets::BOUNCY)`.
//!
//! A spring is described by how fast it moves and how much it bounces.
//! [`Spring::physical`] sets the speed with a stiffness and ends when the
//! spring settles; [`Spring::timed`] sets the total time and works out the
//! speed.

use motiongfx::prelude::{Clip, Motion, Transition};
use std::{f64::consts::TAU, fmt, time::Duration};

/// The default bounce of both kinds of spring: a slight overshoot.
const DEFAULT_BOUNCE: f64 = 0.25;

/// The longest a spring can take.
const LONGEST: Duration = Duration::from_secs(3600);

/// How a spring is configured: by stiffness, or by total time.
///
/// Usually built with [`Spring::physical`] or [`Spring::timed`] and
/// converted where a `Spring` is expected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spring {
    /// Speed from stiffness; the spring ends when it settles.
    Physical(PhysicalSpring),
    /// Speed worked out so the spring settles in exactly its duration.
    Timed(TimedSpring),
}

/// A spring whose speed comes from its stiffness, with unit mass. It ends
/// when it settles, which [`SpringCurve::duration`] reports once prepared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicalSpring {
    stiffness: f64,
    bounce: f64,
}

/// A spring that settles in exactly its duration, at whatever speed that
/// takes for its bounce.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedSpring {
    duration: Duration,
    bounce: f64,
}

impl Spring {
    /// A spring moving at the pace `stiffness` gives it, with unit mass:
    /// one swing takes about `2π / √stiffness` seconds, so stiffness 158
    /// swings in 0.5 s, Apple's default pace (see [`presets`]). Bounce
    /// defaults to 0.25.
    ///
    /// Stiffness, damping and mass together describe only two things, the
    /// speed and the damping ratio, so damping is set as
    /// [`bounce`](PhysicalSpring::bounce) instead, independent of the
    /// speed. To convert from stiffness `k`, damping `c` and mass `m`, use
    /// stiffness `k / m` and bounce `1 - c / (2 √(k m))` (for damping
    /// ratios above 1, bounce `1 / ratio - 1`).
    #[must_use]
    pub const fn physical(stiffness: f64) -> PhysicalSpring {
        PhysicalSpring {
            stiffness,
            bounce: DEFAULT_BOUNCE,
        }
    }

    /// A spring that settles in exactly `duration`, including its settling
    /// tail. More bounce takes a faster spring to settle in the same time.
    /// Bounce defaults to 0.25.
    #[must_use]
    pub const fn timed(duration: Duration) -> TimedSpring {
        TimedSpring {
            duration,
            bounce: DEFAULT_BOUNCE,
        }
    }

    /// Validates the settings and works out how the spring moves and when
    /// it settles.
    ///
    /// # Errors
    ///
    /// [`SpringError::InvalidParameter`] for a stiffness or duration that
    /// isn't finite and positive, or a bounce outside `-1..=1`;
    /// [`SpringError::UnrepresentableTiming`] if the spring would take
    /// longer than an hour to settle.
    pub fn prepare(self) -> Result<SpringCurve, SpringError> {
        let core = match self {
            Self::Physical(spring) => {
                let stiffness = spring.stiffness;
                if !(stiffness.is_finite() && stiffness > 0.0) {
                    return Err(SpringError::InvalidParameter(
                        "stiffness",
                    ));
                }
                // The core's springs swing once in 1 ms to 1,000 s.
                let response = TAU / stiffness.sqrt();
                if response < 1e-3 {
                    return Err(SpringError::InvalidParameter(
                        "stiffness (expected at most 39 million)",
                    ));
                }
                if response > 1e3 {
                    return Err(SpringError::UnrepresentableTiming);
                }
                motiongfx::prelude::Spring::new(
                    response as f32,
                    damping(spring.bounce)?,
                )
            }
            Self::Timed(spring) => {
                let damping = damping(spring.bounce)?;
                if spring.duration.is_zero() {
                    return Err(SpringError::InvalidParameter(
                        "timed duration",
                    ));
                }
                if spring.duration > LONGEST {
                    return Err(SpringError::UnrepresentableTiming);
                }
                motiongfx::prelude::Spring::lasting(
                    spring.duration,
                    damping,
                )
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
/// `.bouncy`): stiffness 158, one swing in 0.5 s, with more bounce in each.
/// Adjust one like any spring: `presets::SNAPPY.bounce(0.2)`.
///
/// They end when they settle, after about 0.74 s, 0.87 s and 0.8 s. For an
/// exact end, use a timed spring with the same bounce, such as
/// `Spring::timed(ms(750)).bounce(0.15)`.
pub mod presets {
    use super::{PhysicalSpring, Spring};

    /// Stiffness for one swing in 0.5 s: `(2π / 0.5)²`.
    const STIFFNESS: f64 =
        16.0 * std::f64::consts::PI * std::f64::consts::PI;

    /// Moves to the target without overshooting (bounce 0).
    pub const SMOOTH: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.0);
    /// Quick, with a slight overshoot (bounce 0.15).
    pub const SNAPPY: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.15);
    /// Overshoots visibly, for playful entrances (bounce 0.3).
    pub const BOUNCY: PhysicalSpring =
        Spring::physical(STIFFNESS).bounce(0.3);
}

macro_rules! settings {
    ($ty:ty) => {
        impl $ty {
            /// How much the spring overshoots: 0 settles without
            /// overshooting (critically damped), up to 1 for the most
            /// bounce; negative values are overdamped, approaching more
            /// slowly. Accepts `-1..=1`; the damping ratio, `1 - bounce`
            /// (or `1 / (1 + bounce)` below 0), is kept within
            /// `0.05..=20`.
            #[must_use]
            pub const fn bounce(mut self, value: f64) -> Self {
                self.bounce = value;
                self
            }
            /// See [`Spring::prepare`].
            ///
            /// # Errors
            ///
            /// As [`Spring::prepare`].
            pub fn prepare(self) -> Result<SpringCurve, SpringError> {
                Spring::from(self).prepare()
            }
        }
    };
}
settings!(PhysicalSpring);
settings!(TimedSpring);

impl PhysicalSpring {
    /// The configured stiffness.
    #[must_use]
    pub const fn stiffness(self) -> f64 {
        self.stiffness
    }
}
impl TimedSpring {
    /// Exact total time the spring takes, including its settling tail.
    /// Infallible, so it can time sibling tweens: `.over(spring.duration())`.
    #[must_use]
    pub const fn duration(self) -> Duration {
        self.duration
    }
}
impl From<PhysicalSpring> for Spring {
    fn from(s: PhysicalSpring) -> Self {
        Self::Physical(s)
    }
}
impl From<TimedSpring> for Spring {
    fn from(s: TimedSpring) -> Self {
        Self::Timed(s)
    }
}

/// The main settings, for labels and logs.
impl fmt::Display for Spring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Physical(s) => write!(
                f,
                "STIFFNESS {:.1} / BOUNCE {:.2}",
                s.stiffness, s.bounce
            ),
            Self::Timed(s) => write!(
                f,
                "DURATION {:.2}S / BOUNCE {:.2}",
                s.duration.as_secs_f64(),
                s.bounce
            ),
        }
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
        for stiffness in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let spring = Spring::physical(stiffness);
            assert!(spring.prepare().is_err(), "{stiffness}");
        }
        for bounce in [-1.1, 1.1, f64::NAN] {
            let spring = presets::SMOOTH.bounce(bounce);
            assert!(spring.prepare().is_err(), "{bounce}");
        }
        assert!(Spring::physical(1e-9).prepare().is_err());
        assert!(Spring::timed(Duration::ZERO).prepare().is_err());
        assert!(Spring::timed(LONGEST * 2).prepare().is_err());
        assert!(Spring::timed(LONGEST).prepare().is_ok());
    }

    #[test]
    fn a_timed_spring_lasts_as_long_as_it_says() {
        for bounce in [-0.5, 0.0, 0.25, 0.8] {
            let time = Duration::from_millis(750);
            let curve = Spring::timed(time).bounce(bounce);
            let curve = curve.prepare().unwrap();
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
        let highest = |spring: PhysicalSpring| {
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
