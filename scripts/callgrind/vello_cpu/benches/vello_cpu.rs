//! The CPU backend's work for a frame: painting one of every kind of item
//! (`scenery_render`'s test frame, glyphs included) into a `Renderer`,
//! with and without rendering it to pixels. Needs `scenery_text` among the
//! crates passed to `ab.sh`, for its font.
use std::hint::black_box;
use std::sync::Arc;

use gungraun::{library_benchmark, library_benchmark_group, main};
use peniko::{Blob, Color, FontData};
use scenery_render::test_util::{Glyphs, frame};
use scenery_render_vello_cpu::Renderer;

const FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../crates/scenery_text/fonts/FiraSans-Regular.ttf"
));

fn setup() -> (Renderer, FontData) {
    let font = FontData::new(Blob::new(Arc::new(FONT)), 0);
    (Renderer::new(64, 48), font)
}

// Paints the frame 100 times, resetting between them.
#[library_benchmark]
#[bench::frame(setup = setup)]
fn paint((mut renderer, font): (Renderer, FontData)) -> Renderer {
    for _ in 0..100 {
        renderer.reset();
        frame(&mut renderer, black_box(&font), Glyphs::With);
    }
    black_box(renderer)
}

// Paints and renders the frame 20 times.
#[library_benchmark]
#[bench::frame(setup = setup)]
fn paint_and_render(
    (mut renderer, font): (Renderer, FontData),
) -> Vec<u8> {
    let mut pixels = vec![0; 64 * 48 * 4];
    for _ in 0..20 {
        renderer.reset();
        frame(&mut renderer, black_box(&font), Glyphs::With);
        renderer.render(Color::BLACK, &mut pixels);
    }
    black_box(pixels)
}

library_benchmark_group!(name = vello_cpu; benchmarks = paint, paint_and_render);
main!(library_benchmark_groups = vello_cpu);
