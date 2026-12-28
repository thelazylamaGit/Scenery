//! Starting a score's sounds as a host's play clock moves.
use crate::{Controller, MasterGain, Mixer, Score, SoundEvent};
use std::time::Duration;

const LATENCY: Duration = Duration::from_millis(30);

/// Starts score events as a host's play clock advances, independently of sampling.
/// Pause or seek with [`stop_all`](Self::stop_all). Backward playback starts
/// each sound at its event's end; the sound itself still plays forward.
#[derive(Debug)]
pub struct Player {
    score: Score,
    controller: Controller,
    anchor: Option<Anchor>,
    speed: f64,
    /// Events that reached the playhead but couldn't be started.
    skipped: u64,
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    frame: u64,
    elapsed: Duration,
}

impl Player {
    /// Creates a score driver and its audio-thread mixer.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the sample rate is zero.
    #[track_caller]
    #[must_use]
    pub fn new(score: Score, sample_rate: u32) -> (Self, Mixer) {
        let (controller, mixer) = Controller::new(sample_rate);
        (Self::with_controller(score, controller), mixer)
    }

    /// Drives `score` through an existing controller, such as the one
    /// `AudioOutput::open` returns for a device (feature `cpal`).
    #[must_use]
    pub fn with_controller(
        score: Score,
        controller: Controller,
    ) -> Self {
        Self {
            score,
            controller,
            anchor: None,
            speed: 1.0,
            skipped: 0,
        }
    }

    /// Stops what sounds, and drives `score` from now on.
    pub fn set_score(&mut self, score: Score) {
        self.stop_all();
        self.score = score;
    }

    /// Starts events reached while the clock moves from `from` to `to`.
    /// Forward playback reaches starts in `from..to`; backward playback
    /// reaches ends in `to..=from`. Sounds start at exact output frames,
    /// anchored 30 ms ahead of the mixer after a stop or first advance.
    /// Report loop wraps as two advances, to the end then from the loop start.
    pub fn advance(&mut self, from: Duration, to: Duration) {
        self.controller.collect_finished();
        let anchor = *self.anchor.get_or_insert_with(|| Anchor {
            frame: self.controller.frame()
                + self.controller.frames(LATENCY),
            elapsed: Duration::ZERO,
        });
        let speed = self.speed;
        let controller = &mut self.controller;
        let skipped = &mut self.skipped;
        let mut start = |event: &SoundEvent, reached: Duration| {
            let start = anchor.frame
                + controller.frames(
                    anchor.elapsed
                        + reached.abs_diff(from).div_f64(speed),
                );
            let release = start.saturating_add(
                controller.frames(event.length.div_f64(speed)),
            );
            // A full queue (the audio thread stalled) or a sound that
            // can't play at this rate is skipped rather than blocking
            // the host or the audio callback, and counted.
            if controller
                .schedule_at(&event.sound, start..release)
                .is_err()
            {
                *skipped += 1;
            }
        };
        if to >= from {
            for event in self.score.starting_in(from, to) {
                start(event, event.start);
            }
        } else {
            for event in self.score.ending_in(to, from) {
                start(event, event.end());
            }
        }
        self.anchor = Some(Anchor {
            elapsed: anchor.elapsed
                + from.abs_diff(to).div_f64(speed),
            ..anchor
        });
    }

    /// How many events reached the playhead but couldn't be started,
    /// because the audio thread fell behind or a sound can't play at the
    /// output rate. A host can report a growing count.
    #[must_use]
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    /// Changes tempo without changing the pitch of sounds.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if speed is not positive and finite.
    #[track_caller]
    pub fn set_speed(&mut self, speed: f64) {
        assert!(
            speed.is_finite() && speed > 0.0,
            "a playing speed must be positive and finite, not {speed}"
        );
        self.speed = speed;
    }

    /// Sets master gain, clamped to 0..1 and ramped over at most 10 ms.
    pub fn set_volume(&mut self, gain: f32) {
        self.controller.set_volume(gain);
    }

    /// The master gain, for a volume control to hold.
    #[must_use]
    pub fn master_gain(&self) -> MasterGain {
        self.controller.master_gain()
    }

    /// Fades out voices and resets the playback anchor after a pause or seek.
    pub fn stop_all(&mut self) {
        self.anchor = None;
        self.controller.stop_all();
    }
}
