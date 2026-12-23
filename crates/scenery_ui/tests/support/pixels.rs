//! Frames as pixels, drawn by `vello_cpu`: to compare one with what it
//! should be, or to look at a motion as a strip of them.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::Duration;

use peniko::Color;
use scenery_render_vello_cpu::Renderer;
use scenery_ui::harness::Harness;

/// Pixels on white, row by row.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

/// What `h`'s window shows, as its last frame left it. Its size and
/// scale factor are the viewport's.
pub fn draw(h: &Harness) -> Image {
    let (size, scale) = h.ui().viewport(h.window());
    let width = (size.width * scale).ceil() as u16;
    let height = (size.height * scale).ceil() as u16;
    let mut renderer = Renderer::new(width, height);
    h.ui().paint(h.window(), &mut renderer, |_, _| {});
    let (width, height) = (width.into(), height.into());
    let mut rgba = vec![[0; 4]; width * height];
    renderer.render(Color::WHITE, rgba.as_flattened_mut());
    Image {
        width,
        height,
        rgba,
    }
}

/// `count` frames of `h` side by side, `apart` from each other: the one
/// it is at, then those after it.
#[allow(dead_code, reason = "only some use it")]
pub fn strip(
    h: &mut Harness,
    count: usize,
    apart: Duration,
) -> Image {
    let mut frames = vec![draw(h)];
    while frames.len() < count {
        h.wait(apart);
        frames.push(draw(h));
    }
    let (width, height) = (frames[0].width, frames[0].height);
    let mut rgba = Vec::with_capacity(width * height * count);
    for row in 0..height {
        for frame in &frames {
            let start = row * width;
            rgba.extend(&frame.rgba[start..start + width]);
        }
    }
    Image {
        width: width * count,
        height,
        rgba,
    }
}

impl Image {
    /// The pixel at `x` across and `y` down.
    #[allow(dead_code, reason = "only some use it")]
    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.rgba[y * self.width + x]
    }

    /// Writes it as a PNG.
    #[allow(dead_code, reason = "only some use it")]
    pub fn save(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<(), Box<dyn Error>> {
        let file = BufWriter::new(File::create(path)?);
        let (width, height) =
            (self.width.try_into()?, self.height.try_into()?);
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(self.rgba.as_flattened())?;
        Ok(())
    }
}
