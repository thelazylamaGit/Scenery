//! Motion Canvas's radius/area signal example, using native computed values.
//! Only radius is animated. Circle size, arrow endpoint, labels and their
//! positions all follow it automatically, including when seeking backwards.

use scenery_motiongfx::Animate;
use std::f64::consts::{FRAC_PI_3, PI};

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::{
    Circle, Color, CompiledScene, Line, LineTip, Scene, Text,
    TextAlign, TextStyle,
};
use scenery_motiongfx::{signal, wait};
use vello_winit_example::Window;

const SCALE: f64 = 100.0;
const RED: Color = Color::from_rgb8(225, 50, 56);
const INK: Color = Color::from_rgb8(36, 36, 36);

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    let radius = signal(3.0);
    let area = radius.map(|r| PI * r * r);
    // Tabular figures keep changing digits from jittering their neighbours.
    let text_style = TextStyle::new()
        .font_size(32.0)
        .align(TextAlign::Center)
        .tabular_numbers(true);

    // Inline calculations retain their source without borrowing the scene.
    scene.add(Circle::new(radius.map(|r| r * SCALE)).fill(RED));

    scene.add(
        Line::new((0.0, 0.0), radius.map(|r| (r * SCALE, 0.0)))
            .line_dash([20.0, 20.0])
            // Tips are drawn in the line's colour.
            .start_tip(LineTip::rounded_triangle(
                24.0, FRAC_PI_3, 2.0,
            ))
            .end_tip(LineTip::rounded_triangle(24.0, FRAC_PI_3, 2.0))
            .end_offset(8.0)
            .stroke(INK, 8.0),
    );

    // Labels are top-anchored with a 20px inset. Negative y moves downward.
    scene.add(
        Text::new(radius.map(|r| format!("r = {r:.2}").into()))
            .style(&text_style)
            .position(radius.map(|r| (r * SCALE / 2.0, -20.0)))
            .fill(INK),
    );

    scene.add(
        Text::new(area.map(|a| format!("A = {a:.2}").into()))
            .style(&text_style)
            .position(radius.map(|r| (0.0, -r * SCALE - 20.0)))
            .fill(RED),
    );

    // Motion Canvas's default signal tween easing is cubic in/out.
    scene.defaults(s(2), ease::cubic::ease_in_out);
    scene.compile([
        radius.to(4.0),
        wait(ms(100)),
        radius.to(3.0),
        wait(s(1)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    let animation = build_animation();

    Window::new(
        "MotionGfx | Radius and area signals",
        (1280.0, 1000.0),
    )
    .run(animation)
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
