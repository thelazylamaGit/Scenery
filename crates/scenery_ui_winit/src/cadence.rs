//! [`Cadence`]: when the next frame of something moving is due.
//!
//! Frames are due on a phase, not after a delay: the next is a refresh
//! interval after the moment the last was due, not after whatever drew
//! last. Worked out from when a frame was drawn, every frame drawn for
//! another reason (input, a resize) would push the next one a whole
//! interval on, and a window doing more than moving would move at a
//! fraction of its display's rate. From zgui's `AnimationCadence`.

use std::time::{Duration, Instant};

/// How many missed intervals the phase survives. Past them a window was
/// stopped (a stall, a sleep) rather than slow, and starts again.
const MAX_CATCH_UP: u128 = 8;

/// When the next frame of something moving is due, if anything moves.
#[derive(Debug, Default)]
pub(crate) struct Cadence {
    due: Option<Instant>,
}

impl Cadence {
    /// The frame due next, after one drawn at `now`, for a display that
    /// refreshes every `interval`.
    ///
    /// A frame drawn before the one due moves nothing. One drawn late
    /// moves the phase on by whole intervals, so missed frames aren't
    /// drawn in a burst; one too late starts the phase again.
    pub(crate) fn advance(
        &mut self,
        now: Instant,
        interval: Duration,
    ) -> Instant {
        let interval = interval.max(Duration::from_micros(1));
        let due = match self.due {
            Some(due) if due > now => due,
            Some(due) => {
                let late = now.duration_since(due).as_nanos();
                let missed = late / interval.as_nanos() + 1;
                if missed > MAX_CATCH_UP {
                    now + interval
                } else {
                    // Fits: at most `MAX_CATCH_UP`.
                    due + interval * missed as u32
                }
            }
            None => now + interval,
        };
        self.due = Some(due);
        due
    }

    /// Nothing moves: the next frame that does starts a new phase.
    pub(crate) fn park(&mut self) {
        self.due = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn frames_stay_on_their_phase() {
        let start = Instant::now();
        let mut cadence = Cadence::default();
        assert_eq!(cadence.advance(start, FRAME), start + FRAME);
        // Drawn for something else first: what is due doesn't move.
        let early = start + FRAME / 2;
        assert_eq!(cadence.advance(early, FRAME), start + FRAME);
        // Drawn a little late: the next is on the phase, not after it.
        let late = start + FRAME + Duration::from_millis(3);
        assert_eq!(cadence.advance(late, FRAME), start + FRAME * 2);
    }

    #[test]
    fn missed_frames_are_skipped_not_drawn() {
        let start = Instant::now();
        let mut cadence = Cadence::default();
        cadence.advance(start, FRAME);
        let late = start + FRAME * 3 + Duration::from_millis(1);
        assert_eq!(cadence.advance(late, FRAME), start + FRAME * 4);
    }

    #[test]
    fn a_long_stop_starts_again() {
        let start = Instant::now();
        let mut cadence = Cadence::default();
        cadence.advance(start, FRAME);
        let woken = start + Duration::from_secs(5);
        assert_eq!(cadence.advance(woken, FRAME), woken + FRAME);
        cadence.park();
        let next = woken + Duration::from_millis(1);
        assert_eq!(cadence.advance(next, FRAME), next + FRAME);
    }
}
