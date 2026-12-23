//! The time a [`Ui`](super::Ui)'s frames are for, and the time what moves
//! in it is at.
//!
//! Every motion the UI makes itself takes its time from
//! [`Clock::motion`], and nothing else does: a movie keeps its own
//! timeline, a caret blinks in the frames' time, and what a gesture
//! moves is where the gesture puts it.

use std::time::Duration;

/// The frames' time, and from it the motions'.
///
/// They are the same, unless the `devtools` feature is on and
/// [`set_motion_rate`](super::Ui::set_motion_rate) made them differ.
#[derive(Debug, Default)]
pub(super) struct Clock {
    now: Duration,
    #[cfg(feature = "devtools")]
    pace: Pace,
}

/// How fast the motions' time goes, and from where.
#[cfg(feature = "devtools")]
#[derive(Debug)]
struct Pace {
    /// How long it goes in a second of the frames'; zero while paused.
    rate: f64,
    /// A moment of the frames' time, and the motions' then.
    anchor: (Duration, Duration),
}

#[cfg(feature = "devtools")]
impl Default for Pace {
    fn default() -> Self {
        Self {
            rate: 1.0,
            anchor: (Duration::ZERO, Duration::ZERO),
        }
    }
}

impl Clock {
    /// The last frame's time.
    pub(super) fn now(&self) -> Duration {
        self.now
    }

    /// Goes on to a frame at `now`, unless that is before the last.
    pub(super) fn advance(&mut self, now: Duration) {
        self.now = self.now.max(now);
    }
}

#[cfg(not(feature = "devtools"))]
impl Clock {
    /// The motions' time in the last frame.
    pub(super) fn motion(&self) -> Duration {
        self.now
    }

    /// The frame time at which the motions' is `at`; `None` if it won't
    /// be.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "with `devtools`, motions can be paused"
    )]
    pub(super) fn due(&self, at: Duration) -> Option<Duration> {
        Some(at)
    }
}

#[cfg(feature = "devtools")]
impl Clock {
    /// The motions' time in the last frame.
    pub(super) fn motion(&self) -> Duration {
        let Pace {
            rate,
            anchor: (frame, motion),
        } = self.pace;
        let since = self.now.saturating_sub(frame);
        // Exact at the usual rate, as without the feature.
        if rate == 1.0 {
            motion + since
        } else {
            motion + since.mul_f64(rate)
        }
    }

    /// The frame time at which the motions' is `at`; `None` if it won't
    /// be.
    pub(super) fn due(&self, at: Duration) -> Option<Duration> {
        let Pace {
            rate,
            anchor: (frame, motion),
        } = self.pace;
        let until = at.saturating_sub(motion);
        if rate == 1.0 {
            return Some(frame + until);
        }
        let until = until.as_secs_f64() / rate;
        // Paused, or so slow that it is as good as paused.
        let until = Duration::try_from_secs_f64(until).ok()?;
        frame.checked_add(until)
    }

    /// Goes on at `rate` from the last frame.
    fn set_rate(&mut self, rate: f64) {
        self.pace = Pace {
            rate,
            anchor: (self.now, self.motion()),
        };
    }
}

#[cfg(feature = "devtools")]
impl super::Ui {
    /// How fast the UI's own motions go: 1 as they are written, less to
    /// slow them down, 0 to hold them where they are. They go on from
    /// where they are.
    ///
    /// For looking at them closely. It changes no movie, and nothing a
    /// gesture moves.
    ///
    /// # Panics
    ///
    /// If `rate` is negative or not finite.
    pub fn set_motion_rate(&mut self, rate: f64) {
        assert!(
            rate.is_finite() && rate >= 0.0,
            "motions go forward, at a finite rate"
        );
        self.clock.set_rate(rate);
    }

    /// How fast the UI's own motions go, from
    /// [`set_motion_rate`](Self::set_motion_rate).
    #[must_use]
    pub fn motion_rate(&self) -> f64 {
        self.clock.pace.rate
    }
}

#[cfg(all(test, feature = "devtools"))]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn motions_go_on_from_where_they_are_at_a_new_rate() {
        let mut clock = Clock::default();
        clock.advance(ms(100));
        assert_eq!(clock.motion(), ms(100));
        assert_eq!(clock.due(ms(150)), Some(ms(150)));

        clock.set_rate(0.5);
        assert_eq!(clock.motion(), ms(100));
        clock.advance(ms(200));
        assert_eq!(clock.motion(), ms(150));
        assert_eq!(clock.due(ms(200)), Some(ms(300)));

        clock.set_rate(0.0);
        clock.advance(ms(1000));
        assert_eq!(clock.motion(), ms(150));
        assert_eq!(clock.due(ms(200)), None);

        clock.set_rate(1.0);
        clock.advance(ms(1010));
        assert_eq!(clock.motion(), ms(160));
        assert_eq!(clock.due(ms(200)), Some(ms(1050)));
    }

    #[test]
    fn time_does_not_go_back() {
        let mut clock = Clock::default();
        clock.advance(ms(100));
        clock.advance(ms(50));
        assert_eq!(clock.now(), ms(100));
    }
}
