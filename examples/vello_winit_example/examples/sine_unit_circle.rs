//! Manim's SineCurveUnitCircle with shared native signal/computed inputs.
//! One progress signal drives the orbit, connecting lines and curve reveal.
//! Objects and the full sine path are created once; sampling is seekable.

use scenery_motiongfx::Animate;
use std::f64::consts::TAU;

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::{
    Axes, Circle, Color, CompiledScene, Line, Scene, Text,
    colors::{BLUE, TRANSPARENT, WHITE},
};
use scenery_motiongfx::{CompileError, computed, signal, wait};
use vello_winit_example::Window;

/// Canvas units per unit of the graph.
const UNIT: f64 = 80.0;
/// Where the graph's bottom-left corner sits on the canvas.
const CORNER: (f64, f64) = (-6.0 * UNIT, -2.0 * UNIT);
/// How many turns the dot makes.
const TURNS: f64 = 8.5 * 0.25;
/// How far along x the curve advances per turn.
const TURN_LENGTH: f64 = 4.0;
const DOT_COLOR: Color = Color::from_rgb8(247, 217, 111);
const CONNECTOR_COLOR: Color = Color::from_rgb8(255, 241, 182);
const CURVE_COLOR: Color = Color::from_rgb8(244, 211, 69);

/// Where the curve is after `turns`: it starts 1 unit right of the
/// circle's centre.
fn curve_x(turns: f64) -> f64 {
    1.0 + turns * TURN_LENGTH
}

fn build_animation() -> Result<CompiledScene, CompileError> {
    let mut scene = Scene::new();
    // Mathematical units, as in the original, with the circle's centre
    // at 0.
    let axes =
        Axes::new(-2.0..10.0, -2.0..2.0, (12.0 * UNIT, 4.0 * UNIT))
            .position(CORNER);
    let center = axes.point(0.0, 0.0);

    let progress = signal(0.0);
    let angle = progress.map(|progress| progress * TURNS * TAU);
    let orbit = angle.map(move |a| axes.point(a.cos(), a.sin()));
    let curve_tip = computed!((progress, angle) =>
        axes.point(curve_x(progress * TURNS), angle.sin())
    );

    // Every half turn along the curve: π, 2π, 3π, 4π.
    let label = |half_turns: u32| {
        let text = match half_turns {
            1 => "PI".to_owned(),
            n => format!("{n} PI"),
        };
        let x = curve_x(f64::from(half_turns) / 2.0);
        Text::new(text)
            .position(axes.point(x, 0.0) + (-12.0, -18.0))
            .font_size(14.0)
            .fill(WHITE)
    };

    let axis_lines = axes.lines().stroke(WHITE, 2.0);
    let circle = Circle::new(UNIT)
        .position(center)
        .fill(TRANSPARENT)
        .stroke(WHITE, 4.0);
    let radius = Line::new(center, &orbit).stroke(BLUE, 4.0);
    let connector =
        Line::new(&orbit, &curve_tip).stroke(CONNECTOR_COLOR, 2.0);
    // Made whole once; it reveals along x, so its drawn end stays level
    // with the tip.
    let sine = axes
        .plot_over(curve_x(0.0)..curve_x(TURNS), |x| {
            ((x - curve_x(0.0)) / TURN_LENGTH * TAU).sin()
        })
        .stroke(CURVE_COLOR, 4.0)
        .end(&progress);
    let dot = Circle::new(6.4).position(&orbit).fill(DOT_COLOR);
    let labels = [1, 2, 3, 4].map(label);

    // Drawn in this order: the lines behind the dot, the labels on top.
    scene.add((
        axis_lines, circle, radius, connector, sine, dot, labels,
    ));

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
