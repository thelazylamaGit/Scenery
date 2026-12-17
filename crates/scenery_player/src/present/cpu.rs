//! Presenting on the CPU, with no GPU at all: frames are drawn with
//! `vello_cpu` and handed to the window through softbuffer.

use std::num::NonZeroU32;
use std::sync::Arc;

use scenery_render_vello_cpu::Renderer;
use winit::window::Window as WinitWindow;

use super::PresentFrame;
use crate::Error;
use crate::timing::StartupTiming;

/// The window's pixel buffer.
type Surface =
    softbuffer::Surface<Arc<WinitWindow>, Arc<WinitWindow>>;

/// Draws frames on the CPU into a window's pixel buffer.
pub(crate) struct CpuPresenter {
    /// The window's buffer, while there's a window to draw to.
    surface: Option<Surface>,
    /// The size `surface` was last given, in physical pixels; zero until
    /// the first frame.
    size: (u32, u32),
    /// Made on the first frame, and kept for its buffers and glyph caches.
    renderer: Option<Renderer>,
}

impl CpuPresenter {
    /// A presenter with no window yet.
    pub(crate) fn new() -> Self {
        Self {
            surface: None,
            size: (0, 0),
            renderer: None,
        }
    }

    /// Makes `window`'s pixel buffer.
    pub(crate) fn open(
        &mut self,
        window: Arc<WinitWindow>,
        startup: Option<&mut StartupTiming>,
    ) -> Result<(), Error> {
        let context = softbuffer::Context::new(window.clone())?;
        self.surface = Some(Surface::new(&context, window)?);
        self.size = (0, 0);
        if let Some(startup) = startup {
            startup.mark("surface");
            startup.device("vello_cpu, no GPU".to_owned());
        }
        Ok(())
    }

    /// Lets go of the window's buffer; the renderer is kept.
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// Draws `frame` and presents it. Returns whether a frame reached the
    /// window: not without a buffer, or while the window has no area.
    pub(crate) fn present(
        &mut self,
        frame: &PresentFrame<'_>,
        _startup: Option<&mut StartupTiming>,
    ) -> Result<bool, Error> {
        let Some(surface) = &mut self.surface else {
            return Ok(false);
        };
        let (Some(width), Some(height)) = (
            NonZeroU32::new(frame.width),
            NonZeroU32::new(frame.height),
        ) else {
            return Ok(false);
        };
        let pixels = |size: u32| {
            u16::try_from(size).map_err(|_| {
                Error::FrameTooLarge(frame.width, frame.height)
            })
        };
        let (w, h) = (pixels(frame.width)?, pixels(frame.height)?);
        if self.size != (frame.width, frame.height) {
            surface.resize(width, height)?;
            self.size = (frame.width, frame.height);
        }

        let renderer =
            self.renderer.get_or_insert_with(|| Renderer::new(w, h));
        if (renderer.width(), renderer.height()) == (w, h) {
            renderer.reset();
        } else {
            renderer.resize(w, h);
        }
        frame.list.replay(renderer);
        frame.overlay.replay(renderer);

        // Drawn straight into the window's buffer, then reordered there:
        // no second frame-sized buffer, and one pass over the pixels.
        let mut buffer = surface.buffer_mut()?;
        renderer.render(
            frame.background,
            bytemuck::cast_slice_mut(&mut buffer),
        );
        for pixel in buffer.iter_mut() {
            *pixel = to_window_pixel(*pixel);
        }
        buffer.present()?;
        Ok(true)
    }
}

/// A pixel as `vello_cpu` writes it, premultiplied RGBA8 in memory order,
/// as softbuffer wants it: `0x00RRGGBB`. The background is opaque, so the
/// alpha is dropped; a translucent one shows as if over black.
fn to_window_pixel(rgba: u32) -> u32 {
    let [r, g, b, _] = rgba.to_le_bytes();
    u32::from_le_bytes([b, g, r, 0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_pixels_are_0rgb() {
        let rgba = u32::from_le_bytes([0x12, 0x34, 0x56, 0xff]);
        assert_eq!(to_window_pixel(rgba), 0x0012_3456);
    }
}
