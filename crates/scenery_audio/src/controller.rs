//! Host-side voice submission and audio-thread mixing.
use crate::Sound;
use crate::engine::{Engine, Voice};
use crate::score::frames;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

const QUEUE: usize = 1024;
const VOLUME_RAMP: Duration = Duration::from_millis(10);

enum Command {
    Start(Voice),
    StopAll,
}

/// The volume of everything a [`Mixer`] plays, to change from anywhere: a
/// volume control needs only this, and not the [`Controller`]. Its copies
/// all set the same one.
///
/// ```
/// use scenery_audio::{Controller, Sample};
/// let tone = Sample::mono(48_000, vec![0.25; 48_000]);
/// let (mut controller, mut mixer) = Controller::new(48_000);
/// let gain = controller.master_gain();
/// controller.play(&tone.sound())?;
/// gain.set(0.0);
/// let mut out = [0.0; 4_800];
/// mixer.render(&mut out);
/// assert_eq!(out[4_799], 0.0);
/// # Ok::<(), scenery_audio::PlayError>(())
/// ```
#[derive(Clone, Debug)]
pub struct MasterGain(Arc<AtomicU32>);

impl MasterGain {
    fn new() -> Self {
        Self(Arc::new(AtomicU32::new(1.0_f32.to_bits())))
    }

    /// Sets it, clamped to 0..1 and ramped over at most 10 ms.
    pub fn set(&self, gain: f32) {
        let gain = if gain.is_nan() {
            0.0
        } else {
            gain.clamp(0.0, 1.0)
        };
        self.0.store(gain.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Submits sounds from the host thread to a paired [`Mixer`].
/// Voice construction and finished-voice collection happen here, outside
/// the audio callback. A simulation can call [`play`](Self::play) directly.
pub struct Controller {
    sample_rate: u32,
    commands: rtrb::Producer<Command>,
    finished: rtrb::Consumer<Voice>,
    rendered: Arc<AtomicU64>,
    stop_pending: bool,
    volume: MasterGain,
}

impl Controller {
    /// Creates a controller and mixer at `sample_rate` frames per second.
    /// Move the mixer to an audio callback, or render it on the calling thread.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if `sample_rate` is zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_audio::{Controller, Sample};
    /// let click = Sample::mono(48_000, vec![0.25; 480]);
    /// let (mut controller, mut mixer) = Controller::new(48_000);
    /// controller.play(&click.sound())?;
    /// let mut out = [0.0; 128];
    /// mixer.render(&mut out);
    /// assert_eq!(out[0], 0.25);
    /// # Ok::<(), scenery_audio::PlayError>(())
    /// ```
    #[track_caller]
    pub fn new(sample_rate: u32) -> (Self, Mixer) {
        assert!(sample_rate > 0, "a sample rate must be positive");
        let (commands, receive) = rtrb::RingBuffer::new(QUEUE);
        let (send_back, finished) = rtrb::RingBuffer::new(QUEUE);
        let rendered = Arc::new(AtomicU64::new(0));
        let volume = MasterGain::new();
        let controller = Self {
            sample_rate,
            commands,
            finished,
            rendered: Arc::clone(&rendered),
            stop_pending: false,
            volume: volume.clone(),
        };
        let mixer = Mixer {
            engine: Engine::new(),
            commands: receive,
            finished: send_back,
            rendered,
            volume,
            gain: 1.0,
            ramp: 1.0
                / frames(VOLUME_RAMP, sample_rate).max(1) as f32,
        };
        (controller, mixer)
    }

    /// The output sample rate used when constructing voices.
    #[inline]
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The number of frames the mixer has rendered, including silence.
    #[inline]
    #[must_use]
    pub fn frame(&self) -> u64 {
        self.rendered.load(Ordering::Acquire)
    }

    /// `time` in whole output frames, rounded to the nearest: the same
    /// conversion [`Score::render`](crate::Score::render) uses, so live
    /// and offline sound line up.
    #[inline]
    #[must_use]
    pub fn frames(&self, time: Duration) -> u64 {
        frames(time, self.sample_rate)
    }

    /// Plays `sound` at the next available mixer frame, using its default length.
    /// Also collects any voices that have finished.
    ///
    /// # Errors
    ///
    /// Returns an error if the command queue is full or the sound's backend
    /// cannot construct a voice at this output rate.
    pub fn play(&mut self, sound: &Sound) -> Result<(), PlayError> {
        self.collect_finished();
        let start = self.frame();
        let length = self.frames(sound.duration());
        self.schedule_at(sound, start..start.saturating_add(length))
    }

    /// Schedules `sound` over the output frames `held`: it starts at
    /// `held.start` and is released at `held.end`. Schedulers should collect
    /// finished voices once before submitting a batch.
    ///
    /// # Errors
    ///
    /// Returns an error if the command queue is full, the backend cannot
    /// construct a voice at this rate, or `held` ends before it starts.
    // Forced: the player calls this and `collect_finished` on every
    // advance, and LLVM otherwise leaves them out of line.
    #[inline(always)]
    pub fn schedule_at(
        &mut self,
        sound: &Sound,
        held: Range<u64>,
    ) -> Result<(), PlayError> {
        if held.end < held.start {
            return Err(PlayError::InvalidTime);
        }
        let voice = sound
            .voice(self.sample_rate, held.start, held.end)
            .ok_or(PlayError::UnsupportedSampleRate)?;
        self.commands
            .push(Command::Start(voice))
            .map_err(|_| PlayError::QueueFull)
    }

    /// Frees finished voices on the host thread and retries a queued stop.
    #[inline(always)]
    pub fn collect_finished(&mut self) {
        while self.finished.pop().is_ok() {}
        if self.stop_pending {
            self.stop_pending =
                self.commands.push(Command::StopAll).is_err();
        }
    }

    /// Fades out active voices over 5 ms and drops any waiting to start.
    /// A full queue is retried by the next `collect_finished` or `play`.
    pub fn stop_all(&mut self) {
        self.collect_finished();
        self.stop_pending =
            self.commands.push(Command::StopAll).is_err();
    }

    /// Sets master gain, clamped to 0..1 and ramped over at most 10 ms.
    pub fn set_volume(&mut self, gain: f32) {
        self.volume.set(gain);
    }

    /// The master gain, for a volume control to hold.
    #[must_use]
    pub fn master_gain(&self) -> MasterGain {
        self.volume.clone()
    }
}

impl std::fmt::Debug for Controller {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("sample_rate", &self.sample_rate)
            .field("frame", &self.frame())
            .finish_non_exhaustive()
    }
}

/// A sound could not be submitted to the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlayError {
    /// The audio thread has not consumed enough queued commands.
    QueueFull,
    /// The sound's backend cannot run at the output sample rate.
    UnsupportedSampleRate,
    /// The requested release frame comes before the start frame.
    InvalidTime,
}

impl std::fmt::Display for PlayError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(match self {
            Self::QueueFull => "audio command queue is full",
            Self::UnsupportedSampleRate => {
                "sound cannot play at the output sample rate"
            }
            Self::InvalidTime => {
                "sound release frame precedes its start"
            }
        })
    }
}
impl std::error::Error for PlayError {}

/// The audio-thread half of live playback: owns the sounding voices and
/// mixes them. Call [`render`](Self::render) from the audio callback. It
/// does not allocate, lock or block. Finished voices normally return to the
/// controller for destruction; if that queue fills because the controller
/// stopped collecting them, excess voices are dropped on the audio thread.
pub struct Mixer {
    engine: Engine,
    commands: rtrb::Consumer<Command>,
    finished: rtrb::Producer<Voice>,
    rendered: Arc<AtomicU64>,
    volume: MasterGain,
    /// The master gain right now, ramping towards `volume`.
    gain: f32,
    /// How far the gain moves per frame.
    ramp: f32,
}

impl Mixer {
    /// Render the next `out.len() / 2` frames into `out` as interleaved
    /// stereo, overwriting it. Samples are clamped to ±1, then scaled by
    /// the volume.
    pub fn render(&mut self, out: &mut [f32]) {
        let finished = &mut self.finished;
        // Freeing happens on the host thread; only if that queue is full
        // (the host stopped collecting) is a voice freed here.
        let mut discard = |voice| {
            let _ = finished.push(voice);
        };
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::Start(voice) => {
                    if let Err(voice) = self.engine.schedule(voice) {
                        discard(voice);
                    }
                }
                Command::StopAll => {
                    self.engine.stop_all(&mut discard)
                }
            }
        }
        self.engine.render(out, &mut discard);
        let target = self.volume.get();
        if self.gain != target || target != 1.0 {
            for [left, right] in out.as_chunks_mut::<2>().0 {
                self.gain +=
                    (target - self.gain).clamp(-self.ramp, self.ramp);
                *left *= self.gain;
                *right *= self.gain;
            }
        }
        self.rendered.store(self.engine.frame(), Ordering::Release);
    }
}

impl std::fmt::Debug for Mixer {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Mixer")
            .field("frame", &self.engine.frame())
            .finish_non_exhaustive()
    }
}
