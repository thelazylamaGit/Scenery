//! Drawing a window's frames without a window: on the CPU, from the same
//! [`Player`] a window shows, into PNG files. For looking at a
//! preview, or checking it, where there is no display or GPU.

use std::path::{Path, PathBuf};
use std::time::Duration;

use kurbo::Size;
use scenery_render::{Movie, Transformed};
use scenery_render_vello_cpu::Renderer;
use scenery_ui::Ui;
use scenery_ui_winit::App;

use crate::Error;
use crate::playback::Command;
use crate::player::Player;

/// Draws a window on `player`, `size` logical pixels big and `scale`
/// physical pixels to the logical one, paused at each of `times`, and
/// writes each frame to `dir` as `<name>-<index>.png`. Returns the files'
/// paths.
pub(crate) fn capture(
    mut player: Player<impl Movie>,
    size: Size,
    times: &[Duration],
    scale: f64,
    dir: &Path,
    name: &str,
) -> Result<Vec<PathBuf>, Error> {
    // At least a pixel each way, as a window has.
    let pixels = |logical: f64| (logical * scale).round().max(1.0);
    let (w, h) = (pixels(size.width), pixels(size.height));
    let to_u16 = |v: f64| {
        (v <= f64::from(u16::MAX))
            .then_some(v as u16)
            .ok_or(Error::CaptureTooLarge(w as u32, h as u32))
    };
    let (pw, ph) = (to_u16(w)?, to_u16(h)?);

    let mut ui = Ui::new();
    let window = ui.add_window();
    player.build(&mut ui, window);
    // The logical size a window of those pixels reports.
    ui.set_viewport(
        window,
        Size::new(f64::from(pw), f64::from(ph)) / scale,
        scale,
    );
    let mut renderer = Renderer::new(pw, ph);
    let mut rgba = vec![0; usize::from(pw) * usize::from(ph) * 4];
    std::fs::create_dir_all(dir)
        .map_err(|error| Error::Capture(dir.to_owned(), error))?;

    let mut written = Vec::with_capacity(times.len());
    for (index, &time) in times.iter().enumerate() {
        player.send(&mut ui, Command::Seek(time));
        player.frame(&mut ui, Duration::ZERO);
        // The controls as they settle: seeks go back, the UI's time
        // doesn't, so none of it passes.
        ui.frame(Duration::ZERO);
        renderer.reset();
        ui.paint(window, &mut renderer, |slot, sink| {
            let sink = &mut Transformed::new(sink, slot.transform());
            player.paint(slot, sink);
        });
        renderer.render(player.background(), &mut rgba);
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
