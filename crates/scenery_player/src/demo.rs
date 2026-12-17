//! Content drawn with Vello directly, without a timeline or a display
//! list: [`VelloDemo`], run by [`VelloWinitApp`].

use std::fmt;
use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_render::DisplayList;
use vello::Scene;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;

use crate::app::{App, Content};
use crate::{Error, PlaybackConfig, PlaybackState};

/// Custom content for the preview window, drawn directly with Vello from
/// the playback state, for drawing that doesn't use a
/// [`Movie`](scenery_render::Movie). It's drawn by Vello whichever
/// [`Backend`](crate::Backend) is chosen.
pub trait VelloDemo {
    /// The window's title.
    fn window_title(&self) -> &'static str;
    /// The drawing area's starting size in logical pixels; the window
    /// adds room for the controls below it.
    fn initial_logical_size(&self) -> (f64, f64);
    /// The colour the frame is cleared to. Read after `rebuild_scene`, so
    /// it can change with the animation.
    fn background(&self) -> Color {
        Color::from_rgb8(28, 28, 46)
    }
    /// The drawing area (above the controls) changed to `size`, in logical
    /// pixels.
    fn size_changed(&mut self, size: Size);
    /// How long playback runs and what happens at the end. Defaults to
    /// 30 seconds, played once.
    fn playback_config(&self) -> PlaybackConfig {
        PlaybackConfig::new(Duration::from_secs(30))
    }
    /// Draw the frame for `playback.time` into `scene` (already cleared).
    /// Called for playback and seeking alike, so draw from the time rather
    /// than from the previous frame.
    fn rebuild_scene(
        &mut self,
        scene: &mut Scene,
        scale_factor: f64,
        playback: PlaybackState,
    );

    /// Handle a window event the controls didn't use. Cursor positions are
    /// in physical pixels; divide by `scale_factor` for logical ones.
    /// Return `true` if the event changed what the demo draws, so the
    /// window redraws; it otherwise redraws only for playback and window
    /// changes.
    fn window_event(
        &mut self,
        _event: &WindowEvent,
        _scale_factor: f64,
    ) -> bool {
        false
    }
}

/// A [`VelloDemo`] as the window's content.
struct DemoContent<D>(D);

impl<D: VelloDemo> Content for DemoContent<D> {
    fn title(&self) -> &str {
        self.0.window_title()
    }
    fn initial_logical_size(&self) -> (f64, f64) {
        self.0.initial_logical_size()
    }
    fn background(&self) -> Color {
        self.0.background()
    }
    fn size_changed(&mut self, size: Size) {
        self.0.size_changed(size);
    }
    fn playback_config(&self) -> PlaybackConfig {
        self.0.playback_config()
    }
    fn window_event(
        &mut self,
        event: &WindowEvent,
        scale_factor: f64,
    ) -> bool {
        self.0.window_event(event, scale_factor)
    }
    fn paint(
        &mut self,
        _list: &mut DisplayList,
        _scale_factor: f64,
        _playback: PlaybackState,
    ) {
        // Drawn by `paint_scene`, which always draws.
    }
    fn paint_scene(
        &mut self,
        scene: &mut Scene,
        scale_factor: f64,
        playback: PlaybackState,
    ) -> bool {
        self.0.rebuild_scene(scene, scale_factor, playback);
        true
    }
}

/// The preview application for a [`VelloDemo`]: runs it in a window with
/// playback controls. Pass it to winit's `EventLoop::run_app`, then check
/// [`take_error`](Self::take_error): on a failure the app stops the event
/// loop and keeps the error there.
pub struct VelloWinitApp<'s, D: VelloDemo>(App<'s, DemoContent<D>>);

impl<D: VelloDemo> VelloWinitApp<'_, D> {
    /// An app showing `demo`; the window opens when the event loop starts.
    pub fn new(demo: D) -> Self {
        Self(App::new(DemoContent(demo)))
    }

    /// Why the app stopped the event loop, if it failed: the window, GPU
    /// surface or renderer couldn't be created, or a frame couldn't be
    /// drawn. `None` if the window was closed normally.
    pub fn take_error(&mut self) -> Option<Error> {
        self.0.failed.take()
    }
}

impl<D: VelloDemo> fmt::Debug for VelloWinitApp<'_, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VelloWinitApp")
            .field("playback", &self.0.controls.clock.state())
            .field("failed", &self.0.failed)
            .finish_non_exhaustive()
    }
}

impl<D: VelloDemo> ApplicationHandler for VelloWinitApp<'_, D> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.0.resumed(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.0.suspended(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        self.0.window_event(event_loop, id, event);
    }
}
