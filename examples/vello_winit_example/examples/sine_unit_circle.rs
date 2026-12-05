//! Manim's SineCurveUnitCircle with shared native signal/computed inputs.
//! One progress signal drives the orbit, connecting lines and curve reveal.
//! Objects and the full sine path are created once; sampling is seekable.

use std::f64::consts::TAU;

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::{
    Axes, Circle, Color, CompiledScene, Group, Line, Scene, Text,
    colors::{BLUE, TRANSPARENT, WHITE},
};
use scenery_motiongfx::{CompileError, computed, signal, wait};
use vello_winit_example::Window;

/// Canvas units per unit of the graph.
const UNIT: f64 = 80.0;
/// How many turns the dot makes.
const TURNS: f64 = 8.5 * 0.25;
/// The curve advances 4 units per turn, starting 1 unit right of the
/// circle's centre.
const CURVE: (f64, f64) = (1.0, 4.0);
const SEGMENTS: usize = 1088;
const DOT_COLOR: Color = Color::from_rgb8(247, 217, 111);
const CONNECTOR_COLOR: Color = Color::from_rgb8(255, 241, 182);
const CURVE_COLOR: Color = Color::from_rgb8(244, 211, 69);

fn build_animation() -> Result<CompiledScene, CompileError> {
    let mut scene = Scene::new();
    // Mathematical units, as in the original, with the circle at 0.
    let axes =
        Axes::new(-2.0..10.0, -2.0..2.0, (12.0 * UNIT, 4.0 * UNIT));
    let graph = scene.add(
        Group::new()
            .position((-6.0 * UNIT, -2.0 * UNIT))
            .child(axes.lines().stroke(WHITE, 2.0)),
    );

    let progress = signal(0.0);
    let angle = progress.map(|progress| progress * TURNS * TAU);
    let orbit = angle.map(move |a| axes.point(a.cos(), a.sin()));
    let curve_tip = computed!((progress, angle) =>
        axes.point(CURVE.0 + progress * TURNS * CURVE.1, angle.sin())
    );

    let center = axes.point(0.0, 0.0);
    scene.add_to(
        graph,
        Circle::new(UNIT)
            .position(center)
            .fill(TRANSPARENT)
            .stroke(WHITE, 4.0),
    );
    // Declare relationships when creating objects. Lines draw behind the
    // dot.
    scene.add_to(graph, Line::new(center, &orbit).stroke(BLUE, 4.0));
    scene.add_to(
        graph,
        Line::new(&orbit, &curve_tip).stroke(CONNECTOR_COLOR, 2.0),
    );

    // The whole sine curve, once; only its drawn part changes. Evenly
    // spaced samples, because `end` reveals an equal share per segment:
    // so the drawn end keeps pace with the tip's x.
    scene.add_to(
        graph,
        axes.line((0..=SEGMENTS).map(|index| {
            let turns = TURNS * index as f64 / SEGMENTS as f64;
            (CURVE.0 + turns * CURVE.1, (turns * TAU).sin())
        }))
        .stroke(CURVE_COLOR, 4.0)
        .end(&progress),
    );
    scene.add_to(
        graph,
        Circle::new(6.4).position(&orbit).fill(DOT_COLOR),
    );

    // Every half turn along the curve: π, 2π, 3π, 4π.
    for (index, content) in
        ["PI", "2 PI", "3 PI", "4 PI"].iter().enumerate()
    {
        let x = CURVE.0 + (index + 1) as f64 * CURVE.1 / 2.0;
        scene.add_to(
            graph,
            Text::new(*content)
                .position(axes.point(x, 0.0) + (-12.0, -18.0))
                .font_size(14.0)
                .fill(WHITE),
        );
    }

    // Shared calculations run when inputs change, including backward seeks.
    // `try_compile` reports binding cycles/writer conflicts before playback.
    scene.try_compile([
        progress.to(1.0).over(ms(8500)).ease(ease::linear),
        wait(s(1)),
    ])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let animation = build_animation()?;

    Window::new(
        "MotionGfx | Unit circle and sine curve",
        (1120.0, 600.0),
    )
    .run(animation)?;
    Ok(())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation().expect("valid scene"));
}

#[test]
fn the_scene_keeps_the_original_layout() {
    use scenery_motiongfx::canvas::Point;

    // Each unit is 80 canvas units, with the circle's centre at
    // (-320, 0) and the curve starting at x = -240, as before the port.
    let axes =
        Axes::new(-2.0..10.0, -2.0..2.0, (12.0 * UNIT, 4.0 * UNIT));
    let offset = Point::new(-6.0 * UNIT, -2.0 * UNIT).to_vec2();
    assert_eq!(
        axes.point(0.0, 0.0) + offset,
        Point::new(-320.0, 0.0)
    );
    assert_eq!(
        axes.point(CURVE.0, 0.0) + offset,
        Point::new(-240.0, 0.0)
    );
    // One turn spans 320 canvas units, and the labels sit where they did.
    assert_eq!(
        axes.point(CURVE.0 + CURVE.1, 0.0).x
            - axes.point(CURVE.0, 0.0).x,
        320.0
    );
    assert_eq!(
        axes.point(CURVE.0 + CURVE.1 / 2.0, 0.0).x + offset.x - 12.0,
        -92.0
    );
}
