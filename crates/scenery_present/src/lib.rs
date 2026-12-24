//! Shows display lists in a window, drawn by any `scenery_render` backend,
//! on the GPU or the CPU: each is a feature (see [`Backend`]).
//!
//! A [`Presenter`] knows nothing of what it draws, nor of the library that
//! opened the window, which only needs `raw-window-handle`'s handles. What
//! owns the event loop [opens](Presenter::open) it on a window and
//! [presents](Presenter::present) a [`Frame`] whenever one is due, painting
//! as much of it as the presenter asks for. `scenery_ui_winit` does, for
//! winit's windows.
//!
//! ```no_run
//! use peniko::Color;
//! use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
//! use scenery_present::{Backend, Error, Frame, Presenter};
//! /// Fills `window`, `size` pixels, with a colour.
//! fn show(
//!     window: impl HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
//!     size: (u32, u32),
//! ) -> Result<(), Error> {
//!     let mut presenter = Presenter::new(Backend::default());
//!     presenter.open(window)?;
//!     let frame = Frame {
//!         width: size.0,
//!         height: size.1,
//!         damage: None,
//!     };
//!     presenter.present(&frame, |_areas, _list| Color::BLACK)?;
//!     Ok(())
//! }
//! ```
#![warn(missing_docs)]

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kurbo::Rect;
use peniko::Color;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use scenery_render::DisplayList;

#[cfg(not(any(
    feature = "wgpu",
    feature = "vello",
    feature = "vello_gpu",
    feature = "vello_cpu"
)))]
compile_error!(
    "scenery_present needs a backend: enable `wgpu`, `vello`, \
     `vello_gpu` or `vello_cpu`"
);

#[cfg(feature = "vello_cpu")]
mod cpu;
#[cfg(gpu)]
mod device;
mod error;
#[cfg(gpu)]
mod gpu;
mod timing;

#[cfg(gpu)]
pub use device::PIPELINE_CACHE_VARIABLE;
pub use error::Error;
pub use timing::STARTUP_TIMING_VARIABLE;

use timing::StartupTiming;

/// Which `scenery_render` backend draws the frames. Each is there when
/// its feature of the same name is, so a build holds only the backends it
/// enables: one built with `vello_cpu` alone has no GPU code at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Simple shapes with `scenery_render_wgpu`'s instanced pipeline,
    /// everything else with `vello_gpu`.
    #[cfg(feature = "wgpu")]
    Wgpu,
    /// Everything with classic Vello, in compute shaders.
    #[cfg(feature = "vello")]
    Vello,
    /// Everything with `vello_gpu`.
    #[cfg(feature = "vello_gpu")]
    VelloGpu,
    /// Everything on the CPU with `vello_cpu`, shown through softbuffer:
    /// no GPU needed.
    #[cfg(feature = "vello_cpu")]
    VelloCpu,
}

impl Default for Backend {
    /// The first built of `Wgpu`, `VelloGpu`, `Vello` and `VelloCpu`:
    /// the one built, when there's one. Several can be built when crates
    /// in one build enable different ones.
    fn default() -> Self {
        #[cfg(feature = "wgpu")]
        return Self::Wgpu;
        #[cfg(all(not(feature = "wgpu"), feature = "vello_gpu"))]
        return Self::VelloGpu;
        #[cfg(all(
            not(feature = "wgpu"),
            not(feature = "vello_gpu"),
            feature = "vello"
        ))]
        return Self::Vello;
        #[cfg(not(gpu))]
        return Self::VelloCpu;
    }
}

/// One frame to present.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// The window's width in physical pixels.
    pub width: u32,
    /// Its height in physical pixels.
    pub height: u32,
    /// What changed since the last frame, in physical pixels; `None` if
    /// the window may hold something else now. On the CPU, only this is
    /// painted, where the window's buffer allows, and copied to the
    /// window; GPU backends draw the whole frame.
    pub damage: Option<&'a [Rect]>,
}

/// Paints a frame: see [`Presenter::present`].
type Paint<'a> =
    dyn FnMut(Option<&[Rect]>, &mut DisplayList) -> Color + 'a;

/// Draws frames into a window, with the backend it was made for.
pub struct Presenter {
    kind: Kind,
    /// What the last frame painted, kept for its memory.
    list: DisplayList,
    /// The startup report, until the first frame is shown.
    startup: Option<StartupTiming>,
}

/// A window of any kind, which a surface can be made on.
trait Handles: HasWindowHandle + HasDisplayHandle + Send + Sync {}

impl<W: HasWindowHandle + HasDisplayHandle + Send + Sync> Handles
    for W
{
}

/// An `enum` rather than a trait: the choice is made once, and matched
/// once per frame.
enum Kind {
    // Both boxed: each holds kilobytes of renderer state, and is made once.
    #[cfg(gpu)]
    Gpu(Box<gpu::GpuPresenter>),
    #[cfg(feature = "vello_cpu")]
    Cpu(Box<cpu::CpuPresenter>),
}

impl Presenter {
    /// A presenter for `backend`, with no window yet. One for the GPU
    /// makes its instance now, and opens a device with the window; one for
    /// the CPU never touches a GPU.
    #[must_use]
    pub fn new(backend: Backend) -> Self {
        #[cfg_attr(
            not(gpu),
            expect(unused_mut, reason = "marks its own")
        )]
        let mut startup = StartupTiming::from_env();
        #[cfg(gpu)]
        let mut on_gpu = |drawer| {
            let presenter = gpu::GpuPresenter::new(drawer);
            if let Some(startup) = &mut startup {
                startup.mark("instance");
            }
            Kind::Gpu(Box::new(presenter))
        };
        let kind = match backend {
            #[cfg(feature = "wgpu")]
            Backend::Wgpu => on_gpu(gpu::Drawer::Wgpu),
            #[cfg(feature = "vello")]
            Backend::Vello => on_gpu(gpu::Drawer::Vello),
            #[cfg(feature = "vello_gpu")]
            Backend::VelloGpu => on_gpu(gpu::Drawer::VelloGpu),
            #[cfg(feature = "vello_cpu")]
            Backend::VelloCpu => {
                Kind::Cpu(Box::new(cpu::CpuPresenter::new()))
            }
        };
        Self {
            kind,
            list: DisplayList::new(),
            startup,
        }
    }

    /// Starts drawing to `window`, which is kept open for as long as it
    /// is drawn to.
    ///
    /// # Errors
    ///
    /// If it can't be drawn to: see [`Error`].
    pub fn open(
        &mut self,
        window: impl HasWindowHandle
        + HasDisplayHandle
        + Send
        + Sync
        + 'static,
    ) -> Result<(), Error> {
        let startup = &mut self.startup;
        if let Some(startup) = startup {
            startup.mark("window");
        }
        let window: Arc<dyn Handles> = Arc::new(window);
        match &mut self.kind {
            #[cfg(gpu)]
            Kind::Gpu(presenter) => presenter.open(window, startup),
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(presenter) => presenter.open(window, startup),
        }
    }

    /// Lets go of the window, keeping the renderers for when the next is
    /// [opened](Self::open).
    pub fn suspend(&mut self) {
        match &mut self.kind {
            #[cfg(gpu)]
            Kind::Gpu(presenter) => presenter.suspend(),
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(presenter) => presenter.suspend(),
        }
    }

    /// Whether presenting waits for the display (vsync), so that drawing
    /// one frame after another keeps time with it. Otherwise whoever
    /// draws them has to wait.
    #[must_use]
    pub fn paced_by_display(&self) -> bool {
        match &self.kind {
            #[cfg(gpu)]
            Kind::Gpu(_) => true,
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(_) => false,
        }
    }

    /// How long drawing the last frame that was presented kept the CPU, from
    /// painting it into the list on. On the CPU that is all of drawing it;
    /// on the GPU it is readying and submitting it, not what the GPU then
    /// does. Waiting for the display and presenting aren't in it.
    #[must_use]
    pub fn draw_time(&self) -> Duration {
        match &self.kind {
            #[cfg(gpu)]
            Kind::Gpu(presenter) => presenter.draw_time,
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(presenter) => presenter.draw_time,
        }
    }

    /// Draws `frame` and presents it. Returns whether it reached the
    /// window: not without one, while it has no area, or when the system
    /// can't show it now. What it changed is then for the next to show.
    ///
    /// `paint` puts the frame into the list it's given, in physical
    /// pixels, and returns the colour under everything, which should be
    /// opaque. It is told which areas are drawn, in whole pixels, and may
    /// leave out what isn't in them; `None` is all of it. They are the
    /// frame's damage, or more where the window's pixels are older than
    /// the last frame. It isn't called for a frame that can't be shown,
    /// and again, for everything, if the colour turns out to have changed.
    ///
    /// # Errors
    ///
    /// If it can't be drawn, or is too large: see [`Error`].
    pub fn present(
        &mut self,
        frame: &Frame<'_>,
        mut paint: impl FnMut(Option<&[Rect]>, &mut DisplayList) -> Color,
    ) -> Result<bool, Error> {
        if frame.width == 0 || frame.height == 0 {
            return Ok(false);
        }
        let list = &mut self.list;
        let presented = match &mut self.kind {
            #[cfg(gpu)]
            Kind::Gpu(presenter) => {
                let startup = &mut self.startup;
                presenter.present(frame, list, &mut paint, startup)?
            }
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(presenter) => {
                presenter.present(frame, list, &mut paint)?
            }
        };
        if presented && let Some(startup) = self.startup.take() {
            startup.finish();
        }
        Ok(presented)
    }
}

impl fmt::Debug for Presenter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match &self.kind {
            #[cfg(gpu)]
            Kind::Gpu(_) => "Gpu",
            #[cfg(feature = "vello_cpu")]
            Kind::Cpu(_) => "Cpu",
        };
        f.debug_struct("Presenter")
            .field("kind", &kind)
            .finish_non_exhaustive()
    }
}
