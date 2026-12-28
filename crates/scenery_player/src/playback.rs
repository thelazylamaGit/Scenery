//! The player's clock. Movies are shown at [`PlaybackState::time`], so
//! seeking works as long as what they draw depends only on the time.

use std::time::Duration;

/// What playback does when it reaches the end.
#[derive(Clone, Copy, Debug, Default)]
pub enum PlaybackMode {
    /// Stop at the end.
    #[default]
    Once,
    /// Start again from the beginning.
    Loop,
    /// Play backwards to the start, then forwards again.
    PingPong,
    /// Play the introduction once, then repeat from this time to the end.
    /// All of a movie that ends before this time repeats.
    LoopFrom(Duration),
}

impl PlaybackMode {
    /// Where a movie of `duration` starts again after its end.
    pub(crate) fn loop_start(self, duration: Duration) -> Duration {
        match self {
            Self::LoopFrom(start) if start < duration => start,
            _ => Duration::ZERO,
        }
    }
}

/// How long the preview runs and what happens at the end.
#[derive(Clone, Copy, Debug)]
pub struct PlaybackConfig {
    duration: Duration,
    mode: PlaybackMode,
}

impl PlaybackConfig {
    /// Play `duration` once.
    ///
    /// # Panics
    ///
    /// If `duration` is zero.
    pub fn new(duration: Duration) -> Self {
        assert_positive(duration);
        Self {
            duration,
            mode: PlaybackMode::Once,
        }
    }

    /// Use `mode` at the end.
    pub fn with_mode(mut self, mode: PlaybackMode) -> Self {
        self.mode = mode;
        self
    }
}

#[track_caller]
fn assert_positive(duration: Duration) {
    assert!(!duration.is_zero(), "preview duration must be positive");
}

/// Where playback is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackState {
    /// The time to show.
    pub time: Duration,
    /// The total duration.
    pub duration: Duration,
    /// Whether time is moving.
    pub playing: bool,
    /// Whether it moves backwards: as asked, or as ping-pong playback on
    /// its way back.
    pub reversing: bool,
}

/// What [`Playback`]'s speed is multiplied by: each further press of J or L
/// in the direction already playing takes the next.
const SHUTTLE: [f64; 4] = [1.0, 2.0, 4.0, 8.0];

/// The preview clock. It doesn't read the system clock: the caller
/// advances it, which keeps it testable.
#[derive(Clone, Copy, Debug)]
pub struct Playback {
    config: PlaybackConfig,
    /// Seconds from the start. In ping-pong playback the way back goes on
    /// from the end, to twice the duration.
    phase: f64,
    playing: bool,
    /// Whether it plays towards the start, whatever the mode.
    backwards: bool,
    /// As chosen, before the shuttle.
    speed: f64,
    /// One of [`SHUTTLE`].
    shuttle: f64,
}

impl Playback {
    /// A clock at time zero, playing.
    pub fn new(config: PlaybackConfig) -> Self {
        Self {
            config,
            phase: 0.0,
            playing: true,
            backwards: false,
            speed: 1.0,
            shuttle: 1.0,
        }
    }

    /// Lets `delta` of real time pass: if playing, moves the time by that at
    /// the current [speed](Self::speed), applying the playback mode at the
    /// end. Played backwards, it stops at the start.
    pub fn advance(&mut self, delta: Duration) {
        if !self.playing {
            return;
        }
        let by = delta.as_secs_f64() * self.speed();
        if self.backwards {
            self.phase -= by;
            if self.phase <= 0.0 {
                self.phase = 0.0;
                self.pause();
            }
            return;
        }
        self.phase += by;
        let end = self.end();
        match self.config.mode {
            PlaybackMode::Once => {
                if self.phase >= end {
                    self.phase = end;
                    self.pause();
                }
            }
            PlaybackMode::PingPong => self.phase %= 2.0 * end,
            mode @ (PlaybackMode::Loop
            | PlaybackMode::LoopFrom(_)) => {
                if self.phase >= end {
                    let start = mode.loop_start(self.config.duration);
                    let start = start.as_secs_f64();
                    self.phase =
                        start + (self.phase - end) % (end - start);
                }
            }
        }
    }

    fn end(&self) -> f64 {
        self.config.duration.as_secs_f64()
    }

    /// The current time and play state.
    pub fn state(&self) -> PlaybackState {
        PlaybackState {
            time: Duration::from_secs_f64(self.seconds())
                .min(self.config.duration),
            duration: self.config.duration,
            playing: self.playing,
            reversing: self.backwards || self.is_returning(),
        }
    }

    /// Whether ping-pong playback is on its way back: only it goes past the
    /// end.
    fn is_returning(&self) -> bool {
        self.phase > self.end()
    }

    /// The current time.
    fn seconds(&self) -> f64 {
        if self.is_returning() {
            2.0 * self.end() - self.phase
        } else {
            self.phase
        }
    }

    /// Goes on as before in a movie of `duration`: at the same time, or at
    /// the end if that is earlier.
    ///
    /// # Panics
    ///
    /// If `duration` is zero.
    #[track_caller]
    pub fn set_duration(&mut self, duration: Duration) {
        assert_positive(duration);
        let returning = self.is_returning();
        let time = self.seconds();
        self.config.duration = duration;
        let end = self.end();
        let time = time.min(end);
        self.phase = if returning { 2.0 * end - time } else { time };
    }

    /// How much of the movie passes in a second: the speed that was
    /// [set](Self::set_speed), times what [playing](Self::play_forwards)
    /// again made of it.
    pub fn speed(&self) -> f64 {
        self.speed * self.shuttle
    }

    /// Plays at `speed` times real time from now on, without disturbing
    /// playback.
    ///
    /// # Panics
    ///
    /// If `speed` isn't a positive, finite number.
    #[track_caller]
    pub fn set_speed(&mut self, speed: f64) {
        assert!(
            speed.is_finite() && speed > 0.0,
            "a speed must be positive and finite, got {speed}"
        );
        self.speed = speed;
        self.shuttle = 1.0;
    }

    /// Jump to `time` (clamped to the duration) and pause. Resuming plays
    /// forwards.
    pub fn seek(&mut self, time: Duration) {
        self.phase = time.min(self.config.duration).as_secs_f64();
        self.pause();
    }

    /// [Seeks](Self::seek) to `by` before the current time, or the start.
    pub fn step_back(&mut self, by: Duration) {
        self.seek(self.state().time.saturating_sub(by));
    }

    /// [Seeks](Self::seek) to `by` after the current time, or the end.
    pub fn step_forward(&mut self, by: Duration) {
        self.seek(self.state().time.saturating_add(by));
    }

    /// Stop time moving. It plays on at the speed that was
    /// [set](Self::set_speed).
    pub fn pause(&mut self) {
        self.playing = false;
        self.backwards = false;
        self.shuttle = 1.0;
    }

    /// Play if paused, pause if playing either way. Playing from the end of
    /// a [`PlaybackMode::Once`] preview restarts it.
    pub fn toggle(&mut self) {
        if self.playing {
            self.pause();
            return;
        }
        if self.phase >= self.end()
            && matches!(self.config.mode, PlaybackMode::Once)
        {
            self.phase = 0.0;
        }
        self.playing = true;
    }

    /// Plays forwards. If it does already, it goes faster instead: twice,
    /// four and then eight times the speed that was
    /// [set](Self::set_speed).
    pub fn play_forwards(&mut self) {
        let state = self.state();
        if state.playing && !state.reversing {
            self.shuttle_up();
            return;
        }
        if state.playing {
            // From here, and not on from ping-pong's way back.
            self.seek(state.time);
        }
        self.toggle();
    }

    /// Plays backwards, to the start. If it does already, it goes faster
    /// instead, as [forwards](Self::play_forwards).
    pub fn play_backwards(&mut self) {
        let state = self.state();
        if state.playing && state.reversing {
            self.shuttle_up();
            return;
        }
        self.seek(state.time);
        if !state.time.is_zero() {
            self.playing = true;
            self.backwards = true;
        }
    }

    fn shuttle_up(&mut self) {
        let faster =
            SHUTTLE.into_iter().find(|step| *step > self.shuttle);
        self.shuttle = faster.unwrap_or(self.shuttle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seconds(t: f64) -> Duration {
        Duration::from_secs_f64(t)
    }

    #[test]
    fn pause_seek_and_pingpong() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::PingPong),
        );
        clock.advance(seconds(5.0));
        assert_eq!(clock.state().time, seconds(5.0));
        clock.seek(seconds(3.0));
        clock.advance(seconds(100.0));
        assert_eq!(clock.state().time, seconds(3.0));
        clock.toggle();
        clock.advance(seconds(8.0));
        assert_eq!(clock.state().time, seconds(9.0));
        assert!(clock.state().reversing);
        clock.seek(seconds(100.0));
        assert_eq!(clock.state().time, seconds(10.0));
        assert!(!clock.state().reversing);
    }

    #[test]
    fn once_stops_and_can_restart() {
        let mut clock =
            Playback::new(PlaybackConfig::new(seconds(2.0)));
        clock.advance(seconds(5.0));
        assert_eq!(clock.state().time, seconds(2.0));
        assert!(!clock.state().playing);
        clock.toggle();
        assert_eq!(clock.state().time, Duration::ZERO);
        assert!(clock.state().playing);
    }

    #[test]
    fn whole_range_loop_wraps() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::Loop),
        );
        clock.advance(seconds(25.0));
        assert_eq!(clock.state().time, seconds(5.0));
        assert!(clock.state().playing);
    }

    #[test]
    fn loop_preserves_an_intro_and_handles_large_steps() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::LoopFrom(seconds(3.0))),
        );
        clock.advance(seconds(2.0));
        assert_eq!(clock.state().time, seconds(2.0));
        clock.advance(seconds(24.0));
        assert_eq!(clock.state().time, seconds(5.0));
        clock.seek(seconds(1.0));
        assert_eq!(clock.state().time, seconds(1.0));
    }

    #[test]
    fn it_plays_at_the_speed_it_is_set_to() {
        let mut clock =
            Playback::new(PlaybackConfig::new(seconds(10.0)));
        clock.set_speed(0.5);
        clock.advance(seconds(2.0));
        assert_eq!(clock.state().time, seconds(1.0));
        assert!(clock.state().playing);
        // A pause keeps it.
        clock.toggle();
        clock.toggle();
        assert_eq!(clock.speed(), 0.5);
    }

    #[test]
    fn playing_again_the_same_way_goes_faster() {
        let mut clock =
            Playback::new(PlaybackConfig::new(seconds(100.0)));
        clock.set_speed(0.5);
        let mut speeds = Vec::new();
        for _ in 0..4 {
            clock.play_forwards();
            speeds.push(clock.speed());
        }
        assert_eq!(speeds, [1.0, 2.0, 4.0, 4.0]);
        clock.advance(seconds(10.0));
        // The other way starts at the speed that was set.
        clock.play_backwards();
        assert_eq!(clock.speed(), 0.5);
        assert!(clock.state().reversing);
        clock.play_backwards();
        clock.advance(seconds(10.0));
        assert_eq!(clock.state().time, seconds(30.0));
        clock.toggle();
        assert_eq!(
            (clock.speed(), clock.state().playing),
            (0.5, false)
        );
    }

    #[test]
    fn backwards_stops_at_the_start_and_then_plays_forwards() {
        // A loop too, which has nothing before its start.
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::Loop),
        );
        clock.advance(seconds(2.0));
        clock.play_backwards();
        clock.advance(seconds(5.0));
        let start = clock.state();
        assert_eq!(start.time, Duration::ZERO);
        assert!(!start.playing && !start.reversing);
        // There is nowhere to go.
        clock.play_backwards();
        assert!(!clock.state().playing);
        clock.toggle();
        clock.advance(seconds(1.0));
        assert_eq!(clock.state().time, seconds(1.0));
    }

    #[test]
    fn ping_pong_on_its_way_back_can_be_sent_forwards() {
        let mut clock = Playback::new(
            PlaybackConfig::new(seconds(10.0))
                .with_mode(PlaybackMode::PingPong),
        );
        clock.advance(seconds(13.0));
        clock.play_forwards();
        clock.advance(seconds(1.0));
        assert_eq!(clock.state().time, seconds(8.0));
        assert!(!clock.state().reversing);
    }

    /// `mode` in ten seconds, `at` seconds in and playing.
    fn clock(mode: PlaybackMode, at: f64) -> Playback {
        let config = PlaybackConfig::new(seconds(10.0));
        let mut clock = Playback::new(config.with_mode(mode));
        clock.advance(seconds(at));
        clock
    }

    #[test]
    fn another_duration_keeps_the_time_or_goes_to_the_end() {
        for playing in [true, false] {
            let mut clock = clock(PlaybackMode::Once, 6.0);
            if !playing {
                clock.pause();
            }
            for (duration, time) in [(20.0, 6.0), (4.0, 4.0)] {
                clock.set_duration(seconds(duration));
                let state = clock.state();
                assert_eq!(state.duration, seconds(duration));
                assert_eq!(state.time, seconds(time));
                assert_eq!(state.playing, playing);
            }
        }
    }

    #[test]
    fn ping_pong_goes_on_its_way_in_another_duration() {
        // On its way back, at 7 seconds.
        let back = clock(PlaybackMode::PingPong, 13.0);
        for (duration, time) in [(20.0, 6.0), (4.0, 3.0)] {
            let mut clock = back;
            clock.set_duration(seconds(duration));
            clock.advance(seconds(1.0));
            assert_eq!(clock.state().time, seconds(time));
            assert!(clock.state().reversing);
        }
        // And forwards, it turns at the new end.
        let mut clock = clock(PlaybackMode::PingPong, 3.0);
        clock.set_duration(seconds(4.0));
        clock.advance(seconds(2.0));
        assert_eq!(clock.state().time, seconds(3.0));
        assert!(clock.state().reversing);
    }

    #[test]
    fn a_loop_starts_again_where_it_can_in_another_duration() {
        let start = PlaybackMode::LoopFrom(seconds(3.0));
        let mut clock = clock(start, 6.0);
        // Before the loop's start, so all of it repeats.
        clock.set_duration(seconds(2.0));
        assert_eq!(clock.state().time, seconds(2.0));
        clock.advance(seconds(0.5));
        assert_eq!(clock.state().time, seconds(0.5));
        clock.set_duration(seconds(5.0));
        clock.advance(seconds(5.0));
        assert_eq!(clock.state().time, seconds(3.5));
        assert!(clock.state().playing);
    }

    #[test]
    fn zero_duration_is_rejected() {
        assert!(
            std::panic::catch_unwind(|| PlaybackConfig::new(
                Duration::ZERO
            ))
            .is_err()
        );
    }
}
