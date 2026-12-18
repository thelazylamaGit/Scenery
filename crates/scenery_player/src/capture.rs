//! Drawing a window's frames without a window: on the CPU, through the
//! same [`Frame`] a window draws, into PNG files. For looking at a
//! preview, or checking it, where there is no display or GPU.

use std::path::{Path, PathBuf};
use std::time::Duration;

use kurbo::Size;
use scenery_render_vello_cpu::Renderer;

use crate::Error;
use crate::app::Content;
use crate::frame::Frame;
use crate::playback::PlaybackControls;

/// Draws `content`'s window at its starting size, `scale` physical pixels
/// to the logical one, paused at each of `times`, and writes each frame
/// to `dir` as `<name>-<index>.png`. Returns the files' paths.
pub(crate) fn capture(
    content: &mut impl Content,
    times: &[Duration],
    scale: f64,
    dir: &Path,
    name: &str,
) -> Result<Vec<PathBuf>, Error> {
    let (width, height) = content.initial_logical_size();
    // At least a pixel each way, as a window has.
    let pixels = |logical: f64| (logical * scale).round().max(1.0);
    let (w, h) =
        (pixels(width), pixels(height + PlaybackControls::HEIGHT));
    let too_large = || Error::FrameTooLarge(w as u32, h as u32);
    let to_u16 = |v: f64| {
        (v <= f64::from(u16::MAX))
            .then_some(v as u16)
            .ok_or_else(too_large)
    };
    let (pw, ph) = (to_u16(w)?, to_u16(h)?);

    // The logical size a window of those pixels reports.
    let mut frame = Frame::new();
    frame.resize(
        Size::new(f64::from(pw) / scale, f64::from(ph) / scale),
        scale,
    );
    let mut controls =
        PlaybackControls::new(content.playback_config());
    let mut renderer = Renderer::new(pw, ph);
    let mut rgba = vec![0; usize::from(pw) * usize::from(ph) * 4];
    std::fs::create_dir_all(dir)
        .map_err(|error| Error::Capture(dir.to_owned(), error))?;

    let mut written = Vec::with_capacity(times.len());
    for (index, &time) in times.iter().enumerate() {
        controls.clock.seek(time);
        frame.draw(content, &mut controls);
        renderer.reset();
        frame.list.replay(&mut renderer);
        frame.overlay.replay(&mut renderer);
        renderer.render(content.background(), &mut rgba);
        let path = dir.join(format!("{name}-{index}.png"));
        write_png(&path, u32::from(pw), u32::from(ph), &rgba)
            .map_err(|error| Error::Capture(path.clone(), error))?;
        written.push(path);
    }
    Ok(written)
}

/// Writes RGBA8 pixels as a PNG. The background is opaque, so
/// premultiplied and straight alpha agree.
fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let io = |error: png::EncodingError| match error {
        png::EncodingError::IoError(error) => error,
        other => std::io::Error::other(other),
    };
    let mut writer = encoder.write_header().map_err(io)?;
    writer.write_image_data(rgba).map_err(io)?;
    writer.finish().map_err(io)
}

/// A file name made from `title`: lower case letters and digits, words
/// joined by hyphens.
pub(crate) fn file_name(title: &str) -> String {
    let mut name = String::with_capacity(title.len());
    for c in title.chars() {
        if c.is_alphanumeric() {
            name.extend(c.to_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    while name.ends_with('-') {
        name.pop();
    }
    if name.is_empty() {
        name.push_str("window");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_hyphenated_lower_case_words() {
        assert_eq!(
            file_name("MotionGfx | Moving square"),
            "motiongfx-moving-square"
        );
        assert_eq!(file_name("  "), "window");
    }
}
