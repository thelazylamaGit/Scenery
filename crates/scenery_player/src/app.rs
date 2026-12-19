//! The window, its event loop and playback, whatever draws the frames:
//! [`App`] has its [`Frame`] draw [`Content`] each frame, and hands the
//! display lists to the presenter.

use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kurbo::Size;
use peniko::Color;
use scenery_render::Sink;
use scenery_ui::Input;
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::Window as WinitWindow;

use crate::frame::Frame;
use crate::playback::PlaybackControls;
use crate::present::{PresentFrame, Presenter};
use crate::timing::StartupTiming;
use crate::{Backend, Error, PlaybackConfig, PlaybackState};

/// What a window shows: a movie, free of the window and presenter.
pub(crate) trait Content {
    /// The window's title.
    fn title(&self) -> &str;
    /// The drawing area's starting size in logical pixels; the window
    /// adds room for the controls below it.
    fn initial_logical_size(&self) -> (f64, f64);
    /// The colour the frame is cleared to, read after painting.
    fn background(&self) -> Color;
    /// How long playback runs and what happens at the end.
    fn playback_config(&self) -> PlaybackConfig;
    /// Paints the frame for `playback.time` into `sink`, as if the
    /// drawing area, `viewport` logical pixels, were the whole target.
    fn paint(
        &mut self,
        sink: &mut impl Sink,
        viewport: Size,
        scale_factor: f64,
        playback: PlaybackState,
    );
}

/// A window playing `content` with playback controls.
pub(crate) struct App<C> {
    content: C,
    /// Draws the frames into the window.
    presenter: Presenter,
    window: WindowState,
    /// The window's layout, and what it was last drawn into.
    frame: Frame,
    pub(crate) controls: PlaybackControls,
    /// Turns winit's events into the ones the window's nodes take.
    events: WindowEventReducer,
    last_frame: Instant,
    /// Whether a redraw was asked for. One that wasn't is the system's,
    /// which has lost some of what the window showed.
    redraw_asked: Cell<bool>,
    /// Whether to show all of the next frame, not only what changed.
    show_all: bool,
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

impl<C: Content> App<C> {
    /// An app showing `content` drawn with `backend`; the window opens
    /// when the event loop starts.
    pub(crate) fn new(content: C, backend: Backend) -> Self {
        let controls =
            PlaybackControls::new(content.playback_config());
        let mut startup = StartupTiming::from_env();
        let presenter = Presenter::new(backend, startup.as_mut());
        Self {
            content,
            presenter,
            window: WindowState::Suspended(None),
            frame: Frame::new(),
            controls,
            events: WindowEventReducer::default(),
            last_frame: Instant::now(),
            redraw_asked: Cell::new(false),
            show_all: true,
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
            self.redraw_asked.set(true);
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
        self.frame.draw(&mut self.content, &mut self.controls);
        #[cfg(feature = "vello_cpu")]
        let damage =
            (!self.show_all).then_some(&self.frame.damage[..]);
        let presented = self.presenter.present(
            &PresentFrame {
                width: size.width,
                height: size.height,
                background: self.content.background(),
                list: &self.frame.list,
                overlay: &self.frame.overlay,
                #[cfg(feature = "vello_cpu")]
                damage,
            },
            self.startup.as_mut(),
        )?;
        // One that didn't reach the window leaves its changes to the next.
        self.show_all = !presented;
        if presented && let Some(startup) = self.startup.take() {
            startup.finish();
        }
        Ok(())
    }

    /// Sends a window event to the window's nodes, if it is input.
    fn send_to_ui(&mut self, event: &WindowEvent) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        let input = match event {
            WindowEvent::Focused(gained) => {
                Some(Input::WindowFocus(*gained))
            }
            event => self
                .events
                .reduce(window.scale_factor(), event)
                .map(|translated| match translated {
                    WindowEventTranslation::Pointer(event) => {
                        Input::Pointer(event)
                    }
                    WindowEventTranslation::Keyboard(event) => {
                        Input::Key(event)
                    }
                }),
        };
        if let Some(input) = input {
            self.frame.input(&input);
        }
    }

    fn handle_resize(
        &mut self,
        scale_factor: f64,
        size: PhysicalSize<u32>,
    ) {
        let logical = Size::new(
            f64::from(size.width) / scale_factor,
            f64::from(size.height) / scale_factor,
        );
        self.frame.resize(logical, scale_factor);
        self.controls.resized();
        self.last_frame = Instant::now();
        self.show_all = true;
    }

    /// Asks for the next frame of the frame loop, which began drawing at
    /// `started`. Where presenting waits for the display, that paces the
    /// loop; otherwise (on the CPU) the next frame waits until a display
    /// refresh after `started`, rather than drawing frames no one sees.
    fn pace(&self, event_loop: &ActiveEventLoop, started: Instant) {
        if self.presenter.paced_by_display() {
            self.request_redraw();
            return;
        }
        let WindowState::Active(window) = &self.window else {
            return;
        };
        let refresh = window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .unwrap_or(60_000);
        let interval = Duration::from_secs_f64(
            1000.0 / f64::from(refresh.max(1)),
        );
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            started + interval,
        ));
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

impl<C: Content> ApplicationHandler for App<C> {
    fn new_events(
        &mut self,
        event_loop: &ActiveEventLoop,
        cause: StartCause,
    ) {
        // The next frame is due; see `pace`.
        if let StartCause::ResumeTimeReached { .. } = cause {
            event_loop.set_control_flow(ControlFlow::Wait);
            self.request_redraw();
        }
    }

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
            let started = Instant::now();
            if !self.redraw_asked.take() {
                self.show_all = true;
            }
            if let Err(error) = self.render() {
                self.fail(event_loop, error);
                return;
            }
            // Keep the frame loop going only while playing.
            if self.animating() {
                self.pace(event_loop, started);
            }
            return;
        }
        self.tick_playback();
        let before = self.controls.clock.state();
        let mut redraw = false;
        if let WindowState::Active(window) = &self.window {
            let scale = window.scale_factor();
            let size = window.inner_size();
            self.controls.handle_event(
                &event,
                scale,
                Size::new(
                    f64::from(size.width) / scale,
                    f64::from(size.height) / scale,
                ),
            );
        }
        // A seek, play/pause or loss of focus changes the picture.
        redraw |= self.controls.clock.state() != before;
        self.send_to_ui(&event);
        redraw |= self.frame.changed();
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
                self.show_all |= !occluded;
                redraw |= !occluded;
            }
            _ => {}
        }
        if redraw {
            self.request_redraw();
        }
    }
}
