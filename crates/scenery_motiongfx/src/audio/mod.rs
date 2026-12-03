//! Sound animations and playback synchronized with a compiled scene.
//!
//! Instruments and samples wrap Scenery's shared audio resources. Each
//! `note` or `play` becomes an ordinary MotionGfx event; sampling pictures
//! never plays sound. [`score`] collects a compiled scene's sounds, for
//! offline rendering or for a [`Player`] that follows a host's clock.
//!
//! # Examples
//!
//! ```
//! use motiongfx::prelude::ms;
//! use scenery_motiongfx::{Scene, chain, wait};
//! use scenery_motiongfx::audio::{Sample, score};
//! let click = Sample::mono(48_000, vec![0.25; 480]);
//! let scene = Scene::<()>::new().compile([
//!     chain([wait(ms(100)), click.play()]),
//! ]);
//! let audio = score(&scene).render(48_000);
//! assert_eq!(audio[2 * 4800], 0.25);
//! ```

mod instrument;
mod sample;

#[cfg(feature = "rustysynth")]
pub use instrument::SoundFont;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
pub use instrument::{AtVelocity, Instrument};
pub use sample::{AtGain, Sample};
#[cfg(any(feature = "rustysynth", feature = "symphonia"))]
pub use scenery_audio::LoadError;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
pub use scenery_audio::NOTE_LENGTH;
#[cfg(feature = "fundsp")]
pub use scenery_audio::fundsp;
#[cfg(feature = "cpal")]
pub use scenery_audio::{AudioOutput, OutputError};
pub use scenery_audio::{Controller, Mixer, Pitch, Player, Score};

/// A compiled scene's sound events, with its duration (including silent
/// waits) for offline rendering's tail.
#[must_use]
pub fn score<M: 'static>(scene: &crate::CompiledScene<M>) -> Score {
    Score::new(
        scene.duration(),
        scene.events::<scenery_audio::Sound>().map(|event| {
            scenery_audio::SoundEvent::new(
                event.start,
                event.length,
                event.payload.clone(),
            )
        }),
    )
}

fn animation<M: 'static>(
    sound: scenery_audio::Sound,
) -> crate::Animation<M> {
    let length = sound.duration();
    crate::event(sound, length)
}
