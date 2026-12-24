//! The wgpu backend's CPU share of a frame: planning a display list into
//! instances, clip entries and runs, as `Renderer::render` does before it
//! uploads. Needs no GPU. The scenes are `benches/frames.rs`'s, built from
//! kurbo's `RoundedRect`s so the harness compiles against revisions before
//! `RoundedBox` too.
//!
//! `BenchPlan` (the `bench-internals` feature) is newer than most
//! revisions: to compare against one without it, branch from it and
//! apply the commit that added it, then pass that branch to `ab.sh`.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::{Affine, Cap, Circle, Line, Point, Rect, Stroke};
use peniko::{Blob, Color, FontData, Gradient};
use scenery_render::{
    DisplayList, Fill, Glyph, GlyphMethod, GlyphRun, GlyphStyle, Paint, Sink,
    StrokePaint,
};
use scenery_render_wgpu::BenchPlan;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn hue(index: usize) -> Color {
    let t = (index % 97) as f32 / 97.0;
    Color::new([t, 1.0 - t, 0.5, 1.0])
}

/// Rectangles, circles and segments in a grid, turned, as `frames.rs`'s
/// "simple shapes".
fn shapes(count: usize) -> DisplayList {
    let outline = Stroke::new(1.5);
    let segment = Stroke::new(3.0).with_caps(Cap::Round);
    let mut list = DisplayList::new();
    let columns = (count as f64).sqrt().ceil() as usize;
    let step_x = 1900.0 / columns as f64;
    let step_y = 1060.0 / columns as f64;
    for index in 0..count {
        let x = 10.0 + (index % columns) as f64 * step_x;
        let y = 10.0 + (index / columns) as f64 * step_y;
        let at = Affine::translate((x, y))
            * Affine::rotate(index as f64 * 0.1);
        let size = (step_x.min(step_y) * 0.4).max(1.0);
        match index % 3 {
            0 => list.rect(
                at,
                Rect::new(-size, -size * 0.6, size, size * 0.6)
                    .to_rounded_rect(size * 0.2)
                    .into(),
                Paint {
                    fill: Some(hue(index).into()),
                    stroke: Some(StrokePaint {
                        style: &outline,
                        color: Color::WHITE,
                    }),
                },
            ),
            1 => list.circle(
                at,
                Circle::new(Point::ZERO, size * 0.7),
                Paint {
                    fill: Some(hue(index).into()),
                    stroke: None,
                },
            ),
            _ => list.segment(
                at,
                Line::new((-size, 0.0), (size, 0.0)),
                StrokePaint {
                    style: &segment,
                    color: hue(index),
                },
            ),
        }
    }
    list
}

/// `shapes` inside a turned, rounded clip: every instance carries a clip
/// entry.
fn clipped_shapes(count: usize) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_clip(
        Affine::translate((960.0, 540.0)) * Affine::rotate(0.05),
        Rect::new(-900.0, -500.0, 900.0, 500.0)
            .to_rounded_rect(24.0)
            .into(),
    );
    shapes(count).replay(&mut list);
    list.pop_clip();
    list
}

/// Round boxes in a grid, each filled with one gradient.
fn gradient_boxes(count: usize) -> DisplayList {
    let fades: Vec<Gradient> = (0..8)
        .map(|index| {
            Gradient::new_linear((0.0, 0.0), (12.0, 0.0))
                .with_stops([hue(index * 12), Color::WHITE])
        })
        .collect();
    let mut list = DisplayList::new();
    for index in 0..count {
        let x = 10.0 + (index % 100) as f64 * 19.0;
        let y = 10.0 + (index / 100) as f64 * 10.0;
        list.rect(
            Affine::translate((x, y)),
            Rect::new(0.0, 0.0, 12.0, 8.0).to_rounded_rect(2.0).into(),
            Paint {
                fill: Some(Fill::Gradient {
                    gradient: &fades[index % fades.len()],
                    transform: Affine::IDENTITY,
                }),
                stroke: None,
            },
        );
    }
    list
}

/// Fira Sans, from `crates/scenery_text`, which `ab.sh` copies beside the
/// harness (pass `scenery_text` among the crates; it isn't built). Loaded
/// once, as a host keeps a font: the atlas knows fonts by their blob.
fn font() -> &'static FontData {
    static FONT: std::sync::LazyLock<FontData> =
        std::sync::LazyLock::new(|| {
            FontData::new(
                Blob::new(std::sync::Arc::new(include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../crates/scenery_text/fonts/FiraSans-Regular.ttf"
                )))),
                0,
            )
        });
    &FONT
}

/// `frames.rs`'s 10k letters: 16 pixels, lines of 100, drawn `method`'s
/// way, `down` pixels lower.
fn text(method: GlyphMethod, down: f64) -> DisplayList {
    let font = font();
    let mut list = DisplayList::new();
    for line in 0..100 {
        let (column, row) = (line / 50, line % 50);
        list.glyphs(
            GlyphRun {
                transform: Affine::translate((
                    20.0 + column as f64 * 950.0,
                    30.0 + row as f64 * 21.0 + down,
                )),
                font,
                font_size: 16.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method,
            },
            (0..100).map(|letter| {
                Glyph::new(
                    36 + ((line * 7 + letter) % 26) as u32,
                    9.0 * letter as f32,
                    0.0,
                    hue(line),
                )
            }),
        );
    }
    list
}

/// A plan that has planned `list`, so its allocations are warm, as they
/// are from a renderer's third frame on.
fn warm(list: DisplayList) -> (BenchPlan, DisplayList) {
    let mut plan = BenchPlan::default();
    // Twice: the plan swaps its staged and final instances, so both
    // buffers grow once, as over a renderer's first two frames.
    plan.rebuild(&list, WIDTH, HEIGHT);
    plan.rebuild(&list, WIDTH, HEIGHT);
    (plan, list)
}

fn shapes_10k() -> (BenchPlan, DisplayList) {
    warm(shapes(10_000))
}

fn clipped_10k() -> (BenchPlan, DisplayList) {
    warm(clipped_shapes(10_000))
}

fn gradients_10k() -> (BenchPlan, DisplayList) {
    warm(gradient_boxes(10_000))
}

fn text_vector_10k() -> (BenchPlan, DisplayList) {
    warm(text(GlyphMethod::Vector, 0.0))
}

/// Every glyph already in the atlas, as from the second frame on.
fn text_atlas_10k() -> (BenchPlan, DisplayList) {
    warm(text(GlyphMethod::Atlas, 0.0))
}

/// Planned once, then scrolled 37 pixels: whole pixels need no new
/// glyphs.
fn text_atlas_10k_scrolled() -> (BenchPlan, DisplayList) {
    let (plan, _) = warm(text(GlyphMethod::Atlas, 0.0));
    (plan, text(GlyphMethod::Atlas, -37.0))
}

/// The first frame: every glyph rasterised and stored.
fn text_atlas_10k_cold() -> (BenchPlan, DisplayList) {
    (BenchPlan::default(), text(GlyphMethod::Atlas, 0.0))
}

#[library_benchmark]
#[bench::shapes_10k(setup = shapes_10k)]
#[bench::clipped_10k(setup = clipped_10k)]
#[bench::gradients_10k(setup = gradients_10k)]
#[bench::text_vector_10k(setup = text_vector_10k)]
#[bench::text_atlas_10k(setup = text_atlas_10k)]
#[bench::text_atlas_10k_scrolled(setup = text_atlas_10k_scrolled)]
#[bench::text_atlas_10k_cold(setup = text_atlas_10k_cold)]
fn plan((mut plan, list): (BenchPlan, DisplayList)) -> usize {
    black_box(plan.rebuild(black_box(&list), WIDTH, HEIGHT))
}

// A frame recorded again into a list that held one like it.
#[library_benchmark]
#[bench::gradients_10k(gradient_boxes(10_000))]
#[bench::shapes_10k(shapes(10_000))]
fn record(from: DisplayList) -> DisplayList {
    let mut list = from.clone();
    list.clear();
    black_box(&from).replay(&mut list);
    black_box(list)
}

library_benchmark_group!(name = wgpu; benchmarks = plan, record);
main!(library_benchmark_groups = wgpu);
