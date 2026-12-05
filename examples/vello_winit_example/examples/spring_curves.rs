//! The three spring presets side by side. Each ball springs with one preset
//! while the graph above it plots that preset's response, and a marker
//! traces the curve in step with the ball. Space pauses; drag to seek.

use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::colors::{TRANSPARENT, WHITE};
use scenery_motiongfx::canvas::{Axes, prelude::*};
use scenery_motiongfx::{SpringCurve, spring::presets};
use std::time::Duration;
use vello_winit_example::Window;

const CANVAS: (f64, f64) = (1100.0, 1000.0);
/// How far each ball travels either side of centre.
const TRAVEL: f64 = 180.0;
/// The pause after each run, with every ball at rest.
const HOLD: Duration = ms(400);
const MUTED: Color = Color::from_rgb8(145, 151, 170);
const GRID: Color = Color::from_rgb8(48, 53, 67);

fn presets() -> [(&'static str, Spring, Color); 3] {
    [
        (
            "SMOOTH",
            presets::SMOOTH.into(),
            Color::from_rgb8(90, 205, 235),
        ),
        (
            "SNAPPY",
            presets::SNAPPY.into(),
            Color::from_rgb8(255, 190, 110),
        ),
        (
            "BOUNCY",
            presets::BOUNCY.into(),
            Color::from_rgb8(193, 156, 255),
        ),
    ]
}

fn curve(spring: Spring) -> SpringCurve {
    spring.prepare().expect("presets are valid")
}

/// How long each run lasts: the slowest preset's settling time, which is
/// also the graphs' time axis.
fn run_duration() -> Duration {
    presets()
        .map(|(_, spring, _)| curve(spring).duration())
        .into_iter()
        .max()
        .expect("three presets")
}

/// One preset: its name and settings, its response graph with a marker,
/// and a ball on a track.
struct PresetRow {
    ball: Handle<Circle>,
    marker: Handle<Circle>,
    spring: Spring,
}

fn preset_row(
    name: &'static str,
    spring: Spring,
    color: Color,
    axes: Axes,
) -> impl Component<Output = PresetRow> {
    component(Group::new(), move |scene, _| {
        let curve = curve(spring);
        let settles = curve.duration().as_secs_f64();
        let left = -axes.size().width / 2.0;
        scene.add(
            Text::new(name)
                .position((left, 150.0))
                .font_size(20.0)
                .fill(color),
        );
        scene.add(
            Text::new(format!("{spring} / SETTLES {settles:.2}S"))
                .position((left, 120.0))
                .font_size(13.0)
                .fill(MUTED),
        );

        // The response from rest (0) to the target (1).
        let graph = scene.add(
            Group::new()
                .position((left, 0.0))
                .child(axes.grid().stroke(GRID, 1.0))
                .child(
                    axes.plot(|t| {
                        curve
                            .sample(Duration::from_secs_f64(t))
                            .position
                    })
                    .stroke(color, 2.5),
                ),
        );
        let marker =
            scene.add_to(graph, Circle::new(4.0).fill(WHITE));

        // The track, with a ring at either end.
        scene.add(
            Line::new((-TRAVEL, -65.0), (TRAVEL, -65.0))
                .stroke(GRID, 1.0),
        );
        scene.add([-TRAVEL, TRAVEL].map(|x| {
            Circle::new(12.0)
                .position((x, -65.0))
                .fill(TRANSPARENT)
                .stroke(MUTED, 1.0)
        }));
        let ball = scene.add(
            Circle::new(9.0).position((-TRAVEL, -65.0)).fill(color),
        );
        PresetRow {
            ball,
            marker,
            spring,
        }
    })
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    let run = run_duration();
    let seconds = run.as_secs_f64();
    let axes = Axes::new(0.0..seconds, 0.0..2.0, (820.0, 100.0))
        .ticks(seconds / 4.0, 0.5);

    scene.add(
        Text::new("SPRING PRESETS / SMOOTH, SNAPPY, BOUNCY")
            .position((-450.0, 450.0))
            .font_size(27.0)
            .fill(WHITE),
    );
    let rows: Vec<PresetRow> = presets()
        .into_iter()
        .zip([150.0, -100.0, -350.0])
        .map(|((name, spring, color), y)| {
            scene.add(
                preset_row(name, spring, color, axes)
                    .position((0.0, y)),
            )
        })
        .collect();

    // Every ball springs to `x` with its preset, while its marker traces
    // the graph: across the time axis at a steady pace, and up the
    // response with the same spring.
    let springs_to = |x| {
        all(rows.iter().map(|row| {
            all([
                row.ball.position_x().to(x).spring(row.spring),
                chain([
                    row.marker.position().set(axes.point(0.0, 0.0)),
                    all([
                        row.marker
                            .position_x()
                            .to(axes.point(seconds, 0.0).x)
                            .over(run)
                            .ease(ease::linear),
                        row.marker
                            .position_y()
                            .to(axes.point(0.0, 1.0).y)
                            .spring(row.spring),
                    ]),
                ]),
            ])
        }))
    };
    let there_and_back = [TRAVEL, -TRAVEL, TRAVEL, -TRAVEL]
        .map(|x| chain([springs_to(x), wait(HOLD)]));
    scene.compile([wait(ms(500)), chain(there_and_back)])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("MotionGfx | Spring presets", CANVAS)
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/spring_curves_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
