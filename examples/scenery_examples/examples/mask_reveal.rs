//! Feathered masks: a title wiped in through a soft edge, then a hole
//! opened through a striped cover with an inverted, rounded mask.

use motiongfx::prelude::{ease, ms};
use scenery::Window;
use scenery_motiongfx::canvas::prelude::*;

const BACKGROUND: Color = Color::from_rgb8(14, 16, 22);
const INK: Color = Color::from_rgb8(236, 238, 242);
const STRIPE: Color = Color::from_rgb8(46, 52, 66);
const ACCENT: Color = Color::from_rgb8(255, 176, 59);

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);

    // Behind the cover: what the hole reveals.
    scene.add(
        Text::new("REVEAL")
            .font_size(150.0)
            .font_weight(FontWeight::BOLD)
            .fill(ACCENT)
            .align(TextAlign::Center)
            .position((0.0, -62.0)),
    );

    // A cover of stripes, with an inverted mask: it shows everything but
    // a rounded hole, which starts closed and opens by its expansion.
    let hole = Rect::new(-40.0, -190.0, 40.0, -110.0);
    let cover = scene.add(
        Group::new().mask(
            Mask::rounded_rect(hole, 40.0)
                .expansion(-40.0)
                .feather(Feather::new(24.0))
                .inverted(),
        ),
    );
    for i in -12..=12 {
        let x = f64::from(i) * 40.0;
        scene.add_to(
            cover,
            Rectangle::new(20.0, 280.0)
                .fill(STRIPE)
                .position((x, -150.0)),
        );
    }

    // A title wiped in left to right: the mask's rectangle grows from
    // nothing at the left, its leading edge softened over 120 units.
    let (left, right) = (-420.0, 420.0);
    let wipe = scene.add(
        Group::new().mask(
            Mask::rect(Rect::new(left, 0.0, left, 300.0))
                .feather(Feather::xy(120.0, 0.0)),
        ),
    );
    scene.add_to(
        wipe,
        Text::new("Feathered masks")
            .font_size(96.0)
            .fill(INK)
            .align(TextAlign::Center)
            .position((0.0, 150.0)),
    );

    scene.compile([
        wipe.mask_rect()
            .to(Rect::new(left - 120.0, 0.0, right + 120.0, 300.0))
            .over(ms(1400))
            .ease(ease::cubic::ease_in_out),
        all([
            cover
                .mask_expansion()
                .to(180.0)
                .over(ms(1600))
                .ease(ease::cubic::ease_out),
            cover
                .mask_feather()
                .to(Feather::new(72.0))
                .over(ms(1600)),
        ]),
        wait(ms(600)),
        wipe.mask_opacity().to(0.35).over(ms(600)),
    ])
}

fn main() -> Result<(), scenery::RunError> {
    fonts::register(FIRA_SANS_BOLD);
    Window::new("Scenery | Mask reveal", (1100.0, 620.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    fonts::register(FIRA_SANS_BOLD);
    headless::check(build_animation());
}
