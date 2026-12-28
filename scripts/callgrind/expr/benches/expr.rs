//! Fields that follow expressions against the same fields following
//! closures. Both are in the working tree, so run it with `-` as the
//! "before" revision.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use motiongfx::prelude::s;
use scenery_motiongfx::canvas::prelude::*;
use scenery_motiongfx::expr::{format, vector};

const COUNT: usize = 1_000;

#[derive(Clone, Copy)]
enum Case {
    /// One multiplication, a number.
    Scale,
    /// Four operations, a point.
    Point,
    /// A formatted number.
    Label,
}

fn compile(scene: Scene, x: &Signal<f64>) -> CompiledScene {
    let mut scene = scene.compile([x.to(1.0).over(s(2))]);
    scene.sample(s(0));
    scene
}

fn closures(case: Case) -> CompiledScene {
    let mut scene = Scene::new();
    let x = signal(0.0);
    for index in 0..COUNT {
        let by = index as f64;
        match case {
            Case::Scale => {
                scene.add(Circle::new(x.map(move |x| x * by)));
            }
            Case::Point => {
                scene.add(Circle::new(1.0).position(
                    x.map(move |x| (x * by + 1.0, -x * 2.0)),
                ));
            }
            Case::Label => {
                scene.add(Text::new(
                    x.map(move |x| format!("{:.2}", x * by).into()),
                ));
            }
        }
    }
    compile(scene, &x)
}

fn expressions(case: Case) -> CompiledScene {
    let mut scene = Scene::new();
    let signal = signal(0.0);
    let x = &signal.expr();
    for index in 0..COUNT {
        let by = index as f64;
        match case {
            Case::Scale => {
                scene.add(Circle::new(x * by));
            }
            Case::Point => {
                scene.add(
                    Circle::new(1.0)
                        .position(vector(x * by + 1.0, -x * 2.0)),
                );
            }
            Case::Label => {
                scene.add(Text::new(format("{:.2}", [x * by])));
            }
        }
    }
    compile(scene, &signal)
}

#[library_benchmark]
#[bench::scale(Case::Scale)]
#[bench::point(Case::Point)]
#[bench::label(Case::Label)]
fn setup_closures(case: Case) -> CompiledScene {
    black_box(closures(case))
}

#[library_benchmark]
#[bench::scale(Case::Scale)]
#[bench::point(Case::Point)]
#[bench::label(Case::Label)]
fn setup_expressions(case: Case) -> CompiledScene {
    black_box(expressions(case))
}

/// 121 frames forwards, then 121 back.
fn play(mut scene: CompiledScene) -> CompiledScene {
    let end = scene.duration();
    for frame in (0..=120).chain((0..=120).rev()) {
        scene.sample(black_box(end * frame / 120));
    }
    scene
}

#[library_benchmark]
#[bench::scale(setup = closures, args = (Case::Scale))]
#[bench::point(setup = closures, args = (Case::Point))]
#[bench::label(setup = closures, args = (Case::Label))]
fn sample_closures(scene: CompiledScene) -> CompiledScene {
    play(scene)
}

#[library_benchmark]
#[bench::scale(setup = expressions, args = (Case::Scale))]
#[bench::point(setup = expressions, args = (Case::Point))]
#[bench::label(setup = expressions, args = (Case::Label))]
fn sample_expressions(scene: CompiledScene) -> CompiledScene {
    play(scene)
}

library_benchmark_group!(name = expr; benchmarks = setup_closures, setup_expressions, sample_closures, sample_expressions);
main!(library_benchmark_groups = expr);
