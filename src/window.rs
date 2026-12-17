#[cfg(feature = "audio")]
use scenery_motiongfx::audio::score;
use scenery_motiongfx::canvas::{CompiledScene, PaintedScene};
use scenery_player::PlaybackMode;

#[cfg(not(feature = "editor"))]
use scenery_player::Window as Host;
#[cfg(feature = "editor")]
use zgui_editor::Window as Host;

/// What a failed [`Window::run`] returns, for the host this build uses.
#[cfg(not(feature = "editor"))]
pub type RunError = scenery_player::Error;

/// What a failed [`Window::run`] returns, for the host this build uses.
#[cfg(feature = "editor")]
pub type RunError = zgui_editor::Error;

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

    /// Open the window and play `animation` until it is closed.
    ///
    /// # Errors
    ///
    /// If the host can't open a window or find a graphics device.
    pub fn run(
        self,
        animation: CompiledScene,
    ) -> Result<(), RunError> {
        let host = self.host;
        #[cfg(feature = "audio")]
        let host = if self.audio {
            host.audio(score(&animation))
        } else {
            host
        };
        host.run(PaintedScene::new(animation))
    }
}
