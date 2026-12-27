//! Instruments, samples and audio mixing for applications and simulations.
//!
//! Create a [`Sound`] from a sample or instrument, then submit it through a
//! [`Controller`]. Its paired [`Mixer`] renders interleaved stereo into an
//! audio callback or an offline buffer. Timed [`Score`] data can also render
//! offline. Opening the default device requires the `cpal` feature.
//!
//! # Examples
//!
//! ```
//! use scenery_audio::{Controller, Sample};
//! let sample = Sample::mono(48_000, vec![0.1; 480]);
//! let (mut controller, mut mixer) = Controller::new(48_000);
//! controller.play(&sample.sound())?;
//! let mut out = [0.0; 128];
//! mixer.render(&mut out);
//! assert_eq!(out[0], 0.1);
//! # Ok::<(), scenery_audio::PlayError>(())
//! ```
#![warn(missing_docs)]

mod controller;
#[cfg(feature = "symphonia")]
mod decode;
mod engine;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
mod instrument;
#[cfg(any(feature = "rustysynth", feature = "symphonia"))]
mod load_error;
#[cfg(feature = "cpal")]
mod output;
mod pitch;
mod player;
mod sample;
mod score;
mod sound;
#[cfg(feature = "rustysynth")]
mod soundfont;

pub use controller::{Controller, MasterGain, Mixer, PlayError};
/// The fundsp version used for synthesizer graphs.
#[cfg(feature = "fundsp")]
pub use fundsp;
#[cfg(any(feature = "fundsp", feature = "rustysynth"))]
pub use instrument::{AtVelocity, Instrument, NOTE_LENGTH};
#[cfg(any(feature = "rustysynth", feature = "symphonia"))]
pub use load_error::LoadError;
#[cfg(feature = "cpal")]
pub use output::{AudioOutput, OutputError};
pub use pitch::Pitch;
pub use player::Player;
pub use sample::{AtGain, Sample};
pub use score::{Score, SoundEvent};
pub use sound::Sound;
#[cfg(feature = "rustysynth")]
pub use soundfont::SoundFont;

const _: () = {
    const fn assert_send<T: Send>() {}
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send::<Mixer>();
    assert_send::<Controller>();
    assert_send_sync::<Sound>();
    assert_send_sync::<Sample>();
    #[cfg(any(feature = "rustysynth", feature = "symphonia"))]
    assert_send_sync::<LoadError>();
    #[cfg(any(feature = "fundsp", feature = "rustysynth"))]
    assert_send_sync::<Instrument>();
};
