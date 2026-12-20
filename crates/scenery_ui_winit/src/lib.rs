//! Opens a window on a [`scenery_ui`] interface, with winit and any
//! `scenery_render` backend, on the GPU or the CPU: each is a feature
//! (see [`Backend`]).
//!
//! [`Window::run`] shows a component, for an application that is all
//! nodes and signals:
//!
//! ```no_run
//! use scenery_ui::{IntoNode, RwSignal, div};
//! use scenery_ui_winit::Window;
//!
//! fn counter() -> impl IntoNode {
//!     let count = RwSignal::new(0);
//!     div()
//!         .child(move || format!("Clicked {} times", count.get()))
//!         .on_click(move |_| count.update(|n| *n += 1))
//! }
//!
//! Window::new("Counter", (320.0, 200.0)).run(counter)?;
//! # Ok::<(), scenery_ui_winit::Error>(())
//! ```
//!
//! [`Window::run_app`] shows an [`App`], which also has time pass and
//! paints [surfaces](scenery_ui::surface), such as a movie's.
//!
//! The host draws a frame only when something changed, or while the app
//! asks for one after another. It opens one window. Pointers, keys and
//! focus reach the nodes; text from input methods and dragged files don't
//! yet.
//!
//! With the `hot-reload` feature, for development, the CSS files of the
//! window's stylesheets are read again as they change.
#![warn(missing_docs)]

mod app;
mod error;
mod host;
mod screen;

use kurbo::Size;
use scenery_ui::IntoNode;
use scenery_ui::style::Stylesheet;
use winit::event_loop::EventLoop;

pub use app::{App, Next};
pub use error::Error;
pub use scenery_present::Backend;

use app::Component;
use host::Host;

/// A window to open.
#[derive(Debug, Clone)]
pub struct Window {
    title: String,
    size: Size,
    backend: Backend,
    sheets: Vec<&'static Stylesheet>,
}

impl Window {
    /// A window titled `title`, whose content starts `(width, height)`
    /// logical pixels big.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite and positive.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        size: impl Into<(f64, f64)>,
    ) -> Self {
        let (width, height) = size.into();
        assert!(
            width.is_finite() && width > 0.0,
            "window width must be finite and positive, got {width}"
        );
        assert!(
            height.is_finite() && height > 0.0,
            "window height must be finite and positive, got {height}"
        );
        Self {
            title: title.into(),
            size: Size::new(width, height),
            backend: Backend::default(),
            sheets: Vec::new(),
        }
    }

    /// Draw with `backend` (see [`Backend::default`]).
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Apply the `:root` rules of `sheet`, such as a theme's variables:
    /// see [`Ui::add_stylesheet`](scenery_ui::Ui::add_stylesheet).
    #[must_use]
    pub fn stylesheet(mut self, sheet: &'static Stylesheet) -> Self {
        self.sheets.push(sheet);
        self
    }

    /// Opens the window on the nodes `view` makes, over white, until it is
    /// closed. `view` is a component, called once: see
    /// [`Ui::mount_view`](scenery_ui::Ui::mount_view).
    ///
    /// # Errors
    ///
    /// If the event loop, window or renderer can't be created, or a frame
    /// can't be drawn.
    pub fn run<N: IntoNode>(
        self,
        view: impl FnOnce() -> N,
    ) -> Result<(), Error> {
        self.run_app(Component::new(view))
    }

    /// Opens the window on `app`, until it is closed.
    ///
    /// # Errors
    ///
    /// As [`run`](Self::run).
    pub fn run_app(self, app: impl App) -> Result<(), Error> {
        let event_loop = EventLoop::new()?;
        let mut host = Host::new(self, app);
        #[cfg(feature = "hot-reload")]
        host.hot_reload(event_loop.create_proxy());
        event_loop.run_app(&mut host)?;
        host.finish()
    }
}
