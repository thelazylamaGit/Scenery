//! The CPU backend's work for a frame: painting one of every kind of item
//! (`scenery_render`'s test frame, glyphs included) into a `Renderer`,
//! with and without rendering it to pixels. Needs `scenery_text` among the
//! crates passed to `ab.sh`, for its font.
use std::hint::black_box;
use std::sync::Arc;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::{Affine, Rect};
use peniko::{Blob, Color, FontData, Gradient};
use scenery_render::{Fill, Paint, RoundedBox, Sink};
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

/// A fade, and a renderer to fill boxes with it in.
fn faded() -> (Renderer, Gradient) {
    let fade = Gradient::new_linear((0.0, 0.0), (20.0, 0.0))
        .with_stops([Color::BLACK, Color::WHITE]);
    (Renderer::new(64, 48), fade)
}

// Paints a box filled with one gradient 1,000 times, sharp or round.
#[library_benchmark]
#[bench::sharp(args = (0.0), setup = with_radius)]
#[bench::round(args = (4.0), setup = with_radius)]
fn paint_gradient(
    ((mut renderer, fade), radius): ((Renderer, Gradient), f64),
) -> Renderer {
    for _ in 0..1_000 {
        renderer.rect(
            Affine::translate((4.0, 4.0)),
            RoundedBox::new(Rect::new(0.0, 0.0, 20.0, 16.0), radius),
            Paint {
                fill: Some(Fill::Gradient {
                    gradient: black_box(&fade),
                    transform: Affine::IDENTITY,
                }),
                stroke: None,
            },
        );
    }
    black_box(renderer)
}

fn with_radius(radius: f64) -> ((Renderer, Gradient), f64) {
    (faded(), radius)
}

library_benchmark_group!(name = vello_cpu; benchmarks = paint, paint_and_render, paint_gradient);
main!(library_benchmark_groups = vello_cpu);
