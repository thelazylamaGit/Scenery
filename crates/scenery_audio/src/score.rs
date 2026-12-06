use crate::engine::{BLOCK, Engine};
use crate::sound::Sound;
use std::time::Duration;

/// Timed sounds for offline rendering or playback, sorted by start time.
#[derive(Clone)]
pub struct Score {
    events: Box<[SoundEvent]>,
    /// Indices into `events`, sorted by when each ends, for playing
    /// backwards.
    by_end: Box<[u32]>,
    duration: Duration,
}

/// One sound scheduled at an absolute time.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SoundEvent {
    /// When the sound starts.
    pub start: Duration,
    /// How long the sound is held before release.
    pub length: Duration,
    /// What to play, with its level and shared resources.
    pub sound: Sound,
}

impl SoundEvent {
    /// Schedules `sound` at `start`, held for `length` before release.
    pub fn new(
        start: Duration,
        length: Duration,
        sound: Sound,
    ) -> Self {
        Self {
            start,
            length,
            sound,
        }
    }
    /// When the held portion of this sound ends.
    ///
    /// # Panics
    ///
    /// Panics if start plus length exceeds the maximum duration.
    #[inline]
    #[must_use]
    pub fn end(&self) -> Duration {
        self.start + self.length
    }
}

impl Score {
    /// Collects timed sounds, in start order, and a duration, including
    /// any silent tail. A timeline produces its events in this order.
    ///
    /// # Panics
    ///
    /// Panics if an event's start plus length exceeds the maximum duration,
    /// or the score contains more than `u32::MAX` events. Debug builds
    /// also panic if the events are out of start order; release builds
    /// would miss some of them during playback.
    #[track_caller]
    pub fn new(
        duration: Duration,
        events: impl IntoIterator<Item = SoundEvent>,
    ) -> Self {
        let events =
            events.into_iter().collect::<Box<[SoundEvent]>>();
        debug_assert!(
            events.is_sorted_by_key(|event| event.start),
            "score events must be in start order"
        );
        let mut by_end: Box<[u32]> = (0..events.len())
            .map(|index| {
                u32::try_from(index).expect("fewer than 2^32 events")
            })
            .collect();
        by_end.sort_by_key(|&index| events[index as usize].end());
        Self {
            events,
            by_end,
            duration,
        }
    }

    /// Whether the scene has no sound events.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// How long the scene runs.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The events that start in `from..to`.
    #[inline]
    #[must_use]
    pub fn starting_in(
        &self,
        from: Duration,
        to: Duration,
    ) -> &[SoundEvent] {
        let first = self.events.partition_point(|e| e.start < from);
        let end = self.events.partition_point(|e| e.start < to);
        &self.events[first..end.max(first)]
    }

    /// The events that end in `after..=until`, exclusive of `after`: what
    /// the playhead reaches moving backwards from `until` to `after`.
    #[inline]
    pub fn ending_in(
        &self,
        after: Duration,
        until: Duration,
    ) -> impl Iterator<Item = &SoundEvent> {
        let end = |index: &u32| self.events[*index as usize].end();
        let first = self.by_end.partition_point(|i| end(i) <= after);
        let last = self.by_end.partition_point(|i| end(i) <= until);
        self.by_end[first..last.max(first)]
            .iter()
            .map(|&index| &self.events[index as usize])
    }

    /// Render every event offline into interleaved stereo at
    /// `sample_rate`: from time zero until the scene has ended and every
    /// voice has fallen silent (at most 10 s later), rounded up to a
    /// whole block of 64 frames. Uses the same voices and mixing as live
    /// playback, with each event at its exact frame.
    ///
    /// # Panics
    ///
    /// If `sample_rate` is zero.
    pub fn render(&self, sample_rate: u32) -> Vec<f32> {
        assert!(sample_rate > 0, "a sample rate must be positive");
        let to_frame = |time: Duration| frames(time, sample_rate);
        let end = to_frame(self.duration);
        let limit = end + u64::from(sample_rate) * 10;
        let mut engine = Engine::new();
        let mut events = self.events.iter().peekable();
        let mut out = Vec::new();
        let mut discard = drop;
        loop {
            let block_end = engine.frame() + BLOCK as u64;
            while let Some(event) = events
                .next_if(|event| to_frame(event.start) < block_end)
            {
                let start = to_frame(event.start);
                let release = start + to_frame(event.length);
                if let Some(voice) =
                    event.sound.voice(sample_rate, start, release)
                {
                    // Full only if hundreds start in one block; most of
                    // them would be stolen at once anyway.
                    let _ = engine.schedule(voice);
                }
            }
            let finished = engine.frame() >= end
                && events.peek().is_none()
                && engine.is_idle();
            if finished || engine.frame() >= limit {
                return out;
            }
            let written = out.len();
            out.resize(written + BLOCK * 2, 0.0);
            engine.render(&mut out[written..], &mut discard);
        }
    }
}

impl std::fmt::Debug for Score {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Score")
            .field("events", &self.events.len())
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// `time` in whole frames at `rate`, rounded to the nearest.
#[inline]
pub(crate) fn frames(time: Duration, rate: u32) -> u64 {
    // Exact integer maths: a float would drift over long scenes.
    let nanos = time.as_nanos() * u128::from(rate);
    u64::try_from((nanos + 500_000_000) / 1_000_000_000)
        .expect("a scene shorter than millions of years")
}
