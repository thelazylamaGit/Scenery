//! Opens a window on a [`scenery_ui`] interface, with winit and any
//! `scenery_render` backend, on the GPU or the CPU: each is a feature
//! (see [`Backend`]).
//!
//! [`Window::run`] shows a component, for an application that is all
//! nodes and signals:
//!
//! ```no_run
//! use scenery_ui::{IntoNode, NodeBuilder, ParentBuilder, RwSignal, div};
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
//! focus reach the nodes; dragged files don't yet.
//!
//! Ctrl and `+`, `-` or the wheel zoom the window, and Ctrl and `0` puts it
//! back, as in a browser; Cmd on macOS. An application can too, with
//! [`Ui::set_zoom`](scenery_ui::Ui::set_zoom), and
//! [`Window::user_zoom`] leaves it to that alone.
//!
//! With the `text-input` feature, on by default, there are fields to type
//! into, by input methods too, and text can be selected. With the
//! `clipboard` feature, also on by default, it can be copied and pasted.
//!
//! Stylesheets' `prefers-reduced-motion` and `prefers-color-scheme` follow
//! the system's settings on Windows and macOS, and with the `a11y` feature
//! on Linux. [`Window::color_scheme`] has a window keep to light or dark.
//!
//! With the `system-fonts` feature, on by default, text is set in the
//! system's font unless `font-family` says otherwise, and the system's
//! others draw the letters and emoji a font lacks. A font of the
//! application's own is added with [`Window::font`], or with
//! `scenery_ui::scenery_text::fonts::register` to share it with scenes;
//! without the feature, one is needed.
//!
//! With the `a11y` feature, on by default, screen readers and other
//! assistive technology are told what is in the window, and can use it.
//!
//! With the `hot-reload` feature, for development, the CSS files of the
//! window's stylesheets are read again as they change.
//!
//! With the `devtools` feature, also for development, F12 (or
//! Ctrl+Shift+I) opens developer tools at the window's right or bottom, as
//! browsers have them: the tree of nodes, each one's boxes and properties,
//! which can be changed there, and what each frame did. Ctrl+Shift+C picks
//! the node under the pointer. Cmd does as Ctrl.
#![warn(missing_docs)]

#[cfg(feature = "a11y")]
mod access;
mod app;
mod cadence;
mod error;
mod host;
#[cfg(target_os = "macos")]
mod macos;
mod preferences;
mod screen;
#[cfg(feature = "devtools")]
mod tools;
#[cfg(feature = "text-input")]
mod typing;
#[cfg(windows)]
mod windows;

use kurbo::Size;
use scenery_ui::IntoNode;
use scenery_ui::style::{ColorScheme, Stylesheet};
use winit::event_loop::EventLoop;

pub use app::{App, Next};
pub use error::Error;
pub use scenery_present::Backend;

use app::Component;
use host::{Host, Wake};

/// A window to open.
#[derive(Debug, Clone)]
pub struct Window {
    title: String,
    size: Size,
    min_size: Size,
    backend: Backend,
    color_scheme: Option<ColorScheme>,
    user_zoom: bool,
    sheets: Vec<&'static Stylesheet>,
    fonts: Vec<&'static [u8]>,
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
            min_size: Size::ZERO,
            backend: Backend::default(),
            color_scheme: None,
            user_zoom: true,
            sheets: Vec::new(),
            fonts: Vec::new(),
        }
    }

    /// Keep the content at least `(width, height)` logical pixels big as
    /// the window is resized, and as it opens. It can be resized to nothing
    /// otherwise, as a size of 0 allows in that direction.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite, or is negative.
    #[must_use]
    pub fn min_size(mut self, size: impl Into<(f64, f64)>) -> Self {
        let (width, height) = size.into();
        assert!(
            width.is_finite() && width >= 0.0,
            "minimum window width must be finite and not negative, \
             got {width}"
        );
        assert!(
            height.is_finite() && height >= 0.0,
            "minimum window height must be finite and not negative, \
             got {height}"
        );
        self.min_size = Size::new(width, height);
        self
    }

    /// Draw with `backend` (see [`Backend::default`]).
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Keep to `scheme`, whatever the user prefers: in the window's title
    /// bar, and as what `prefers-color-scheme` says to stylesheets. Both
    /// follow the system otherwise.
    #[must_use]
    pub fn color_scheme(mut self, scheme: ColorScheme) -> Self {
        self.color_scheme = Some(scheme);
        self
    }

    /// Whether Ctrl (Cmd on macOS) with `+`, `-`, `0` or the wheel zooms the
    /// window, as it does unless told otherwise: see
    /// [`Ui::set_user_zoom`](scenery_ui::Ui::set_user_zoom).
    #[must_use]
    pub fn user_zoom(mut self, zooms: bool) -> Self {
        self.user_zoom = zooms;
        self
    }

    /// Apply the rules of `sheet` that name no class, such as a theme's
    /// variables on `:root`, or how every `h1` looks:
    /// see [`Ui::add_stylesheet`](scenery_ui::Ui::add_stylesheet).
    #[must_use]
    pub fn stylesheet(mut self, sheet: &'static Stylesheet) -> Self {
        self.sheets.push(sheet);
        self
    }

    /// Bundle the font file `bytes` for this window, as CSS's `@font-face`
    /// does. Name its family in `font-family` to use it. A font that
    /// scenes use too is registered for the whole application instead,
    /// with [`fonts::register`](scenery_ui::scenery_text::fonts::register),
    /// which windows have as well.
    ///
    /// ```no_run
    /// # use scenery_ui::{ParentBuilder, div};
    /// use scenery_ui::scenery_text::FIRA_SANS_REGULAR;
    /// use scenery_ui::style::Styled;
    /// use scenery_ui_winit::Window;
    ///
    /// // Or `include_bytes!` of a font of your own.
    /// Window::new("Hello", (320.0, 200.0))
    ///     .font(FIRA_SANS_REGULAR)
    ///     .run(|| {
    ///         div().font_family("Fira Sans, system-ui").child("Hello")
    ///     })?;
    /// # Ok::<(), scenery_ui_winit::Error>(())
    /// ```
    ///
    /// # Panics
    ///
    /// When the window opens, if the file holds no readable fonts.
    #[must_use]
    pub fn font(mut self, bytes: &'static [u8]) -> Self {
        self.fonts.push(bytes);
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
        let event_loop =
            EventLoop::<Wake>::with_user_event().build()?;
        let mut host =
            Host::new(self, app, event_loop.create_proxy());
        #[cfg(feature = "a11y")]
        host.accessible();
        #[cfg(feature = "hot-reload")]
        host.hot_reload();
        event_loop.run_app(&mut host)?;
        host.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_size_may_bound_one_direction() {
        let window =
            Window::new("", (320.0, 200.0)).min_size((0.0, 120.0));
        assert_eq!(window.min_size, Size::new(0.0, 120.0));
    }

    #[test]
    #[should_panic(expected = "got -1")]
    fn min_size_is_not_negative() {
        let _ = Window::new("", (320.0, 200.0)).min_size((-1.0, 0.0));
    }
}
