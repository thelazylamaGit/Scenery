//! Authoring and sampling costs, separate from painting and rendering.
//! Keep the authored workload unchanged while the integration moves crates.
use std::hint::black_box;
use std::time::Duration;

use gungraun::{library_benchmark, library_benchmark_group, main};
use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::{
    Signal,
    // A glob, so the harness builds against revisions with and without
    // the traits these methods come from.
    canvas::prelude::*,
};

struct Objects {
    scene: Scene,
    circles: Vec<Handle<Circle>>,
    progress: Signal<f64>,
}

fn objects(count: usize) -> Objects {
    let mut scene = Scene::new();
    let progress = signal(0.0);
    let circles = (0..count)
        .map(|index| {
            let position = (
                (index % 100) as f64 * 8.0,
                (index / 100) as f64 * 8.0,
            );
            if index % 10 == 0 {
                scene.add(
                    Circle::new(progress.map(|p| 3.0 + p * 2.0))
                        .position(position),
                )
            } else {
                scene.add(Circle::new(3.0).position(position))
            }
        })
        .collect();
    Objects {
        scene,
        circles,
        progress,
    }
}

fn compile(
    Objects {
        mut scene,
        circles,
        progress,
    }: Objects,
) -> CompiledScene {
    scene.defaults(ms(300), ease::cubic::ease_in_out);
    let spring = Spring::timed(ms(400)).bounce(0.4);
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
        progress.to(1.0).over(ms(500)),
        all(circles.iter().flat_map(|circle| {
            [
                circle.fill_to(Color::from_rgb8(255, 134, 47)),
                circle.opacity().to(0.6),
            ]
        })),
        flow(
            ms(1),
            circles.iter().map(|circle| {
                circle.shift(-40.0, 0.0).spring(spring)
            }),
        ),
        wait(ms(200)),
    ])
}

fn compiled(count: usize) -> CompiledScene {
    compile(objects(count))
}

fn letters(count: usize) -> CompiledScene {
    let mut scene = Scene::new();
    let (title, parts) = scene.add(Text::new("a".repeat(1_000)).with_letters());
    scene.compile([
        title.fill().to(Color::BLACK).over(ms(100)),
        all(parts.iter().take(count).map(|letter| {
            letter.fill().to(Color::WHITE).over(ms(100))
        })),
    ])
}

#[library_benchmark]
#[bench::sparse(1)]
#[bench::dense(1_000)]
fn compile_letters(count: usize) -> CompiledScene {
    black_box(letters(count))
}

#[library_benchmark]
#[bench::circles_1k(1_000)]
#[bench::circles_10k(10_000)]
fn setup_objects(count: usize) -> Objects {
    black_box(objects(count))
}

#[library_benchmark]
#[bench::circles_1k(setup = objects, args = (1_000))]
#[bench::circles_10k(setup = objects, args = (10_000))]
fn setup_compile(objects: Objects) -> CompiledScene {
    black_box(compile(objects))
}

#[library_benchmark]
#[bench::letters_1k(setup = letters, args = (1_000))]
#[bench::circles_1k(setup = compiled, args = (1_000))]
#[bench::circles_10k(setup = compiled, args = (10_000))]
fn sample_forward(mut scene: CompiledScene) -> CompiledScene {
    let duration = scene.duration();
    for frame in 0..=120 {
        scene.sample(black_box(duration * frame / 120));
    }
    scene
}

#[library_benchmark]
#[bench::letters_1k(setup = letters, args = (1_000))]
#[bench::circles_1k(setup = compiled, args = (1_000))]
#[bench::circles_10k(setup = compiled, args = (10_000))]
fn seek_backward(mut scene: CompiledScene) -> CompiledScene {
    let duration = scene.duration();
    scene.sample(duration);
    for frame in (0..120).rev() {
        scene.sample(black_box(duration * frame / 120));
    }
    scene.sample(Duration::ZERO);
    scene
}

library_benchmark_group!(name = authoring; benchmarks = setup_objects, setup_compile, compile_letters, sample_forward, seek_backward);
main!(library_benchmark_groups = authoring);
