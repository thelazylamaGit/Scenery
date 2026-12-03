//! Shared host wiring for the examples: [`Window`] shows a compiled 2D
//! scene in the winit player by default, or in the zgui editor with the
//! `zgui` feature (`cargo run --example sorting --features zgui`).
//! Examples built on `VelloWinitApp` always use the winit player.
pub use scenery_player::*;

use motiongfx_2d::{CompiledScene, PaintedScene, Painter};
use scenery_motiongfx::audio::score;

#[cfg(not(feature = "zgui"))]
use scenery_player::Window as Host;
#[cfg(feature = "zgui")]
use zgui_editor::Window as Host;

/// What a failed [`Window::run`] returns, for the host this build uses.
#[cfg(not(feature = "zgui"))]
pub type RunError = winit::error::EventLoopError;

/// What a failed [`Window::run`] returns, for the host this build uses.
#[cfg(feature = "zgui")]
pub type RunError = zgui_editor::Error;

/// A window that plays a compiled scene, with its sound if asked.
pub struct Window {
    host: Host,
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
            audio: false,
        }
    }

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
        let mut host = self.host;
        if self.audio {
            host = host.audio(score(&animation));
        }
        host.run(PaintedScene::new(animation, Painter::default()))
    }
}
