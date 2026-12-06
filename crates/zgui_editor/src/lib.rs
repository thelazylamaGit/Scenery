//! An editor window for a [`Movie`], built with zgui: the movie renders
//! with Vello into the window's own GPU device, above a timeline with
//! play/pause and a scrubber.
//!
//! [`Window`] has the same builder as `scenery_player::Window`, so a
//! movie can run in either host.
//!
//! ```no_run
//! use std::time::Duration;
//! use scenery_render::{Movie, Paint, Sink, View};
//! use vello::kurbo::{Affine, Circle};
//! use vello::peniko::Color;
//! use zgui_editor::Window;
//!
//! /// A dot moving right for a second.
//! struct Dot;
//!
//! impl Movie for Dot {
//!     fn duration(&self) -> Duration {
//!         Duration::from_secs(1)
//!     }
//!     fn background(&self) -> Color {
//!         Color::BLACK
//!     }
//!     fn paint(&mut self, time: Duration, view: View, sink: &mut impl Sink) {
//!         let x = 200.0 * time.as_secs_f64();
//!         let place = view.screen_transform(Affine::translate((x, 0.0)));
//!         let fill = Paint { fill: Some(Color::WHITE.into()), stroke: None };
//!         sink.circle(place, Circle::new((0.0, 0.0), 20.0), fill);
//!     }
//! }
//!
//! Window::new("Moving dot", (800.0, 450.0)).run(Dot)?;
//! # Ok::<(), zgui_editor::Error>(())
//! ```
#![warn(missing_docs)]

mod clock;
mod controls;
mod editor;
#[cfg(test)]
mod headless;
mod icons;
mod preview;
mod theme;
mod timeline;

pub use scenery_player::PlaybackMode;
use scenery_render::Movie;
use vello::kurbo::Size;
pub use zgui_ui_tokens::prelude::ColorScheme;

/// What stopped the editor: a desktop that would not open a window, or a
/// machine with no usable graphics device.
pub type Error = zgui::Error;

/// An editor window for a [`Movie`]. Playback runs for the movie's
/// duration.
#[derive(Debug)]
pub struct Window {
    title: &'static str,
    canvas: Size,
    playback_mode: PlaybackMode,
    color_scheme: ColorScheme,
    #[cfg(feature = "audio")]
    score: Option<scenery_audio::Score>,
}

impl Window {
    /// A window titled `title` showing a `(width, height)` canvas, centred
    /// on the origin. The canvas is scaled to fit the preview.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite and positive.
    #[track_caller]
    pub fn new(
        title: &'static str,
        canvas: impl Into<(f64, f64)>,
    ) -> Self {
        let (width, height) = canvas.into();
        assert!(
            width.is_finite() && width > 0.0,
            "canvas width must be finite and positive, got {width}"
        );
        assert!(
            height.is_finite() && height > 0.0,
            "canvas height must be finite and positive, got {height}"
        );
        Self {
            title,
            canvas: Size::new(width, height),
            playback_mode: PlaybackMode::Once,
            color_scheme: ColorScheme::Dark,
            #[cfg(feature = "audio")]
            score: None,
        }
    }

    /// Play `score` through the default output device, in time with the
    /// movie. Sound follows the clock: forwards, mirrored while playing
    /// backwards, and at the playing speed as a change of tempo; a pause
    /// or seek stops it. If the device can't be opened, the editor runs
    /// silently, says why on stderr, and shows its volume control disabled.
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

    /// Use the dark editor colours (the default), the light ones, or
    /// whichever the desktop is set to.
    #[must_use]
    pub fn color_scheme(mut self, scheme: ColorScheme) -> Self {
        self.color_scheme = scheme;
        self
    }

    /// Open the window and play `movie` until the window is closed.
    ///
    /// # Errors
    ///
    /// If no window can be opened or there is no usable graphics device.
    ///
    /// # Panics
    ///
    /// If the movie has no duration, or the Vello renderer can't be
    /// created on the window's device.
    pub fn run(
        self,
        movie: impl Movie + 'static,
    ) -> Result<(), Error> {
        let title = self.title;
        let (width, height) = (self.canvas.width, self.canvas.height);
        let mut setup = Some(editor::Setup {
            movie,
            canvas: self.canvas,
            playback_mode: self.playback_mode,
            color_scheme: self.color_scheme,
            #[cfg(feature = "audio")]
            score: self.score,
        });
        zgui::app()
            .with_title(title)
            .with_size(
                width as f32,
                (height + timeline::HEIGHT) as f32,
            )
            .with_stylesheet(theme::SHEET)
            .with_stylesheet(timeline::SHEET)
            .with_stylesheet(controls::SHEET)
            // zgui builds the view once per window; this app opens one.
            .run(move || {
                editor::editor(
                    setup
                        .take()
                        .expect("the editor opens one window"),
                )
            })
    }
}
