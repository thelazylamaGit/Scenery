//! A native window that plays a [`Movie`] and adds playback controls and a
//! [timeline](Track). Any animation system can provide the movie, and any
//! `scenery_render` backend can draw it, on the GPU or the CPU: each is a
//! feature (see [`Backend`]). It is an app on `scenery_ui_winit`, which
//! opens the window.
//!
//! ```no_run
//! use std::time::Duration;
//! use scenery_player::Window;
//! use scenery_render::{Changes, Movie, Paint, Sink, View};
//! use kurbo::{Affine, Circle};
//! use peniko::Color;
//!
//! /// A dot moving right for a second, and where it is.
//! struct Dot(f64);
//!
//! impl Movie for Dot {
//!     fn duration(&self) -> Duration {
//!         Duration::from_secs(1)
//!     }
//!     fn background(&self) -> Color {
//!         Color::BLACK
//!     }
//!     fn update(&mut self, time: Duration) -> Changes {
//!         self.0 = 200.0 * time.as_secs_f64();
//!         Changes::Everything
//!     }
//!     fn paint(&mut self, view: View, sink: &mut impl Sink) {
//!         let place = view.screen_transform(Affine::translate((self.0, 0.0)));
//!         let fill = Paint { fill: Some(Color::WHITE.into()), stroke: None };
//!         sink.circle(place, Circle::new((0.0, 0.0), 20.0), fill);
//!     }
//! }
//!
//! Window::new("Moving dot", (800.0, 450.0)).run(Dot(0.0))?;
//! # Ok::<(), scenery_player::Error>(())
//! ```
#![warn(missing_docs)]
use std::error::Error as StdError;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use kurbo::Size;
use scenery_render::Movie;
pub use scenery_text::{FontFamily, fonts};
use scenery_ui::style::ColorScheme;

#[cfg(feature = "audio")]
pub mod audio;
#[cfg(feature = "capture")]
mod capture;
mod controls;
mod next;
pub mod playback;
mod player;
mod time;

pub use controls::Track;
pub use next::NextMovie;
pub use playback::{
    Playback, PlaybackConfig, PlaybackMode, PlaybackState,
};
pub use scenery_ui_winit::Backend;

use player::Player;
#[cfg(feature = "audio")]
use player::Sound;

/// The environment variable that makes [`Window::run`] draw frames into
/// PNG files in the directory it names instead of opening a window: see
/// [`Window::capture`]. Needs the `capture` feature.
pub const CAPTURE_VARIABLE: &str = "SCENERY_CAPTURE";

/// With [`CAPTURE_VARIABLE`], the times to draw, in seconds, separated by
/// commas (`0,1.5,3`). By default the start, a third, two thirds and the
/// end.
pub const CAPTURE_TIMES_VARIABLE: &str = "SCENERY_CAPTURE_TIMES";

/// With [`CAPTURE_VARIABLE`], physical pixels per logical pixel (`2` for
/// a high-density display). By default 1.
pub const CAPTURE_SCALE_VARIABLE: &str = "SCENERY_CAPTURE_SCALE";

/// The colours of a window's controls and title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Theme {
    /// Dark, whatever the user prefers elsewhere.
    #[default]
    Dark,
    /// Light, likewise.
    Light,
    /// As the user's system is, changing with it. Frames drawn without a
    /// window have no system to ask, and are light.
    System,
}

/// A preview window for a [`Movie`]. Playback runs for the movie's
/// duration, or for a second if that is zero.
#[derive(Debug)]
pub struct Window {
    title: &'static str,
    canvas: Size,
    playback_mode: PlaybackMode,
    backend: Backend,
    track: Track,
    theme: Theme,
    font: FontFamily,
    #[cfg(feature = "audio")]
    score: Option<scenery_audio::Score>,
}

impl Window {
    /// A window titled `title` showing a `(width, height)` canvas, centred
    /// on the origin. The canvas is scaled to fit the window.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite and positive.
    pub fn new(
        title: &'static str,
        canvas: impl Into<(f64, f64)>,
    ) -> Self {
        let (width, height) = canvas.into();
        let canvas = Size::new(width, height);
        assert!(
            canvas.width.is_finite() && canvas.width > 0.0,
            "canvas width must be finite and positive, got {width}"
        );
        assert!(
            canvas.height.is_finite() && canvas.height > 0.0,
            "canvas height must be finite and positive, got {height}"
        );
        Self {
            title,
            canvas,
            playback_mode: PlaybackMode::Once,
            backend: Backend::default(),
            track: Track::default(),
            theme: Theme::default(),
            // Its own, even if the movie's is another.
            font: fonts::BUILT_IN
                .map(FontFamily::from)
                .unwrap_or_default(),
            #[cfg(feature = "audio")]
            score: None,
        }
    }

    /// Play `score` through the default output device, in time with the
    /// movie. Sound plays while time moves forwards and stops on a pause,
    /// seek or reverse; resuming starts with the events after the new
    /// time. If the device can't be opened, the preview runs silently and
    /// says why on stderr.
    #[cfg(feature = "audio")]
    #[must_use]
    pub fn audio(mut self, score: scenery_audio::Score) -> Self {
        self.score = Some(score);
        self
    }

    /// Play once (the default), loop, ping-pong, or loop after an intro.
    #[must_use]
    pub fn playback_mode(mut self, mode: PlaybackMode) -> Self {
        self.playback_mode = mode;
        self
    }

    /// Draw with `backend` (see [`Backend::default`]).
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Show the time on `track` (see [`Track::default`]).
    #[must_use]
    pub fn track(mut self, track: Track) -> Self {
        self.track = track;
        self
    }

    /// Colour the controls by `theme`: dark, unless told otherwise. The
    /// movie keeps its own colours.
    #[must_use]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// Set the controls in `font`: one font's name, or an array of them, of
    /// which each letter is in the first that has it. They are names of
    /// fonts [registered](fonts::register), or of the computer's after
    /// `fonts::use_system_fonts`. The movie keeps its own.
    ///
    /// By default they are in Fira Sans or, without the `fira-sans`
    /// feature, in the first font registered, or the computer's.
    ///
    /// ```no_run
    /// use scenery_player::{Window, fonts};
    ///
    /// # let inter: &[u8] = &[];
    /// // `include_bytes!` of its file.
    /// fonts::register(inter);
    /// let window = Window::new("Movie", (800.0, 450.0))
    ///     .player_font(["Inter", "system-ui"]);
    /// ```
    #[must_use]
    pub fn player_font(
        mut self,
        font: impl Into<FontFamily>,
    ) -> Self {
        self.font = font.into();
        self
    }

    /// Open the window and play `movie` until the window is closed.
    ///
    /// With [`CAPTURE_VARIABLE`] set, draws frames into PNG files
    /// instead, as [`capture`](Self::capture) does, at the times
    /// [`CAPTURE_TIMES_VARIABLE`] gives and the scale
    /// [`CAPTURE_SCALE_VARIABLE`] gives, prints their paths, and returns
    /// without opening a window.
    ///
    /// # Errors
    ///
    /// If there are no fonts for the controls, the event loop, window,
    /// surface or renderer can't be created, or a frame can't be drawn.
    /// With [`CAPTURE_VARIABLE`] set, as [`capture`](Self::capture), or if
    /// the other capture variables can't be read, or the player was built
    /// without its `capture` feature.
    pub fn run(self, movie: impl Movie) -> Result<(), Error> {
        self.open(movie, None)
    }

    /// [Runs](Self::run) `movie`, and what replaces it through `next` while
    /// the window is open. The canvas stays the size it is.
    ///
    /// # Errors
    ///
    /// As [`run`](Self::run).
    pub fn run_live<M: Movie>(
        self,
        movie: M,
        next: &NextMovie<M>,
    ) -> Result<(), Error> {
        self.open(movie, Some(next.clone()))
    }

    fn open<M: Movie>(
        self,
        movie: M,
        next: Option<NextMovie<M>>,
    ) -> Result<(), Error> {
        if let Some(dir) = std::env::var_os(CAPTURE_VARIABLE) {
            return self.capture_from_env(movie, PathBuf::from(dir));
        }
        check_fonts()?;
        let size = player::window_size(self.canvas, self.track);
        let window = scenery_ui_winit::Window::new(
            self.title,
            (size.width, size.height),
        )
        .min_size(player::min_window_size(size, self.track))
        .backend(self.backend);
        // Its title bar too.
        let window = match self.theme {
            Theme::Dark => window.color_scheme(ColorScheme::Dark),
            Theme::Light => window.color_scheme(ColorScheme::Light),
            Theme::System => window,
        };
        let mut player = Player::new(
            movie,
            self.canvas,
            self.playback_mode,
            self.track,
            self.theme,
            self.font,
        );
        #[cfg(feature = "audio")]
        if let Some(score) = self.score {
            let mode = self.playback_mode;
            let sync = if next.is_some() {
                // A silent movie's replacement may have sound.
                audio::AudioSync::connect(score, mode).map(Some)
            } else {
                audio::AudioSync::open(score, mode)
            };
            match sync {
                Ok(Some(sync)) => {
                    player.set_sound(Sound::Playing(Box::new(sync)));
                }
                // The score has nothing in it.
                Ok(None) => {}
                Err(error) => {
                    eprintln!("playing without sound: {error}");
                    player.set_sound(Sound::NoDevice);
                }
            }
        }
        if let Some(next) = next {
            player.follow(next);
        }
        Ok(window.run_app(player)?)
    }
}

impl Window {
    /// Draws the window, `scale_factor` physical pixels to the logical
    /// one, at its starting size, paused at each of `times`, into PNG
    /// files in `dir` (made if missing), named from the title and the
    /// time's index: `moving-square-0.png`. Returns their paths.
    ///
    /// Everything a window shows is drawn, controls included, through the
    /// same layout and painting; frames are drawn on the CPU, so no
    /// window, display or GPU is needed.
    ///
    /// # Errors
    ///
    /// If there are no fonts for the controls, the frame is too large to
    /// draw, or a file can't be written.
    #[cfg(feature = "capture")]
    pub fn capture(
        self,
        movie: impl Movie,
        times: &[Duration],
        scale_factor: f64,
        dir: impl AsRef<std::path::Path>,
    ) -> Result<Vec<PathBuf>, Error> {
        check_fonts()?;
        capture::capture(
            Player::new(
                movie,
                self.canvas,
                self.playback_mode,
                self.track,
                self.theme,
                self.font,
            ),
            player::window_size(self.canvas, self.track),
            times,
            scale_factor,
            dir.as_ref(),
            &capture::file_name(self.title),
        )
    }

    /// [`capture`](Self::capture), as the capture variables ask.
    fn capture_from_env(
        self,
        movie: impl Movie,
        dir: PathBuf,
    ) -> Result<(), Error> {
        let scale = match std::env::var(CAPTURE_SCALE_VARIABLE) {
            Err(_) => 1.0,
            Ok(value) => value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .ok_or(Error::CaptureSetting(
                    CAPTURE_SCALE_VARIABLE,
                    value,
                ))?,
        };
        let end = movie.duration();
        let times = match std::env::var(CAPTURE_TIMES_VARIABLE) {
            Err(_) => vec![Duration::ZERO, end / 3, end * 2 / 3, end],
            Ok(value) => parse_times(&value).ok_or(
                Error::CaptureSetting(CAPTURE_TIMES_VARIABLE, value),
            )?,
        };
        #[cfg(feature = "capture")]
        {
            for path in self.capture(movie, &times, scale, dir)? {
                println!("{}", path.display());
            }
            Ok(())
        }
        #[cfg(not(feature = "capture"))]
        {
            let _ = (movie, times, scale, dir);
            Err(Error::CaptureUnavailable)
        }
    }
}

/// Fails if there's nothing to draw the controls' text with.
fn check_fonts() -> Result<(), Error> {
    if fonts::snapshot().has_fonts() {
        Ok(())
    } else {
        Err(Error::NoFonts(fonts::NoFontsError))
    }
}

/// Seconds separated by commas, each finite and not negative.
fn parse_times(value: &str) -> Option<Vec<Duration>> {
    value
        .split(',')
        .map(|part| {
            let seconds = part.trim().parse::<f64>().ok()?;
            Duration::try_from_secs_f64(seconds).ok()
        })
        .collect()
}

/// Why the player stopped before its window was closed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The window couldn't be opened or drawn to.
    Window(scenery_ui_winit::Error),
    /// There are no fonts to draw the controls with.
    NoFonts(fonts::NoFontsError),
    /// The window to capture is wider or taller than can be drawn, in
    /// physical pixels.
    CaptureTooLarge(u32, u32),
    /// A captured frame, or its directory, couldn't be written there.
    Capture(PathBuf, std::io::Error),
    /// A capture variable (named) holds a value that can't be read.
    CaptureSetting(&'static str, String),
    /// [`CAPTURE_VARIABLE`] is set, but the player was built without its
    /// `capture` feature.
    CaptureUnavailable,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // It says all this would.
            Self::Window(error) => error.fmt(f),
            Self::NoFonts(error) => error.fmt(f),
            Self::CaptureTooLarge(width, height) => write!(
                f,
                "a frame of {width}x{height} pixels is too large to draw"
            ),
            Self::Capture(path, _) => {
                write!(f, "could not write {}", path.display())
            }
            Self::CaptureSetting(name, value) => {
                write!(f, "{name} can't be read: {value:?}")
            }
            Self::CaptureUnavailable => write!(
                f,
                "{CAPTURE_VARIABLE} is set, but the player was built \
                 without its `capture` feature"
            ),
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Window(error) => error.source(),
            Self::Capture(_, error) => Some(error),
            Self::NoFonts(_)
            | Self::CaptureTooLarge(..)
            | Self::CaptureSetting(..)
            | Self::CaptureUnavailable => None,
        }
    }
}

impl From<scenery_ui_winit::Error> for Error {
    fn from(error: scenery_ui_winit::Error) -> Self {
        Self::Window(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_times_are_seconds_separated_by_commas() {
        assert_eq!(
            parse_times("0, 1.5,3"),
            Some(vec![
                Duration::ZERO,
                Duration::from_millis(1500),
                Duration::from_secs(3),
            ])
        );
        assert_eq!(parse_times("1,-2"), None);
        assert_eq!(parse_times("1,,2"), None);
        assert_eq!(parse_times("soon"), None);
    }
}
