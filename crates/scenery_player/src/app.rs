//! The window, its event loop and playback, whatever draws the frames:
//! [`App`] samples its [`Content`] each frame into display lists and hands
//! them to the presenter.

use std::sync::Arc;
use std::time::Instant;

use kurbo::Size;
use peniko::Color;
use scenery_render::DisplayList;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window as WinitWindow;

use crate::playback::PlaybackControls;
use crate::present::{GpuPresenter, PresentFrame};
use crate::timing::StartupTiming;
use crate::{Backend, Error, PlaybackConfig, PlaybackState};

/// What a window shows: a movie, or a demo drawing with Vello itself.
pub(crate) trait Content {
    /// The window's title.
    fn title(&self) -> &str;
    /// The drawing area's starting size in logical pixels; the window
    /// adds room for the controls below it.
    fn initial_logical_size(&self) -> (f64, f64);
    /// The colour the frame is cleared to, read after painting.
    fn background(&self) -> Color;
    /// The drawing area changed to `size`, in logical pixels.
    fn size_changed(&mut self, size: Size);
    /// How long playback runs and what happens at the end.
    fn playback_config(&self) -> PlaybackConfig;
    /// A window event the controls didn't use; `true` if it changed the
    /// picture.
    fn window_event(
        &mut self,
        _event: &WindowEvent,
        _scale_factor: f64,
    ) -> bool {
        false
    }
    /// Paints the frame for `playback.time` into `list`, already cleared.
    fn paint(
        &mut self,
        list: &mut DisplayList,
        scale_factor: f64,
        playback: PlaybackState,
    );
    /// Draws the frame into `scene`, already cleared, and returns `true`,
    /// for content drawn with Vello directly; it's then not painted into
    /// a list. The default draws nothing and returns `false`.
    #[cfg(feature = "vello")]
    fn paint_scene(
        &mut self,
        _scene: &mut vello::Scene,
        _scale_factor: f64,
        _playback: PlaybackState,
    ) -> bool {
        false
    }
}

/// A window playing `content` with playback controls.
pub(crate) struct App<'s, C> {
    content: C,
    /// Which renderer draws the frames.
    pub(crate) backend: Backend,
    /// Draws the frames into the window.
    presenter: GpuPresenter<'s>,
    window: WindowState,
    /// The frame's content, painted each frame.
    list: DisplayList,
    /// The playback controls, painted over `list`.
    overlay: DisplayList,
    /// The frame of content drawn with Vello directly.
    #[cfg(feature = "vello")]
    scene: vello::Scene,
    pub(crate) controls: PlaybackControls,
    last_frame: Instant,
    /// Hidden behind other windows. Not every platform reports this.
    occluded: bool,
    /// The first failure, which stopped the event loop.
    pub(crate) failed: Option<crate::Error>,
    /// The startup report, until the first frame is shown.
    startup: Option<StartupTiming>,
    /// The scene's sound, driven by the clock; see `Window::audio`.
    #[cfg(feature = "audio")]
    pub(crate) audio: Option<crate::audio::AudioSync>,
}

/// Whether the app has a window to draw to.
enum WindowState {
    /// Nothing to draw to; holds the window to reuse on resume, if one was
    /// made.
    Suspended(Option<Arc<WinitWindow>>),
    /// Drawing to the window.
    Active(Arc<WinitWindow>),
}

impl<C: Content> App<'_, C> {
    /// An app showing `content`; the window opens when the event loop
    /// starts.
    pub(crate) fn new(content: C) -> Self {
        let controls =
            PlaybackControls::new(content.playback_config());
        let mut startup = StartupTiming::from_env();
        let presenter = GpuPresenter::new();
        if let Some(startup) = &mut startup {
            startup.mark("instance");
        }
        Self {
            content,
            backend: Backend::default(),
            presenter,
            window: WindowState::Suspended(None),
            list: DisplayList::new(),
            overlay: DisplayList::new(),
            #[cfg(feature = "vello")]
            scene: vello::Scene::new(),
            controls,
            last_frame: Instant::now(),
            occluded: false,
            failed: None,
            startup,
            #[cfg(feature = "audio")]
            audio: None,
        }
    }

    /// Stops the event loop with `error`, keeping only the first failure.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Error) {
        self.failed.get_or_insert(error);
        event_loop.exit();
    }

    fn request_redraw(&self) {
        if let WindowState::Active(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Whether to keep drawing frames: only while time moves and the
    /// window is visible. Otherwise the host waits for a change.
    fn animating(&self) -> bool {
        let WindowState::Active(window) = &self.window else {
            return false;
        };
        let size = window.inner_size();
        self.controls.clock.state().playing
            && !self.occluded
            && size.width > 0
            && size.height > 0
    }

    fn tick_playback(&mut self) {
        let now = Instant::now();
        #[cfg(feature = "audio")]
        let before = self.controls.clock.state();
        self.controls
            .clock
            .advance(now.duration_since(self.last_frame));
        self.last_frame = now;
        #[cfg(feature = "audio")]
        if let Some(audio) = &mut self.audio {
            audio.update(before, self.controls.clock.state());
        }
    }

    /// Paints the frame for the current time and presents it.
    fn render(&mut self) -> Result<(), Error> {
        self.tick_playback();
        let WindowState::Active(window) = &self.window else {
            return Ok(());
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let scale_factor = window.scale_factor();
        let playback = self.controls.clock.state();

        self.list.clear();
        #[cfg(feature = "vello")]
        let scene_painted = {
            self.scene.reset();
            self.content.paint_scene(
                &mut self.scene,
                scale_factor,
                playback,
            )
        };
        #[cfg(not(feature = "vello"))]
        let scene_painted = false;
        if !scene_painted {
            self.content.paint(
                &mut self.list,
                scale_factor,
                playback,
            );
        }
        self.overlay.clear();
        self.controls.draw(
            &mut self.overlay,
            scale_factor,
            Size::new(
                f64::from(size.width) / scale_factor,
                f64::from(size.height) / scale_factor,
            ),
        );

        let presented = self.presenter.present(
            PresentFrame {
                width: size.width,
                height: size.height,
                background: self.content.background(),
                backend: self.backend,
                list: &self.list,
                overlay: &self.overlay,
                #[cfg(feature = "vello")]
                scene: &mut self.scene,
                #[cfg(feature = "vello")]
                scene_painted,
            },
            self.startup.as_mut(),
        )?;
        if presented && let Some(startup) = self.startup.take() {
            startup.finish();
        }
        Ok(())
    }

    fn handle_resize(
        &mut self,
        scale_factor: f64,
        size: PhysicalSize<u32>,
    ) {
        let logical_width = f64::from(size.width) / scale_factor;
        let logical_height = f64::from(size.height) / scale_factor;
        self.content.size_changed(Size::new(
            logical_width,
            (logical_height - PlaybackControls::HEIGHT).max(0.0),
        ));
        self.controls.resized();
        self.last_frame = Instant::now();
    }

    /// Opens the window, or reuses the one kept while suspended, and
    /// connects the presenter to it.
    fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Result<(), Error> {
        let WindowState::Suspended(cached) = &mut self.window else {
            return Ok(());
        };
        let window = match cached.take() {
            Some(window) => window,
            None => {
                let (w, h) = self.content.initial_logical_size();
                let attributes = WinitWindow::default_attributes()
                    .with_inner_size(LogicalSize::new(
                        w,
                        h + PlaybackControls::HEIGHT,
                    ))
                    .with_title(self.content.title());
                Arc::new(event_loop.create_window(attributes)?)
            }
        };
        if let Some(startup) = &mut self.startup {
            startup.mark("window");
        }
        self.handle_resize(
            window.scale_factor(),
            window.inner_size(),
        );
        self.presenter.open(window.clone(), self.startup.as_mut())?;
        self.window = WindowState::Active(window);
        self.last_frame = Instant::now();
        self.request_redraw();
        Ok(())
    }
}

impl<C: Content> ApplicationHandler for App<'_, C> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.open(event_loop) {
            self.fail(event_loop, error);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.controls.clock.pause();
        self.controls.resized();
        if let WindowState::Active(window) = &self.window {
            self.presenter.suspend();
            self.window =
                WindowState::Suspended(Some(window.clone()));
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        // Events can still arrive between a failure and the loop stopping.
        if self.failed.is_some() {
            return;
        }
        if let WindowEvent::RedrawRequested = event {
            if let Err(error) = self.render() {
                self.fail(event_loop, error);
                return;
            }
            // Keep the frame loop going only while playing; vsync paces it.
            if self.animating() {
                self.request_redraw();
            }
            return;
        }
        self.tick_playback();
        let before = self.controls.clock.state();
        let mut redraw = false;
        if let WindowState::Active(window) = &self.window {
            let scale = window.scale_factor();
            let size = window.inner_size();
            let consumed = self.controls.handle_event(
                &event,
                scale,
                Size::new(
                    f64::from(size.width) / scale,
                    f64::from(size.height) / scale,
                ),
            );
            if !consumed {
                redraw = self.content.window_event(&event, scale);
            }
        }
        // A seek, play/pause or loss of focus changes the picture.
        redraw |= self.controls.clock.state() != before;
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                let WindowState::Active(window) = &self.window else {
                    return;
                };
                let scale_factor = window.scale_factor();
                self.handle_resize(scale_factor, size);
                // Draw now for smooth resizing; the request also restarts
                // the frame loop after the window is restored.
                if let Err(error) = self.render() {
                    self.fail(event_loop, error);
                    return;
                }
                redraw = true;
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor, ..
            } => {
                if let WindowState::Active(window) = &self.window {
                    let size = window.inner_size();
                    self.handle_resize(scale_factor, size);
                }
                redraw = true;
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                redraw |= !occluded;
            }
            _ => {}
        }
        if redraw {
            self.request_redraw();
        }
    }
}
