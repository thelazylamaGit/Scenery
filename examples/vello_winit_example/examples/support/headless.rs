//! Shared headless check for examples: the animation compiles (building it
//! panics otherwise), samples at any time including backwards, and renders
//! a frame, without opening a window.
//!
//! Two optional outputs, each written to `<dir>/<example>…`:
//!
//! - `MGFX_FINGERPRINTS=<dir>`: a fingerprint of each frame's Vello
//!   encoding at many times, so a change to the renderer can be checked to
//!   draw the same frames.
//! - `MGFX_CAPTURE=<dir>`: a few frames drawn on the CPU as PNG files, to
//!   look at without a window or a GPU.
use std::path::Path;
use std::time::Duration;

use motiongfx_2d::{CompiledScene, Painter, Size};
use scenery_render::View;
use scenery_render_vello::Recorder;

#[path = "fingerprint.rs"]
mod fingerprint;

const SIZE: Size = Size::new(1280.0, 720.0);

pub fn check(mut animation: CompiledScene) {
    let end = animation.duration();
    let view = View {
        viewport: SIZE,
        canvas: SIZE,
        scale_factor: 1.0,
    };
    let mut painter = Painter::default();
    let mut scene = vello::Scene::new();
    for time in
        [Duration::ZERO, end / 2, end, end / 3, Duration::ZERO]
    {
        animation.sample(time);
        scene.reset();
        painter.paint(
            &animation,
            view,
            &mut Recorder::new(&mut scene),
        );
    }
    if let Some(dir) = std::env::var_os("MGFX_FINGERPRINTS") {
        fingerprints(&mut animation, view, Path::new(&dir));
    }
    if let Some(dir) = std::env::var_os("MGFX_CAPTURE") {
        capture(&mut animation, Path::new(&dir));
    }
}

/// The example's name, from the test binary's (`sorting-1a2b…`).
fn example_name() -> String {
    let exe =
        std::env::current_exe().expect("the test knows its path");
    let stem = exe.file_stem().expect("the test binary has a name");
    let stem = stem.to_string_lossy();
    stem.split('-').next().unwrap_or(&stem).to_owned()
}

/// Forwards in even steps, then jumps back and forth.
fn fingerprints(
    animation: &mut CompiledScene,
    view: View,
    dir: &Path,
) {
    let end = animation.duration();
    let forwards = (0..=48).map(|step| end * step / 48);
    let jumps = [7, 31, 2, 45, 19, 0, 38, 11, 48, 23]
        .map(|step| end * step / 48);
    let mut painter = Painter::default();
    let mut scene = vello::Scene::new();
    let mut lines = String::new();
    for time in forwards.chain(jumps) {
        animation.sample(time);
        scene.reset();
        painter.paint(
            animation,
            view,
            &mut Recorder::new(&mut scene),
        );
        lines += &format!(
            "{} {:016x}\n",
            time.as_nanos(),
            fingerprint::of(&scene)
        );
    }
    let path = dir.join(format!("{}.txt", example_name()));
    std::fs::write(&path, lines)
        .unwrap_or_else(|error| panic!("writing {path:?}: {error}"));
}

/// Draws the start, a third, two thirds and the end at half size.
fn capture(animation: &mut CompiledScene, dir: &Path) {
    let view = View {
        viewport: SIZE,
        canvas: SIZE,
        scale_factor: 0.5,
    };
    let (width, height) = (640, 360);
    let background = *animation.background();
    let end = animation.duration();
    let mut painter = Painter::default();
    let mut renderer =
        scenery_render_vello_cpu::Renderer::new(width, height);
    let mut pixels =
        vec![0; usize::from(width) * usize::from(height) * 4];
    let name = example_name();
    for (index, time) in [Duration::ZERO, end / 3, end * 2 / 3, end]
        .into_iter()
        .enumerate()
    {
        animation.sample(time);
        renderer.reset();
        painter.paint(animation, view, &mut renderer);
        renderer.render(background, &mut pixels);
        let path = dir.join(format!("{name}-{index}.png"));
        write_png(
            &path,
            u32::from(width),
            u32::from(height),
            &pixels,
        );
    }
}

/// Writes opaque RGBA8 pixels (where premultiplied and straight alpha
/// agree) as a PNG.
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path)
        .unwrap_or_else(|error| panic!("creating {path:?}: {error}"));
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        width,
        height,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgba))
        .unwrap_or_else(|error| panic!("writing {path:?}: {error}"));
}
