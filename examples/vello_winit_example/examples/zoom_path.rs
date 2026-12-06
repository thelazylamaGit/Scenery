//! A camera-frame zoom along a D3-style path, driven by one ordinary signal.

use motiongfx::prelude::s;
use scenery_chart::{ZoomPath, ZoomView};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::{
    Camera, Circle, CompiledScene, Path, Point, Scene,
    colors::{BLUE, TRANSPARENT, YELLOW},
};
use scenery_motiongfx::{signal, wait};
use vello_winit_example::Window;

const CANVAS_WIDTH: f64 = 1200.0;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();

    // Map each Manim unit to 100 logical pixels. Positive y points up.
    scene.add(Circle::new(300.0).fill(TRANSPARENT).stroke(BLUE, 4.0));
    scene.add(
        Path::new([(-400.0, 300.0), (400.0, 300.0)])
            .stroke(YELLOW, 4.0),
    );

    let progress = signal(0.0);
    let path = ZoomPath::view(
        ZoomView {
            center: Point::ORIGIN,
            width: CANVAS_WIDTH,
        },
        ZoomView {
            center: Point::new(0.0, 300.0),
            width: 300.0,
        },
    );
    let view = progress.map(move |p| path.view_at(p));
    // The path moves the view's centre and width together. Camera scale
    // is visible width relative to the canvas: 1/4 size means 4x zoom.
    scene.add(
        Camera::new()
            .position(view.map(|view| view.center))
            .scale(view.map(|view| view.width / CANVAS_WIDTH)),
    );
    scene.compile([
        progress.to(1.0).over(s(2)),
        wait(s(1)),
        progress.to(0.0).over(s(2)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    let animation = build_animation();

    // The 800px-high canvas leaves room to see the full 600px circle.
    // Shared playback controls stay outside the animated camera view.
    Window::new("MotionGfx | Zoom path", (CANVAS_WIDTH, 800.0))
        .run(animation)
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
