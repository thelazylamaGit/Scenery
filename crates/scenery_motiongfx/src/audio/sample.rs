use crate::Animation;
use std::time::Duration;

/// A shared recorded sample whose plays are animation values.
#[derive(Clone, Debug)]
pub struct Sample(scenery_audio::Sample);

impl Sample {
    /// Takes ownership of mono samples at `sample_rate` frames per second.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the rate is zero.
    #[track_caller]
    pub fn mono(sample_rate: u32, samples: Vec<f32>) -> Self {
        Self(scenery_audio::Sample::mono(sample_rate, samples))
    }

    /// Takes interleaved left/right samples at `sample_rate` frames per second.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the rate is zero or the length is odd.
    #[track_caller]
    pub fn stereo(sample_rate: u32, samples: Vec<f32>) -> Self {
        Self(scenery_audio::Sample::stereo(sample_rate, samples))
    }

    /// Decodes an mp3, WAV, Ogg/Vorbis or FLAC file on the calling thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or decoded.
    #[cfg(feature = "symphonia")]
    pub fn load(
        path: impl AsRef<std::path::Path>,
    ) -> Result<Self, super::LoadError> {
        scenery_audio::Sample::load(path).map(Self)
    }

    /// How long the sample plays at its original rate.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.0.duration()
    }

    /// Creates an animation lasting the sample's duration by default.
    pub fn play<M: 'static>(&self) -> Animation<M> {
        super::animation(self.0.sound())
    }

    /// Borrows the sample with its amplitude multiplied by `gain`.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if gain is negative or not finite.
    #[track_caller]
    pub fn gain(&self, gain: f32) -> AtGain<'_> {
        AtGain(self.0.gain(gain))
    }
}

/// A sample borrowed at a selected gain.
#[derive(Clone, Copy, Debug)]
#[must_use = "make an animation with .play()"]
pub struct AtGain<'a>(scenery_audio::AtGain<'a>);

impl AtGain<'_> {
    /// Creates a sample animation at this gain.
    pub fn play<M: 'static>(self) -> Animation<M> {
        super::animation(self.0.sound())
    }
}
