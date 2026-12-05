//! The spring presets side by side. Each ball moves with one preset, and the
//! graph above it plots that preset's response on a shared time axis; the
//! marker follows the response the ball is sampling. Space pauses; drag to
//! seek.
#![allow(clippy::needless_return)]

use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::{
    BezPath, Circle, Color, CompiledScene, Line, Path, Point, Scene,
    Text, TextAlign, TextStyle,
    colors::{TRANSPARENT, WHITE},
};
use scenery_motiongfx::{
    Spring, SpringCurve, all, computed, signal, spring::presets, wait,
};
use std::{sync::Arc, time::Duration};
use vello_winit_example::Window;

const WIDTH: f64 = 820.0;
const HEIGHT: f64 = 50.0;
const TRAVEL: f64 = 180.0;
const CANVAS: (f64, f64) = (1100.0, 1000.0);
const MUTED: Color = Color::from_rgb8(145, 151, 170);
const GRID: Color = Color::from_rgb8(48, 53, 67);

/// Each preset, with its row's colour and height.
const PRESETS: [(&str, Spring, Color, f64); 3] = [
    (
        "SMOOTH",
        Spring::Physical(presets::SMOOTH),
        Color::from_rgb8(90, 205, 235),
        150.0,
    ),
    (
        "SNAPPY",
        Spring::Physical(presets::SNAPPY),
        Color::from_rgb8(255, 190, 110),
        -100.0,
    ),
    (
        "BOUNCY",
        Spring::Physical(presets::BOUNCY),
        Color::from_rgb8(193, 156, 255),
        -350.0,
    ),
];

/// Where the balls travel to, run after run: there and back, twice.
const RUNS: [f64; 4] = [TRAVEL, -TRAVEL, TRAVEL, -TRAVEL];

/// The pause after each run, with every ball at rest.
const HOLD: Duration = ms(400);

fn curve(spring: Spring) -> SpringCurve {
    spring.prepare().expect("presets are valid")
}

/// The longest preset's settling time: each run lasts this long, and the
/// graphs share it as their time axis.
fn run_duration() -> Duration {
    PRESETS
        .iter()
        .map(|&(_, spring, ..)| curve(spring).duration())
        .max()
        .expect("three presets")
}

fn graph(curve: SpringCurve, seconds: f64, origin: Point) -> BezPath {
    let mut path = BezPath::new();
    path.move_to(origin);
    for index in 1..=400 {
        let fraction = index as f64 / 400.0;
        let response =
            curve.sample(Duration::from_secs_f64(fraction * seconds));
        path.line_to(
            origin + (fraction * WIDTH, response.position * HEIGHT),
        );
    }
    return path;
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(Color::from_rgb8(12, 15, 23));
    let label = TextStyle::new().font_size(13.0).fill(MUTED);
    let run = run_duration();
    let plot_seconds = run.as_secs_f64();
    // Time since the current run started, for the response markers.
    let elapsed = signal(0.0);

    scene.add(
        Text::new("SPRING PRESETS / SMOOTH, SNAPPY, BOUNCY")
            .position((-450.0, 450.0))
            .font_size(27.0)
            .fill(WHITE),
    );

    let mut balls = Vec::new();
    for (name, spring, color, y) in PRESETS {
        let curve = curve(spring);
        let origin = Point::new(-WIDTH / 2.0, y);
        scene.add(
            Text::new(name)
                .position(origin + (0.0, 150.0))
                .font_size(20.0)
                .fill(color),
        );
        scene.add(
            Text::new(Arc::<str>::from(format!(
                "{spring} / SETTLES {:.2}S",
                curve.duration().as_secs_f64(),
            )))
            .position(origin + (0.0, 120.0))
            .style(&label),
        );

        for tick in 0..=4 {
            let fraction = tick as f64 / 4.0;
            let x = origin.x + fraction * WIDTH;
            scene.add(
                Line::new((x, y), (x, y + HEIGHT * 2.0))
                    .stroke(GRID, 1.0),
            );
            scene.add(
                Text::new(Arc::<str>::from(format!(
                    "{:.2}S",
                    fraction * plot_seconds
                )))
                .position((x, y - 12.0))
                .style(&label)
                .align(TextAlign::Center),
            );
        }
        for response in [0.0, 0.5, 1.5, 2.0] {
            let y = y + response * HEIGHT;
            scene.add(
                Line::new((origin.x, y), (origin.x + WIDTH, y))
                    .stroke(GRID, 1.0),
            );
        }
        scene.add(
            Line::new(
                origin + (0.0, HEIGHT),
                origin + (WIDTH, HEIGHT),
            )
            .stroke(MUTED, 1.0)
            .line_dash([4.0, 6.0]),
        );
        scene.add(
            Path::from_bez_path(graph(curve, plot_seconds, origin))
                .stroke(color, 2.5),
        );
        // Follows the response the ball is currently sampling.
        scene.add(Circle::new(4.0).fill(WHITE).position(
            computed!((elapsed) => {
                let response = curve.sample(Duration::from_secs_f64(elapsed));
                return origin + (elapsed / plot_seconds * WIDTH, response.position * HEIGHT);
            }),
        ));

        scene.add(
            Line::new((-400.0, y - 65.0), (400.0, y - 65.0))
                .stroke(GRID, 1.0),
        );
        for x in [-TRAVEL, TRAVEL] {
            scene.add(
                Circle::new(12.0)
                    .position((x, y - 65.0))
                    .fill(TRANSPARENT)
                    .stroke(MUTED, 1.0),
            );
        }
        balls.push((
            scene.add(
                Circle::new(9.0)
                    .position((-TRAVEL, y - 65.0))
                    .fill(color),
            ),
            spring,
        ));
    }

    let mut steps = vec![wait(ms(500))];
    for target in RUNS {
        steps.push(elapsed.set(0.0));
        steps.push(all(balls
            .iter()
            .map(|(ball, spring)| {
                ball.position_x().to(target).spring(*spring)
            })
            .chain([elapsed
                .to(plot_seconds)
                .over(run)
                .ease(ease::linear)])));
        steps.push(wait(HOLD));
    }
    scene.compile(steps)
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
