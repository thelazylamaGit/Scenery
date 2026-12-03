#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
use super::Pitch;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
use crate::Animation;

/// A shared Scenery instrument whose notes are animation values.
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
#[derive(Clone, Debug)]
pub struct Instrument(scenery_audio::Instrument);

#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
impl Instrument {
    /// Creates one fundsp graph per sounding note.
    ///
    /// The graph accepts zero inputs or one gate input, and produces mono
    /// or stereo output. Overlapping notes own independent graphs.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the graph has more than one input,
    /// or anything other than one or two outputs.
    #[cfg(feature = "fundsp")]
    #[track_caller]
    pub fn synth<F, U>(voice: F) -> Self
    where
        F: Fn(f32) -> U + Send + Sync + 'static,
        U: scenery_audio::fundsp::audiounit::AudioUnit + 'static,
    {
        Self(scenery_audio::Instrument::synth(voice))
    }

    /// Plays a note for [`super::NOTE_LENGTH`], unless `.over(..)` changes it.
    pub fn note<M: 'static>(
        &self,
        pitch: impl Into<Pitch>,
    ) -> Animation<M> {
        super::animation(self.0.note(pitch))
    }

    /// Borrows this instrument at the selected velocity, from 0 to 1.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if velocity is outside 0..1.
    #[track_caller]
    pub fn velocity(&self, velocity: f32) -> AtVelocity<'_> {
        AtVelocity(self.0.velocity(velocity))
    }
}

/// An instrument borrowed at a selected velocity.
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
#[derive(Clone, Copy, Debug)]
#[must_use = "make a note with .note(pitch)"]
pub struct AtVelocity<'a>(scenery_audio::AtVelocity<'a>);

#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
impl AtVelocity<'_> {
    /// Creates a note animation at this velocity.
    pub fn note<M: 'static>(
        self,
        pitch: impl Into<Pitch>,
    ) -> Animation<M> {
        super::animation(self.0.note(pitch))
    }
}

/// A shared SoundFont whose programs create animation instruments.
#[cfg(feature = "rustysynth")]
#[derive(Clone, Debug)]
pub struct SoundFont(scenery_audio::SoundFont);

#[cfg(feature = "rustysynth")]
impl SoundFont {
    /// Loads a SoundFont from a file on the calling thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or parsed.
    pub fn load(
        path: impl AsRef<std::path::Path>,
    ) -> Result<Self, super::LoadError> {
        scenery_audio::SoundFont::load(path).map(Self)
    }

    /// Selects a preset from bank zero, numbered from zero.
    ///
    /// # Panics
    ///
    /// Panics at the caller's line if the preset does not exist.
    #[track_caller]
    pub fn program(&self, program: u8) -> Instrument {
        Instrument(self.0.program(program))
    }
}
