//! Manim's MovingAround, using typed native property handles.
//! Objects are created once; `compile` runs the animations in order.

use motiongfx::{prelude::ease, time::ms};
use scenery_motiongfx::canvas::{
    CompiledScene, Rectangle, Scene,
    colors::{BLUE, ORANGE},
};
use scenery_motiongfx::canvas::{Filled, Transformable};
use vello_winit_example::Window;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();

    scene.defaults(ms(500), ease::cubic::ease_out);

    let square = scene.add(
        Rectangle::new(160.0, 160.0).fill(BLUE).stroke(BLUE, 4.0),
    );

    scene.compile([
        square.shift(-80.0, 0.0),
        square.fill_to(ORANGE),
        square.scale_by(0.3),
        square.rotate(0.4),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    let animation = build_animation();

    // Window size is separate from duration, which comes from the timeline.
    Window::new("MotionGfx | Moving square", (900.0, 540.0))
        .run(animation)
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
