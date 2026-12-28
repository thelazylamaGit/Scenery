#[cfg(feature = "audio")]
use scenery_motiongfx::audio::score;
use scenery_motiongfx::canvas::{
    CompiledScene, FontFamily, PaintedScene,
};
use scenery_player::{PlaybackMode, Window as Host};

use crate::NextScene;

/// What a failed [`Window::run`] returns.
pub type RunError = scenery_player::Error;

/// A window that plays a compiled scene, with its sound if asked.
#[derive(Debug)]
pub struct Window {
    host: Host,
    #[cfg(feature = "audio")]
    audio: bool,
}

impl Window {
    /// A window titled `title` showing a `(width, height)` canvas, centred
    /// on the origin.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite and positive.
    #[track_caller]
    pub fn new(
        title: &'static str,
        canvas: impl Into<(f64, f64)>,
    ) -> Self {
        Self {
            host: Host::new(title, canvas),
            #[cfg(feature = "audio")]
            audio: false,
        }
    }

    #[cfg(feature = "audio")]
    /// Play the scene's sound events through the default output device.
    #[must_use]
    pub fn audio(mut self) -> Self {
        self.audio = true;
        self
    }

    /// Play once (the default), loop, ping-pong, or loop after an intro.
    #[must_use]
    pub fn playback_mode(mut self, mode: PlaybackMode) -> Self {
        self.host = self.host.playback_mode(mode);
        self
    }

    /// Set the player's controls in `font`: one font's name, or an array of
    /// them, of which each letter is in the first that has it. Fira Sans
    /// unless told otherwise. A scene's font is set on the scene.
    #[must_use]
    pub fn player_font(
        mut self,
        font: impl Into<FontFamily>,
    ) -> Self {
        self.host = self.host.player_font(font);
        self
    }

    /// Open the window and play `animation` until it is closed.
    ///
    /// # Errors
    ///
    /// If there are no fonts for the controls, or the host can't open a window or find a graphics device.
    pub fn run(
        self,
        animation: CompiledScene,
    ) -> Result<(), RunError> {
        self.host(&animation).run(PaintedScene::new(animation))
    }

    /// [Runs](Self::run) `animation`, and what replaces it through `next`
    /// while the window is open. The canvas stays the size it is.
    ///
    /// # Errors
    ///
    /// As [`run`](Self::run).
    pub fn run_live(
        self,
        animation: CompiledScene,
        next: &NextScene,
    ) -> Result<(), RunError> {
        self.host(&animation)
            .run_live(PaintedScene::new(animation), &next.0)
    }

    /// The player's window, with `animation`'s sound if asked.
    #[cfg(feature = "audio")]
    fn host(self, animation: &CompiledScene) -> Host {
        if self.audio {
            self.host.audio(score(animation))
        } else {
            self.host
        }
    }

    #[cfg(not(feature = "audio"))]
    fn host(self, _: &CompiledScene) -> Host {
        self.host
    }
}
