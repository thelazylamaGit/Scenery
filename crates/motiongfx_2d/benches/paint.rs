//! Painting today's `Canvas` into a display list, for comparison with
//! `scenery_2d`'s `world` bench (`paint/flat`), which builds the same
//! scenes: `count` objects alternating rectangles (every other one with an
//! outline) and circles, spread over a 1920×1080 canvas.
//!
//!   ./scripts/bench.ps1 -p motiongfx_2d --bench paint

use std::hint::black_box;

use criterion::{
    BenchmarkId, Criterion, criterion_group, criterion_main,
};
use motiongfx_2d::{
    Animation, Circle, Color, CompiledScene, Painter, Rectangle,
    Scene, Size,
};
use scenery_render::{DisplayList, View};

const VIEW: View = View {
    viewport: Size::new(1920.0, 1080.0),
    canvas: Size::new(1920.0, 1080.0),
    scale_factor: 1.0,
};

fn spot(index: usize) -> (f64, f64) {
    let x = (index * 37 % 1900) as f64 - 950.0;
    let y = (index * 53 % 1060) as f64 - 530.0;
    (x, y)
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([0.3 + 0.7 * t, 0.9 - 0.6 * t, 0.5, 1.0])
}

fn flat(count: usize) -> CompiledScene {
    let mut scene = Scene::new();
    for index in 0..count {
        if index % 2 == 0 {
            let mut bar =
                Rectangle::new(8.0, 4.0 + (index % 20) as f64)
                    .fill(hue(index))
                    .position(spot(index));
            if index % 4 == 0 {
                bar = bar.stroke(Color::WHITE, 1.0);
            }
            scene.add(bar);
        } else {
            scene.add(
                Circle::new(3.0)
                    .fill(hue(index))
                    .position(spot(index)),
            );
        }
    }
    let mut animation = scene.compile(Vec::<Animation>::new());
    animation.sample(std::time::Duration::ZERO);
    animation
}

fn bench_paint(c: &mut Criterion) {
    let mut group = c.benchmark_group("paint");
    let mut list = DisplayList::new();
    let mut painter = Painter::default();
    for count in [10_000, 100_000] {
        let animation = flat(count);
        group.bench_with_input(
            BenchmarkId::new("flat", count),
            &animation,
            |b, animation| {
                b.iter(|| {
                    list.clear();
                    painter.paint(animation, VIEW, &mut list);
                    black_box(&list);
                });
            },
        );
    }
    group.finish();
}

criterion_group!(benches, bench_paint);
criterion_main!(benches);
