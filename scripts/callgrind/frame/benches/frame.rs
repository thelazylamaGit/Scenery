//! A player's per-frame work for a compiled scene: sample it and paint it
//! into a display list through `PaintedScene`'s `Movie::paint`, as the
//! Scenery hosts do. The view is opaque to the optimiser, as a window's is.
use std::hint::black_box;
use std::time::Duration;

use gungraun::{library_benchmark, library_benchmark_group, main};
use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::PaintedScene;
// A glob, so the harness builds against revisions with and without the
// traits these methods come from.
use scenery_motiongfx::canvas::prelude::*;
use scenery_render::{DisplayList, Movie, View};

const VIEW: View = View {
    viewport: Size::new(1280.0, 720.0),
    canvas: Size::new(1280.0, 720.0),
    scale_factor: 1.0,
};

fn compiled(count: usize) -> CompiledScene {
    let mut scene = Scene::new();
    let circles: Vec<_> = (0..count)
        .map(|index| {
            let position = (
                (index % 100) as f64 * 8.0 - 400.0,
                (index / 100) as f64 * 8.0 - 300.0,
            );
            scene.add(Circle::new(3.0).position(position))
        })
        .collect();
    scene.defaults(ms(300), ease::cubic::ease_in_out);
    scene.compile([
        flow(
            ms(1),
            circles.iter().map(|circle| {
                all([
                    circle.position_x().offset(40.0),
                    circle.scale().to(1.5),
                ])
            }),
        ),
        all(circles
            .iter()
            .map(|circle| circle.fill_to(Color::from_rgb8(255, 134, 47)))),
    ])
}

fn setup(count: usize) -> (PaintedScene, DisplayList) {
    let movie = PaintedScene::new(compiled(count));
    (movie, DisplayList::new())
}

#[library_benchmark]
#[bench::circles_1k(setup = setup, args = (1_000))]
fn frames_forward(
    (mut movie, mut list): (PaintedScene, DisplayList),
) -> (PaintedScene, DisplayList) {
    for step in 0..60u64 {
        list.clear();
        let time = Duration::from_millis(step * 25);
        let _ = black_box(movie.update(time));
        movie.paint(black_box(VIEW), &mut list);
    }
    black_box((movie, list))
}

library_benchmark_group!(name = frame; benchmarks = frames_forward);
main!(library_benchmark_groups = frame);
