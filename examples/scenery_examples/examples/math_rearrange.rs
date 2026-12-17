//! Animate a typeset equation with the math feature.
use scenery::prelude::*;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    let equation = scene.add(
        Math::latex(["a^2", "+", "b^2", "=", "c^2"])
            .font_size(96.)
            .color("b^2", YELLOW),
    );
    scene.compile([
        equation.fade_in().over(ms(500)),
        wait(ms(400)),
        equation
            .morph_to(["a^2", "=", "c^2", "-", "b^2"])
            .over(ms(1200)),
        wait(ms(1000)),
    ])
}

fn main() -> Result<(), RunError> {
    Window::new("Math | rearrange", (1100., 500.))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
