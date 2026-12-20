//! [`Error`]: why frames can't be shown.

use std::error::Error as StdError;
use std::fmt;

/// Why a window can't be drawn to.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The window's GPU surface couldn't be created.
    #[cfg(gpu)]
    Surface(wgpu::CreateSurfaceError),
    /// No GPU adapter could draw to the window, or none could open a
    /// device.
    #[cfg(gpu)]
    NoDevice,
    /// The window's surface offers neither `Rgba8Unorm` nor `Bgra8Unorm`,
    /// the formats frames are copied to it in.
    #[cfg(gpu)]
    SurfaceFormat,
    /// The window is wider or taller than the renderer can draw, in
    /// physical pixels.
    FrameTooLarge(u32, u32),
    /// Classic Vello couldn't create its renderer or draw a frame.
    #[cfg(feature = "vello")]
    Vello(vello::Error),
    /// The wgpu backend couldn't draw a frame.
    #[cfg(feature = "wgpu")]
    Render(scenery_render_wgpu::Error),
    /// `vello_gpu` couldn't draw a frame.
    #[cfg(feature = "vello_gpu")]
    VelloGpu(scenery_render_vello_gpu::RenderError),
    /// The window's pixel buffer, for frames drawn on the CPU, couldn't
    /// be made, resized or shown.
    #[cfg(feature = "vello_cpu")]
    CpuSurface(softbuffer::SoftBufferError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(gpu)]
            Self::Surface(_) => {
                f.write_str("could not create the window's GPU surface")
            }
            #[cfg(gpu)]
            Self::NoDevice => {
                f.write_str("no GPU adapter can draw to the window")
            }
            #[cfg(gpu)]
            Self::SurfaceFormat => f.write_str(
                "the window's surface offers no RGBA8 or BGRA8 format",
            ),
            Self::FrameTooLarge(width, height) => write!(
                f,
                "the window, {width}x{height} pixels, is too large to draw"
            ),
            #[cfg(feature = "vello")]
            Self::Vello(_) => f.write_str("vello failed"),
            #[cfg(feature = "wgpu")]
            Self::Render(_) => f.write_str("could not draw a frame"),
            #[cfg(feature = "vello_gpu")]
            Self::VelloGpu(_) => f.write_str("vello_gpu failed"),
            #[cfg(feature = "vello_cpu")]
            Self::CpuSurface(_) => {
                f.write_str("could not show the frame in the window")
            }
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            #[cfg(gpu)]
            Self::Surface(error) => Some(error),
            #[cfg(gpu)]
            Self::NoDevice | Self::SurfaceFormat => None,
            Self::FrameTooLarge(..) => None,
            #[cfg(feature = "vello")]
            Self::Vello(error) => Some(error),
            #[cfg(feature = "wgpu")]
            Self::Render(error) => Some(error),
            #[cfg(feature = "vello_gpu")]
            Self::VelloGpu(error) => Some(error),
            #[cfg(feature = "vello_cpu")]
            Self::CpuSurface(error) => Some(error),
        }
    }
}

#[cfg(gpu)]
impl From<wgpu::CreateSurfaceError> for Error {
    fn from(error: wgpu::CreateSurfaceError) -> Self {
        Self::Surface(error)
    }
}
#[cfg(feature = "vello_cpu")]
impl From<softbuffer::SoftBufferError> for Error {
    fn from(error: softbuffer::SoftBufferError) -> Self {
        Self::CpuSurface(error)
    }
}
#[cfg(feature = "vello")]
impl From<vello::Error> for Error {
    fn from(error: vello::Error) -> Self {
        Self::Vello(error)
    }
}
#[cfg(feature = "wgpu")]
impl From<scenery_render_wgpu::Error> for Error {
    fn from(error: scenery_render_wgpu::Error) -> Self {
        Self::Render(error)
    }
}
#[cfg(feature = "vello_gpu")]
impl From<scenery_render_vello_gpu::RenderError> for Error {
    fn from(error: scenery_render_vello_gpu::RenderError) -> Self {
        Self::VelloGpu(error)
    }
}
