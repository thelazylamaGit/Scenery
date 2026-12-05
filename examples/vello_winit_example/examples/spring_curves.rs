//! The three spring presets side by side. Each ball springs with one preset
//! while the graph above it plots that preset's response, and a marker
//! follows the point the ball is at. Space pauses; drag to seek.

use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::colors::{TRANSPARENT, WHITE};
use scenery_motiongfx::canvas::{BezPath, prelude::*};
use scenery_motiongfx::{Signal, SpringCurve, spring::presets};
use std::time::Duration;
use vello_winit_example::Window;

const CANVAS: (f64, f64) = (1100.0, 1000.0);
/// The graph's width, and its height for a full response.
const PLOT: (f64, f64) = (820.0, 50.0);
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

/// How long each run lasts: the slowest preset's settling time. The graphs
/// share it as their time axis.
fn run_duration() -> Duration {
    presets()
        .map(|(_, spring, _)| curve(spring).duration())
        .into_iter()
        .max()
        .expect("three presets")
}

/// Where the response is at `seconds`, as a point on the graph.
fn plot_point(curve: SpringCurve, seconds: f64) -> Point {
    let axis = run_duration().as_secs_f64();
    let response = curve.sample(Duration::from_secs_f64(seconds));
    Point::new(seconds / axis * PLOT.0, response.position * PLOT.1)
}

/// One preset: its name and settings, its response graph with a marker
/// following `elapsed`, and a ball on a track.
struct PresetRow {
    ball: Handle<Circle>,
    spring: Spring,
}

fn preset_row(
    name: &'static str,
    spring: Spring,
    color: Color,
    elapsed: Signal<f64>,
) -> impl Component<Output = PresetRow> {
    component(Group::new(), move |scene, _| {
        let curve = curve(spring);
        let settles = curve.duration().as_secs_f64();
        let graph = Group::new().position((-PLOT.0 / 2.0, 0.0));
        let label = TextStyle::new().font_size(13.0).fill(MUTED);

        scene.add(
            Text::new(name)
                .position((-PLOT.0 / 2.0, 150.0))
                .font_size(20.0)
                .fill(color),
        );
        scene.add(
            Text::new(format!("{spring} / SETTLES {settles:.2}S"))
                .position((-PLOT.0 / 2.0, 120.0))
                .style(&label),
        );
        scene.add(
            graph
                // The start and the target, then the response itself.
                .child(
                    Line::new((0.0, 0.0), (PLOT.0, 0.0))
                        .stroke(GRID, 1.0),
                )
                .child(
                    Line::new((0.0, PLOT.1), (PLOT.0, PLOT.1))
                        .stroke(MUTED, 1.0)
                        .line_dash([4.0, 6.0]),
                )
                .child(
                    Path::from_bez_path(plot(curve))
                        .stroke(color, 2.5),
                )
                .child(Circle::new(4.0).fill(WHITE).position(
                    elapsed.map(move |t| plot_point(curve, t)),
                )),
        );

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
        PresetRow { ball, spring }
    })
}

/// `curve` from start to settled, across the graph's time axis.
fn plot(curve: SpringCurve) -> BezPath {
    let axis = run_duration().as_secs_f64();
    let mut path = BezPath::new();
    path.move_to((0.0, 0.0));
    for step in 1..=400 {
        path.line_to(plot_point(
            curve,
            axis * f64::from(step) / 400.0,
        ));
    }
    path
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    // Time since the current run started, for the markers.
    let elapsed = signal(0.0);
    let run = run_duration();

    scene.add(
        Text::new("SPRING PRESETS / SMOOTH, SNAPPY, BOUNCY")
            .position((-450.0, 450.0))
            .font_size(27.0)
            .fill(WHITE),
    );
    let rows = presets()
        .into_iter()
        .zip([150.0, -100.0, -350.0])
        .map(|((name, spring, color), y)| {
            scene.add(
                preset_row(name, spring, color, elapsed.clone())
                    .position((0.0, y)),
            )
        });
    let rows: Vec<PresetRow> = rows.collect();

    // There and back, twice: every ball springs to `x` with its preset.
    let runs = [TRAVEL, -TRAVEL, TRAVEL, -TRAVEL].map(|x| {
        chain([
            elapsed.set(0.0),
            all(rows
                .iter()
                .map(|row| {
                    row.ball.position_x().to(x).spring(row.spring)
                })
                .chain([elapsed
                    .to(run.as_secs_f64())
                    .over(run)
                    .ease(ease::linear)])),
            wait(HOLD),
        ])
    });
    scene.compile([wait(ms(500)), chain(runs)])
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
