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
use peniko::Color;
use scenery_render::{DisplayList, Paint, Sink, StrokePaint};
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

/// A plan that has planned `list` once, so its allocations are warm, as
/// they are from a renderer's second frame on.
fn warm(list: DisplayList) -> (BenchPlan, DisplayList) {
    let mut plan = BenchPlan::default();
    plan.rebuild(&list, WIDTH, HEIGHT);
    (plan, list)
}

fn shapes_10k() -> (BenchPlan, DisplayList) {
    warm(shapes(10_000))
}

fn clipped_10k() -> (BenchPlan, DisplayList) {
    warm(clipped_shapes(10_000))
}

#[library_benchmark]
#[bench::shapes_10k(setup = shapes_10k)]
#[bench::clipped_10k(setup = clipped_10k)]
fn plan((mut plan, list): (BenchPlan, DisplayList)) -> usize {
    black_box(plan.rebuild(black_box(&list), WIDTH, HEIGHT))
}

library_benchmark_group!(name = wgpu; benchmarks = plan);
main!(library_benchmark_groups = wgpu);
