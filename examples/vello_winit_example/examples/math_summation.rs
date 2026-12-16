//! Animate a typeset equation with the math feature.
use motiongfx::prelude::ms;
use scenery_motiongfx::canvas::{CompiledScene, prelude::*};
use vello_winit_example::Window;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    let base = r"1 + 2 + \cdots + n";
    let equation = scene.add(Math::latex(base).font_size(52.));
    scene.compile([
        wait(ms(400)),
        equation.fade_out().over(ms(300)),
        wait(ms(300)),
        equation.set_latex([base, r" = \frac{n(n+1)}{2}"].concat()),
        equation.opacity().to(1.).over(ms(300)),
        wait(ms(300)),
        equation.replace_all("n", "100").over(ms(900)),
        wait(ms(500)),
        equation.replace_all("100", "n").over(ms(900)),
        wait(ms(400)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("Math | summation", (1100., 500.))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
