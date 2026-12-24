//! [`Access`]: the window's side of screen readers and other assistive
//! technology.

use accesskit_winit::{Adapter, Event, WindowEvent as Asked};
use scenery_ui::{Input, Ui, WindowId};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

use crate::host::Wake;
use crate::screen::Screen;

impl From<Event> for Wake {
    fn from(event: Event) -> Self {
        Self::Access(event)
    }
}

/// Tells the platform what is in the window, once something listens.
#[derive(Default)]
pub(crate) struct Access {
    wake: Option<EventLoopProxy<Wake>>,
    adapter: Option<Adapter>,
}

impl Access {
    /// Has what is asked for sent through `wake`, and calls `window` by
    /// its `title`.
    pub(crate) fn start(
        &mut self,
        wake: EventLoopProxy<Wake>,
        ui: &mut Ui,
        window: WindowId,
        title: &str,
    ) {
        self.wake = Some(wake);
        ui.set_access(ui.content(window), |a| a.label(title));
    }

    /// Connects to a window just made, which isn't visible yet: some
    /// platforms look for it as the window is shown.
    pub(crate) fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: &Window,
    ) {
        self.adapter = self.wake.clone().map(|wake| {
            Adapter::with_event_loop_proxy(event_loop, window, wake)
        });
    }

    /// Notes an event of the window's: some platforms are told where it
    /// is and whether it has the keyboard.
    pub(crate) fn follow(
        &mut self,
        window: &Window,
        event: &WindowEvent,
    ) {
        if let Some(adapter) = &mut self.adapter {
            adapter.process_event(window, event);
        }
    }

    /// Does what was asked for. The caller draws a frame if `screen` then
    /// needs one.
    pub(crate) fn hear(&mut self, screen: &mut Screen, asked: Asked) {
        let Screen { ui, window, .. } = screen;
        match asked {
            Asked::InitialTreeRequested => {
                ui.set_accessible(*window, true);
            }
            Asked::ActionRequested(request) => {
                screen.input(&Input::Access(request));
            }
            Asked::AccessibilityDeactivated => {
                ui.set_accessible(*window, false);
            }
        }
    }

    /// Passes on what the last frame changed.
    pub(crate) fn tell(&mut self, ui: &mut Ui, window: WindowId) {
        let Some(adapter) = &mut self.adapter else {
            return;
        };
        let mut update = ui.take_access_update(window);
        if update.is_none() {
            return;
        }
        adapter.update_if_active(|| {
            update.take().expect("called at most once")
        });
        // Nothing listens any more. It asks for all of it if it is back.
        if update.is_some() {
            ui.set_accessible(window, false);
        }
    }
}
