//! [`App`]: what a window shows when it is more than a component.

use std::task::Waker;
use std::time::Duration;

use peniko::Color;
use scenery_render::Sink;
use scenery_ui::{IntoNode, SurfaceSlot, Ui, WindowId};

/// What a window shows and how it keeps time, for
/// [`Window::run_app`](crate::Window::run_app). Only
/// [`build`](Self::build) is needed.
///
/// Its nodes' handlers and signals do the rest, as in a component. It
/// knows nothing of winit, so a host for another platform could run it.
pub trait App {
    /// Gives the app what has its window draw a [`frame`](Self::frame), from
    /// any thread: for when something outside the window changed what it
    /// shows. Called once, before anything else.
    ///
    /// A window that can't be seen draws once it can be.
    fn set_waker(&mut self, waker: Waker) {
        let _ = waker;
    }

    /// Makes the nodes in `window`, once, before it opens.
    fn build(&mut self, ui: &mut Ui, window: WindowId);

    /// Readies the nodes for a frame about to be drawn. `elapsed` has
    /// passed since the last one if that asked for [this](Next::Frame),
    /// and no time otherwise. Returns what the next one waits for.
    ///
    /// While the window can't be seen, minimised say, an app that asks for
    /// this frame after frame still has it called, for its time and sound to
    /// go on. Nothing is painted.
    ///
    /// Mark what changed, a [surface](scenery_ui::surface) included, for
    /// it to be drawn again: [`Ui::mark_dirty`].
    fn frame(&mut self, ui: &mut Ui, elapsed: Duration) -> Next {
        let _ = (ui, elapsed);
        Next::Change
    }

    /// Paints the surface node at `slot` into `sink`, as if its box were
    /// the whole target, in physical pixels. Called only when the surface
    /// is in what is drawn of a frame, so mark it changed for it to be;
    /// more than once if the [background](Self::background) changes.
    fn paint(&mut self, slot: SurfaceSlot, sink: &mut impl Sink) {
        let _ = (slot, sink);
    }

    /// The colour under everything, which should be opaque: white, by
    /// default. Read after each frame is painted.
    fn background(&self) -> Color {
        Color::WHITE
    }

    /// The window gained the keyboard, or lost it, also when the system
    /// suspends the app. Nodes losing focus with it have been told.
    fn window_focus(&mut self, ui: &mut Ui, focused: bool) {
        let _ = (ui, focused);
    }
}

/// What a window's next frame waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing but the display: something is moving.
    Frame,
    /// A change to what the window shows.
    Change,
}

/// A component as an [`App`].
pub(crate) struct Component<F> {
    /// Taken when it is built.
    view: Option<F>,
}

impl<F> Component<F> {
    pub(crate) fn new(view: F) -> Self {
        Self { view: Some(view) }
    }
}

impl<N: IntoNode, F: FnOnce() -> N> App for Component<F> {
    fn build(&mut self, ui: &mut Ui, window: WindowId) {
        let view = self.view.take().expect("apps are built once");
        ui.mount_view(ui.content(window), view)
            .expect("a window's root holds children");
    }
}
