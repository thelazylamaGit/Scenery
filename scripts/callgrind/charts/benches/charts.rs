//! Axis compilation and sampling, without painting or renderer costs.
use gungraun::{library_benchmark, library_benchmark_group, main};
use motiongfx::prelude::{ease, s};
use scenery_chart::Linear;
use scenery_motiongfx::canvas::{Axis, ChartAxis, Side, prelude::*};
use std::{hint::black_box, time::Duration};

#[derive(Clone, Copy)]
enum Case {
    Static,
    Zoom,
    Density,
    Many,
}

fn description(case: Case) -> (Scene, Vec<Animation>) {
    let mut scene = Scene::new();
    let progress = signal(0.0);
    let source = progress.map(move |p| {
        let left = match case {
            Case::Static => 0.0,
            Case::Many => p * 10_000.0,
            _ => p * 60.0,
        };
        let width = match case {
            Case::Static | Case::Many => 100.0,
            _ => 100.0 - p * 60.0,
        };
        Linear::new((left, left + width), (0.0, 800.0))
    });
    let axis = Axis::new(
        Linear::new((0.0, 100.0), (0.0, 800.0)),
        Side::Bottom,
    )
    .ticks(8.0)
    .follow(&source);
    scene.add(if matches!(case, Case::Density) {
        axis.density(40.0, 100.0)
    } else {
        axis
    });
    let unrelated = scene.add(Circle::new(2.0));
    let motion = if matches!(case, Case::Static) {
        unrelated
            .position_x()
            .to(100.0)
            .over(s(6))
            .ease(ease::linear)
    } else {
        chain([
            progress.to(1.0).over(s(1)).ease(ease::linear),
            wait(s(4)),
            progress.to(0.0).over(s(1)).ease(ease::linear),
        ])
    };
    (scene, vec![motion])
}
fn compiled(case: Case) -> CompiledScene {
    let (scene, motion) = description(case);
    scene.compile(motion)
}

#[library_benchmark]
#[bench::static_axis(setup = description, args = (Case::Static))]
#[bench::zoom(setup = description, args = (Case::Zoom))]
#[bench::density(setup = description, args = (Case::Density))]
#[bench::many_retained(setup = description, args = (Case::Many))]
fn compile_axis(
    (scene, motion): (Scene, Vec<Animation>),
) -> CompiledScene {
    black_box(scene.compile(motion))
}

#[library_benchmark]
#[bench::static_axis(setup = compiled, args = (Case::Static))]
#[bench::zoom(setup = compiled, args = (Case::Zoom))]
#[bench::density(setup = compiled, args = (Case::Density))]
#[bench::many_retained(setup = compiled, args = (Case::Many))]
fn forward(mut scene: CompiledScene) -> CompiledScene {
    for frame in 0..120 {
        scene.sample(black_box(Duration::from_secs_f64(
            f64::from(frame) / 120.0,
        )));
    }
    scene
}

#[library_benchmark]
#[bench::zoom(setup = compiled, args = (Case::Zoom))]
#[bench::density(setup = compiled, args = (Case::Density))]
#[bench::many_retained(setup = compiled, args = (Case::Many))]
fn hold(mut scene: CompiledScene) -> CompiledScene {
    for frame in 0..120 {
        scene.sample(black_box(Duration::from_secs_f64(
            2.0 + f64::from(frame) / 120.0,
        )));
    }
    scene
}

#[library_benchmark]
#[bench::zoom(setup = compiled, args = (Case::Zoom))]
#[bench::density(setup = compiled, args = (Case::Density))]
fn seek(mut scene: CompiledScene) -> CompiledScene {
    for frame in 0..120 {
        scene.sample(black_box(Duration::from_secs_f64(
            f64::from((frame * 37) % 120) / 20.0,
        )));
    }
    scene
}
/// A two-series line chart that follows its reveal with fitted y, then
/// zooms out to its data with fitted y: the chart's own view controls.
fn line_chart() -> CompiledScene {
    line_chart_with(|series| series)
}

/// [`line_chart`] with a dot at each series' revealed end.
fn tipped_line_chart() -> CompiledScene {
    line_chart_with(|series| series.end_tip(Tip::circle(4.0)))
}

fn line_chart_with(
    style: fn(LineSeries) -> LineSeries,
) -> CompiledScene {
    let series = |phase: f64| {
        (0..500)
            .map(|i| {
                let x = f64::from(i);
                Point::new(
                    x,
                    10.0 + (x / 20.0 + phase).sin() * 5.0 + x / 50.0,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut scene = Scene::new();
    let chart = scene.add(
        LineChart::new([
            style(LineSeries::new(series(0.0))),
            style(LineSeries::new(series(1.0))),
        ])
        .x(ChartAxis::linear().domain(0.0..100.0))
        .y(ChartAxis::linear().include(0.0).padding(0.1))
        .reveal(0.0)
        .fit_y(),
    );
    scene.compile([
        chart
            .follow()
            .fit_y()
            .to(499.0)
            .over(s(2))
            .ease(ease::linear),
        chart
            .zoom()
            .smooth()
            .fit_y()
            .to(chart.full_range())
            .over(s(1))
            .ease(ease::linear),
    ])
}

#[library_benchmark]
#[bench::follow_then_zoom(setup = line_chart)]
#[bench::tipped(setup = tipped_line_chart)]
fn line_chart_forward(mut scene: CompiledScene) -> CompiledScene {
    for frame in 0..180 {
        scene.sample(black_box(Duration::from_secs_f64(
            f64::from(frame) / 60.0,
        )));
    }
    scene
}

#[library_benchmark]
#[bench::follow_then_zoom(setup = line_chart)]
#[bench::tipped(setup = tipped_line_chart)]
fn line_chart_seek(mut scene: CompiledScene) -> CompiledScene {
    for frame in 0..180 {
        scene.sample(black_box(Duration::from_secs_f64(
            f64::from((frame * 37) % 180) / 60.0,
        )));
    }
    scene
}

library_benchmark_group!(name = charts; benchmarks = compile_axis, forward, hold, seek, line_chart_forward, line_chart_seek);
main!(library_benchmark_groups = charts);
