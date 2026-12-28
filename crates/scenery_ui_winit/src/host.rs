//! [`Host`]: the event loop's side of a window.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use scenery_present::{Frame, Presenter};
use scenery_ui::scenery_text::fonts;
use scenery_ui::style::{ColorScheme, CursorIcon};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{Input, ScrollPhase, Ui};
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    MouseScrollDelta, StartCause, TouchPhase, WindowEvent,
};
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoopProxy,
};
use winit::window::{Theme, Window as WinitWindow};

use crate::cadence::Cadence;
use crate::screen::Screen;
use crate::{App, Error, Window};

/// The refresh rate, in millihertz, of a display that doesn't say.
const REFRESH: u32 = 60_000;

/// What wakes the event loop that isn't an event of the window's.
#[derive(Debug)]
pub(crate) enum Wake {
    /// The system was read again: whether the user asks for less motion.
    #[cfg_attr(
        not(any(windows, target_os = "macos", feature = "a11y")),
        expect(dead_code, reason = "nothing tells of it there")
    )]
    ReducedMotion(bool),
    /// So was which colours the user prefers. winit tells of it elsewhere.
    #[cfg(all(unix, not(target_os = "macos"), feature = "a11y"))]
    ColorScheme(ColorScheme),
    /// Windows has the thread in a loop of its own, in which nothing else
    /// tells that something is due (see `windows.rs`).
    #[cfg(windows)]
    Held,
    /// The app asks for a frame.
    App,
    /// A stylesheet was read again.
    #[cfg(feature = "hot-reload")]
    Reloaded,
    /// Assistive technology asks for something.
    #[cfg(feature = "a11y")]
    Access(accesskit_winit::Event),
}

/// Wakes the event loop for the app.
// winit's is only `Send` on Windows.
struct AppWaker(Mutex<EventLoopProxy<Wake>>);

impl std::task::Wake for AppWaker {
    fn wake(self: Arc<Self>) {
        let proxy = self.0.lock().expect("lock poisoned");
        // Fails only once the event loop is gone.
        let _ = proxy.send_event(Wake::App);
    }
}

/// Runs an app in a window.
pub(crate) struct Host<A> {
    app: A,
    screen: Screen,
    /// Wakes the event loop from elsewhere.
    wake: EventLoopProxy<Wake>,
    /// What the window is opened with.
    options: Window,
    /// Before the window, as it must be let go of first.
    #[cfg(feature = "a11y")]
    access: crate::access::Access,
    #[cfg(feature = "text-input")]
    input_method: crate::typing::InputMethod,
    #[cfg(feature = "clipboard")]
    clipboard: crate::typing::Clipboard,
    window: WindowState,
    presenter: Presenter,
    /// Turns winit's events into the ones nodes take.
    events: WindowEventReducer,
    /// The pointer the window shows over it, if it shows one.
    cursor: Option<CursorIcon>,
    /// Whether a redraw was asked for. One that wasn't is the system's,
    /// which has lost some of what the window showed.
    redraw_asked: bool,
    /// Whether to show all of the next frame, not only what changed.
    show_all: bool,
    /// Hidden behind other windows. Not every platform reports this.
    occluded: bool,
    /// When the next frame of what moves is due.
    cadence: Cadence,
    /// The first failure, which stopped the event loop.
    failed: Option<Error>,
}

/// Whether there's a window to draw to.
enum WindowState {
    /// Nothing to draw to; holds the window to reuse on resume, if one was
    /// made.
    Suspended(Option<Arc<WinitWindow>>),
    /// Drawing to the window.
    Active(Arc<WinitWindow>),
}

impl<A: App> Host<A> {
    /// Builds `app`; its window opens when the event loop starts.
    /// What happens outside its window reaches it through `wake`.
    pub(crate) fn new(
        options: Window,
        mut app: A,
        wake: EventLoopProxy<Wake>,
    ) -> Self {
        // First, as the startup report begins with it.
        let presenter = Presenter::new(options.backend);
        let waker = AppWaker(Mutex::new(wake.clone()));
        app.set_waker(Arc::new(waker).into());
        // With the application's, shared with its scenes.
        let mut fonts = fonts::snapshot();
        // Before the window's, so that those don't stand for them.
        #[cfg(feature = "system-fonts")]
        fonts.load_system_fonts();
        for (index, file) in options.fonts.iter().enumerate() {
            assert!(
                fonts.register_font(*file),
                "font {index} of the window holds no readable fonts"
            );
        }
        let mut ui = Ui::with_fonts(fonts);

        for sheet in &options.sheets {
            ui.add_stylesheet(sheet);
        }
        let reduced = crate::preferences::reduced_motion();
        let settle_in = |ui: &mut Ui| {
            // The system moves the content on after a touchpad's fingers
            // lift, sending it as scrolls, which the gesture follows.
            ui.set_coasting(!cfg!(target_os = "macos"));
            // And there, scrolling past an end stretches it.
            ui.set_overscroll(cfg!(target_os = "macos"));
            ui.set_reduced_motion(reduced);
        };
        // Before the application's nodes, which may set them otherwise.
        settle_in(&mut ui);
        if let Some(scheme) = options.color_scheme {
            ui.set_color_scheme(scheme);
        }
        let mut screen = Screen::new(ui, &mut app);
        // On is the default, which the application may have turned off.
        if !options.user_zoom {
            screen.ui.set_user_zoom(screen.window, false);
        }
        #[cfg(feature = "devtools")]
        settle_in(screen.tools_ui());
        Self {
            screen,
            app,
            options,
            wake,
            #[cfg(feature = "a11y")]
            access: crate::access::Access::default(),
            #[cfg(feature = "text-input")]
            input_method: crate::typing::InputMethod::default(),
            #[cfg(feature = "clipboard")]
            clipboard: crate::typing::Clipboard::default(),
            window: WindowState::Suspended(None),
            presenter,
            events: WindowEventReducer::default(),
            cursor: Some(CursorIcon::Default),
            redraw_asked: false,
            show_all: true,
            occluded: false,
            cadence: Cadence::default(),
            failed: None,
        }
    }

    /// Reads the window's CSS files again as they change, waking the event
    /// loop to show them. Says on stderr what is wrong in
    /// one, or that they can't be watched.
    #[cfg(feature = "hot-reload")]
    pub(crate) fn hot_reload(&mut self) {
        let wake = self.wake.clone();
        let watching =
            self.screen.ui.hot_reload(move |read| match read {
                // Fails only once the event loop is gone.
                Ok(()) => drop(wake.send_event(Wake::Reloaded)),
                Err(error) => eprintln!("{error}"),
            });
        if let Err(error) = watching {
            eprintln!("stylesheets won't reload: {error}");
        }
    }

    /// Tells assistive technology what is in the window, once it opens.
    /// What that asks for wakes the event loop.
    #[cfg(feature = "a11y")]
    pub(crate) fn accessible(&mut self) {
        let wake = self.wake.clone();
        let Screen { ui, window, .. } = &mut self.screen;
        self.access.start(wake, ui, *window, &self.options.title);
    }

    /// The failure that stopped the event loop, if one did.
    pub(crate) fn finish(self) -> Result<(), Error> {
        self.failed.map_or(Ok(()), Err)
    }

    /// Stops the event loop with `error`, keeping only the first failure.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Error) {
        self.failed.get_or_insert(error);
        event_loop.exit();
    }

    /// Asks for a frame, unless no one can see the window: what changed
    /// while it was minimized, hidden or covered is drawn when it shows.
    fn request_redraw(&mut self) {
        if let WindowState::Active(window) = &self.window
            && self.seen()
        {
            self.redraw_asked = true;
            window.request_redraw();
        }
    }

    /// Whether the window can be seen: it is open, not occluded, and has
    /// an area.
    fn seen(&self) -> bool {
        let WindowState::Active(window) = &self.window else {
            return false;
        };
        let size = window.inner_size();
        !self.occluded && size.width > 0 && size.height > 0
    }

    /// Opens the window, or reuses the one kept while suspended, connects
    /// the presenter to it and shows it with its first frame.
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
                let min = self.options.min_size;
                let size = self.options.size.max(min);
                let attributes = WinitWindow::default_attributes()
                    .with_inner_size(LogicalSize::new(
                        size.width,
                        size.height,
                    ))
                    .with_min_inner_size(LogicalSize::new(
                        min.width, min.height,
                    ))
                    .with_title(&self.options.title)
                    .with_theme(self.options.color_scheme.map(
                        |scheme| match scheme {
                            ColorScheme::Light => Theme::Light,
                            ColorScheme::Dark => Theme::Dark,
                        },
                    ))
                    // Until its first frame is drawn: opening the GPU
                    // takes long enough to see a blank window.
                    .with_visible(false);
                let window =
                    Arc::new(event_loop.create_window(attributes)?);
                #[cfg(target_os = "macos")]
                crate::macos::install();
                crate::preferences::watch(&window, self.wake.clone());
                #[cfg(feature = "a11y")]
                self.access.open(event_loop, &window);
                window
            }
        };
        if let Some(theme) = window.theme() {
            self.prefer(theme);
        }
        self.presenter.open(window.clone())?;
        self.window = WindowState::Active(window.clone());
        self.resized(window.scale_factor());
        // Drawn here, as a hidden window isn't asked to redraw itself.
        self.render()?;
        window.set_visible(true);
        self.request_redraw();
        Ok(())
    }

    /// The user prefers `theme`, unless the window keeps to one.
    fn prefer(&mut self, theme: Theme) {
        if self.options.color_scheme.is_none() {
            self.screen.ui.set_color_scheme(match theme {
                Theme::Light => ColorScheme::Light,
                Theme::Dark => ColorScheme::Dark,
            });
        }
    }

    /// Lays the nodes out for the window's size, at `scale`.
    fn resized(&mut self, scale: f64) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        self.screen.resize(window.inner_size().into(), scale);
        self.show_all = true;
    }

    /// Draws the frame for now and presents it.
    fn render(&mut self) -> Result<(), Error> {
        let WindowState::Active(window) = &self.window else {
            return Ok(());
        };
        let (width, height) = window.inner_size().into();
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.screen.frame(&mut self.app, Instant::now());
        #[cfg(feature = "a11y")]
        self.access.tell(&mut self.screen.ui, self.screen.window);
        #[cfg(feature = "text-input")]
        self.input_method.follow(window, &self.screen);
        let (app, screen) = (&mut self.app, &self.screen);
        let frame = Frame {
            width,
            height,
            damage: (!self.show_all).then_some(&screen.damage[..]),
        };
        let presented =
            self.presenter.present(&frame, |areas, list| {
                screen.paint(app, areas, list);
                app.background()
            })?;
        #[cfg(feature = "devtools")]
        if presented {
            self.screen.drew(self.presenter.draw_time());
        }
        // One that didn't reach the window leaves its changes to the next.
        self.show_all = !presented;
        self.show_cursor();
        Ok(())
    }

    /// Draws a frame, and sees to the next.
    fn draw(&mut self, event_loop: &ActiveEventLoop) {
        let started = Instant::now();
        match self.render() {
            Ok(()) => self.pace(event_loop, started),
            Err(error) => self.fail(event_loop, error),
        }
    }

    /// Asks for the next frame after one that began at `started`, when
    /// it's due: as soon as the display can show it if something changed
    /// or moves, later if that is when something is due, or not at all.
    ///
    /// Where presenting waits for the display, that paces the frames;
    /// otherwise (on the CPU) they are kept on the display's refresh
    /// phase ([`Cadence`]), rather than drawn when no one can see them.
    fn pace(
        &mut self,
        event_loop: &ActiveEventLoop,
        started: Instant,
    ) {
        let seen = self.seen();
        let WindowState::Active(window) = &self.window else {
            return;
        };
        let due = self.screen.next_frame().filter(|_| seen);
        let Some(due) = due else {
            self.cadence.park();
            return;
        };
        if due > Instant::now() {
            self.cadence.park();
            event_loop.set_control_flow(ControlFlow::WaitUntil(due));
            return;
        }
        if self.presenter.paced_by_display() {
            self.request_redraw();
            return;
        }
        let interval = refresh_interval(window);
        let due = self.cadence.advance(started, interval);
        event_loop.set_control_flow(ControlFlow::WaitUntil(due));
    }

    /// Does what waited for now: draws a frame, or has only the app's time
    /// pass if no one would see it.
    fn due(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.seen() {
            self.request_redraw();
        } else {
            self.pass_time(event_loop);
        }
    }

    /// Has time pass for the app if it is moving in a window that can't be
    /// seen: it may be playing sound. What this changes is drawn once it can
    /// be, as all of the window then is.
    fn pass_time(&mut self, event_loop: &ActiveEventLoop) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        if self.seen() || !self.screen.is_moving() {
            return;
        }
        let now = Instant::now();
        self.screen.frame(&mut self.app, now);
        if self.screen.is_moving() {
            let interval = refresh_interval(window);
            let due = self.cadence.advance(now, interval);
            event_loop.set_control_flow(ControlFlow::WaitUntil(due));
        } else {
            self.cadence.park();
        }
    }

    /// Asks for a frame after something outside one changed the nodes,
    /// as soon as it can be drawn, or waits for when one is due.
    fn changed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.seen() {
            return;
        }
        match self.screen.next_frame() {
            Some(due) if due <= Instant::now() => {
                self.request_redraw()
            }
            Some(due) => {
                event_loop
                    .set_control_flow(ControlFlow::WaitUntil(due));
            }
            None => {}
        }
    }

    /// Sends `event` to the window's nodes, if it is input.
    fn send(&mut self, event: &WindowEvent) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        if let WindowEvent::Focused(focused) = event {
            self.focus(*focused);
            return;
        }
        #[cfg(feature = "text-input")]
        if let WindowEvent::Ime(event) = event {
            if let Some(text) = crate::typing::text_event(event) {
                self.screen.input(&Input::Text(text));
            }
            return;
        }
        let input =
            match self.events.reduce(window.scale_factor(), event) {
                // ui-events drops the phase; it is read from winit's.
                Some(WindowEventTranslation::Pointer(
                    PointerEvent::Scroll(scroll),
                )) if let WindowEvent::MouseWheel {
                    delta,
                    phase,
                    ..
                } = event =>
                {
                    let phase = scroll_phase(*delta, *phase);
                    // AppKit's own phases tell fingers from momentum.
                    #[cfg(target_os = "macos")]
                    let phase = crate::macos::phase(
                        *delta,
                        window.scale_factor(),
                    )
                    .unwrap_or(phase);
                    Input::Scroll(scroll, phase)
                }
                Some(WindowEventTranslation::Pointer(event)) => {
                    Input::Pointer(event)
                }
                Some(WindowEventTranslation::Keyboard(event)) => {
                    Input::Key(event)
                }
                None => return,
            };
        self.screen.input(&input);
        #[cfg(feature = "clipboard")]
        self.clipboard.serve(&mut self.screen);
        self.show_cursor();
    }

    /// The window gained or lost the keyboard.
    fn focus(&mut self, focused: bool) {
        self.screen.input(&Input::WindowFocus(focused));
        self.app.window_focus(&mut self.screen.ui, focused);
    }

    /// Gives the pointer the look the node under it asks for.
    fn show_cursor(&mut self) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        let cursor = self.screen.cursor();
        if cursor == self.cursor {
            return;
        }
        if let Some(icon) = cursor {
            window.set_cursor(icon);
        }
        window.set_cursor_visible(cursor.is_some());
        self.cursor = cursor;
    }
}

impl<A: App> ApplicationHandler<Wake> for Host<A> {
    fn new_events(
        &mut self,
        event_loop: &ActiveEventLoop,
        cause: StartCause,
    ) {
        // The next frame is due; see `pace`.
        if let StartCause::ResumeTimeReached { .. } = cause {
            self.due(event_loop);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.open(event_loop) {
            self.fail(event_loop, error);
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        let WindowState::Active(window) = &self.window else {
            return;
        };
        self.window = WindowState::Suspended(Some(window.clone()));
        self.presenter.suspend();
        // Whatever was held is let go of, as when another window is used.
        self.focus(false);
        self.screen.stop_time();
        self.cadence.park();
    }

    fn user_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        wake: Wake,
    ) {
        match wake {
            Wake::ReducedMotion(reduced) => {
                self.screen.ui.set_reduced_motion(reduced);
                #[cfg(feature = "devtools")]
                self.screen.tools_ui().set_reduced_motion(reduced);
            }
            #[cfg(all(
                unix,
                not(target_os = "macos"),
                feature = "a11y"
            ))]
            Wake::ColorScheme(scheme) => {
                if self.options.color_scheme.is_none() {
                    self.screen.ui.set_color_scheme(scheme);
                }
            }
            #[cfg(windows)]
            Wake::Held => {
                let waited = match event_loop.control_flow() {
                    ControlFlow::WaitUntil(due) => {
                        due <= Instant::now()
                    }
                    _ => self.redraw_asked,
                };
                // At once: a redraw asked for may not come, as with a menu
                // open.
                if waited && self.seen() {
                    self.redraw_asked = false;
                    event_loop.set_control_flow(ControlFlow::Wait);
                    self.draw(event_loop);
                }
                return;
            }
            Wake::App => {
                self.request_redraw();
                return;
            }
            // The frame reads it.
            #[cfg(feature = "hot-reload")]
            Wake::Reloaded => {}
            #[cfg(feature = "a11y")]
            Wake::Access(event) => {
                self.access
                    .hear(&mut self.screen, event.window_event);
                self.show_cursor();
            }
        }
        self.changed(event_loop);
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
        #[cfg(feature = "a11y")]
        if let WindowState::Active(window) = &self.window {
            self.access.follow(window, &event);
        }
        match event {
            WindowEvent::RedrawRequested => {
                if !std::mem::take(&mut self.redraw_asked) {
                    self.show_all = true;
                }
                self.draw(event_loop);
            }
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => {
                if let WindowState::Active(window) = &self.window {
                    self.resized(window.scale_factor());
                }
                // Draw now for smooth resizing; the request also restarts
                // the frames after the window is restored.
                if let Err(error) = self.render() {
                    self.fail(event_loop, error);
                    return;
                }
                self.request_redraw();
                self.pass_time(event_loop);
            }
            WindowEvent::ThemeChanged(theme) => {
                self.prefer(theme);
                self.changed(event_loop);
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor, ..
            } => {
                self.resized(scale_factor);
                self.request_redraw();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if !occluded {
                    self.show_all = true;
                    self.request_redraw();
                }
                self.pass_time(event_loop);
            }
            event => {
                self.send(&event);
                self.changed(event_loop);
            }
        }
    }
}

/// How long the display `window` is on shows each frame.
fn refresh_interval(window: &WinitWindow) -> Duration {
    let refresh = window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .unwrap_or(REFRESH);
    Duration::from_secs_f64(1000.0 / f64::from(refresh.max(1)))
}

/// Where a scroll by `delta` is in a gesture, from winit's `phase`.
///
/// A wheel's notch is one on its own, whatever its phase: winit gives a
/// notch the phase of fingers moving on X11, Wayland and Windows alike,
/// and taken as one, a notch would jump rather than glide (zgui's rule).
fn scroll_phase(
    delta: MouseScrollDelta,
    phase: TouchPhase,
) -> ScrollPhase {
    match (delta, phase) {
        (MouseScrollDelta::LineDelta(..), _) => ScrollPhase::Discrete,
        (_, TouchPhase::Started) => ScrollPhase::Started,
        (_, TouchPhase::Moved) => ScrollPhase::Moved,
        (_, TouchPhase::Ended | TouchPhase::Cancelled) => {
            ScrollPhase::Ended
        }
    }
}

#[cfg(test)]
mod tests {
    use winit::dpi::PhysicalPosition;

    use super::*;

    #[test]
    fn a_notch_is_on_its_own_and_pixels_keep_their_phase() {
        let notch = MouseScrollDelta::LineDelta(0.0, 1.0);
        let pixels = MouseScrollDelta::PixelDelta(
            PhysicalPosition::new(0.0, 4.0),
        );
        assert_eq!(
            scroll_phase(notch, TouchPhase::Moved),
            ScrollPhase::Discrete
        );
        assert_eq!(
            scroll_phase(pixels, TouchPhase::Started),
            ScrollPhase::Started
        );
        assert_eq!(
            scroll_phase(pixels, TouchPhase::Moved),
            ScrollPhase::Moved
        );
        assert_eq!(
            scroll_phase(pixels, TouchPhase::Cancelled),
            ScrollPhase::Ended
        );
    }
}
