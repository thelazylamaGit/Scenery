//! Getting a frame's display lists onto the window. Free of movie and
//! playback types: this is the part a shared windowing crate would take.

use std::sync::Arc;

use peniko::Color;
use scenery_render::DisplayList;
use winit::window::Window as WinitWindow;

use crate::timing::StartupTiming;
use crate::{Backend, Error};

#[cfg(feature = "vello_cpu")]
mod cpu;
#[cfg(gpu)]
mod gpu;

/// One frame to present, `width` × `height` physical pixels.
pub(crate) struct PresentFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub background: Color,
    /// The frame's content.
    pub list: &'a DisplayList,
    /// Drawn over `list`: the playback controls.
    pub overlay: &'a DisplayList,
    /// What changed since the last frame, in physical pixels; `None` if
    /// the window may hold something else now. Only the CPU presenter
    /// reads it: the GPU ones draw and show whole frames.
    #[cfg(feature = "vello_cpu")]
    pub damage: Option<&'a [kurbo::Rect]>,
}

/// Draws frames into a window with the backend chosen when the app is
/// made: on the GPU, or on the CPU with no GPU at all. An `enum` rather
/// than a trait: the choice is made once, and matched once per frame.
pub(crate) enum Presenter {
    // Both boxed: each holds kilobytes of renderer state, and is made once.
    #[cfg(gpu)]
    Gpu(Box<gpu::GpuPresenter>),
    #[cfg(feature = "vello_cpu")]
    Cpu(Box<cpu::CpuPresenter>),
}

impl Presenter {
    /// A presenter for `backend`. A GPU one makes its instance now and
    /// opens a device with the window; a CPU one touches no GPU.
    pub(crate) fn new(
        backend: Backend,
        startup: Option<&mut StartupTiming>,
    ) -> Self {
        #[cfg(gpu)]
        {
            let drawer = match backend {
                #[cfg(feature = "vello_cpu")]
                Backend::VelloCpu => {
                    return Self::Cpu(Box::new(
                        cpu::CpuPresenter::new(),
                    ));
                }
                #[cfg(feature = "wgpu")]
                Backend::Wgpu => gpu::Drawer::Wgpu,
                #[cfg(feature = "vello_gpu")]
                Backend::VelloGpu => gpu::Drawer::VelloGpu,
                #[cfg(feature = "vello")]
                Backend::Vello => gpu::Drawer::Vello,
            };
            let presenter = gpu::GpuPresenter::new(drawer);
            if let Some(startup) = startup {
                startup.mark("instance");
            }
            Self::Gpu(Box::new(presenter))
        }
        #[cfg(not(gpu))]
        {
            let _ = startup;
            let Backend::VelloCpu = backend;
            Self::Cpu(Box::new(cpu::CpuPresenter::new()))
        }
    }

    /// Connects to `window`.
    pub(crate) fn open(
        &mut self,
        window: Arc<WinitWindow>,
        startup: Option<&mut StartupTiming>,
    ) -> Result<(), Error> {
        match self {
            #[cfg(gpu)]
            Self::Gpu(presenter) => presenter.open(window, startup),
            #[cfg(feature = "vello_cpu")]
            Self::Cpu(presenter) => presenter.open(window, startup),
        }
    }

    /// Lets go of the window's surface, keeping the renderers.
    pub(crate) fn suspend(&mut self) {
        match self {
            #[cfg(gpu)]
            Self::Gpu(presenter) => presenter.suspend(),
            #[cfg(feature = "vello_cpu")]
            Self::Cpu(presenter) => presenter.suspend(),
        }
    }

    /// Whether presenting waits for the display (vsync), which then paces
    /// the frame loop. Otherwise the app paces it.
    pub(crate) fn paced_by_display(&self) -> bool {
        match self {
            #[cfg(gpu)]
            Self::Gpu(_) => true,
            #[cfg(feature = "vello_cpu")]
            Self::Cpu(_) => false,
        }
    }

    /// Draws `frame` and presents it. Returns whether a frame reached the
    /// window: not without a surface, or when the surface had to be
    /// remade first.
    pub(crate) fn present(
        &mut self,
        frame: &PresentFrame<'_>,
        startup: Option<&mut StartupTiming>,
    ) -> Result<bool, Error> {
        match self {
            #[cfg(gpu)]
            Self::Gpu(presenter) => presenter.present(frame, startup),
            #[cfg(feature = "vello_cpu")]
            Self::Cpu(presenter) => presenter.present(frame, startup),
        }
    }
}
