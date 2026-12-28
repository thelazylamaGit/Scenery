//! Box shadows: cards that lift as their stacked shadows soften and fall
//! further, a button pressed in from an outer shadow to an inset one, and
//! a ball lit by an inset highlight under a growing glow.

use motiongfx::prelude::{ease, ms};
use scenery::Window;
use scenery_motiongfx::canvas::prelude::*;

const BACKGROUND: Color = Color::from_rgb8(226, 230, 237);
const CARD: Color = Color::from_rgb8(250, 251, 253);
const BUTTON: Color = Color::from_rgb8(214, 219, 228);
const INK: Color = Color::from_rgb8(40, 46, 58);
const ACCENT: Color = Color::from_rgb8(255, 140, 66);

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    let shade = |alpha: f32| Color::BLACK.with_alpha(alpha);

    scene.add(
        Text::new("Box shadows")
            .font_size(56.0)
            .font_weight(FontWeight::BOLD)
            .fill(INK)
            .align(TextAlign::Center)
            .position((0.0, 230.0)),
    );

    // Three cards resting close to the page, each with two shadows, as
    // CSS stacks them: a tight one where it touches and a soft one around.
    let contact =
        Shadow::new(shade(0.2)).offset((0.0, -1.0)).blur(2.0);
    let ambient =
        Shadow::new(shade(0.12)).offset((0.0, -3.0)).blur(8.0);
    let lifted = Shadow::new(shade(0.22))
        .offset((0.0, -18.0))
        .blur(36.0)
        .spread(-4.0);
    let cards = [-300.0, 0.0, 300.0].map(|x| {
        scene.add(
            Rectangle::new(240.0, 150.0)
                .radius(18.0)
                .fill(CARD)
                .position((x, 50.0))
                .shadow([contact, ambient]),
        )
    });

    // A pill button lit from above: raised by an outer shadow, with a
    // highlight inside its top edge (an inset shadow falls away from its
    // offset, so a downward one lights the top). Pressing it drops the
    // raise and the highlight, and darkens the inside of its top edge: an
    // inset shadow kept transparent until then.
    let button = scene.add(
        Rectangle::new(200.0, 64.0)
            .radius(32.0)
            .fill(BUTTON)
            .position((-180.0, -170.0))
            .shadow([
                Shadow::new(shade(0.22))
                    .offset((0.0, -6.0))
                    .blur(14.0),
                Shadow::new(Color::WHITE.with_alpha(0.7))
                    .offset((0.0, -2.0))
                    .blur(2.0)
                    .inset(),
                Shadow::NONE.inset(),
            ]),
    );

    // A ball lit from above: a pale inset shadow falls on its upper rim.
    // Later it glows, as a shadow kept transparent until then grows in
    // its own colour.
    let ball = scene.add(
        Circle::new(56.0)
            .fill(ACCENT)
            .position((200.0, -170.0))
            .shadow([
                Shadow::NONE,
                Shadow::new(Color::WHITE.with_alpha(0.55))
                    .offset((0.0, -10.0))
                    .blur(18.0)
                    .inset(),
            ]),
    );

    // A card lifts: its contact shadow fades and its soft one falls
    // further and spreads out, then both settle back.
    let lift = |card: Handle<Rectangle>| {
        chain([
            all([
                card.shadow(0).color().to(shade(0.0)).over(ms(500)),
                card.shadow(1).to(lifted).over(ms(500)),
                card.position_y().to(62.0).over(ms(500)),
            ])
            .ease(ease::cubic::ease_out),
            wait(ms(300)),
            all([
                card.shadow(0).color().to(shade(0.2)).over(ms(400)),
                card.shadow(1).to(ambient).over(ms(400)),
                card.position_y().to(50.0).over(ms(400)),
            ])
            .ease(ease::cubic::ease_in_out),
        ])
    };

    scene.compile([
        chain(cards.map(lift)),
        all([
            button
                .shadow(0)
                .color()
                .to(Color::TRANSPARENT)
                .over(ms(250)),
            button
                .shadow(1)
                .color()
                .to(Color::WHITE.with_alpha(0.0))
                .over(ms(250)),
            button
                .shadow(2)
                .to(Shadow::new(shade(0.3))
                    .offset((0.0, -5.0))
                    .blur(10.0)
                    .inset())
                .over(ms(250)),
        ])
        .ease(ease::cubic::ease_out),
        wait(ms(400)),
        all([
            ball.shadow(0)
                .to(Shadow::new(ACCENT.with_alpha(0.8))
                    .blur(48.0)
                    .spread(6.0))
                .over(ms(900)),
            ball.shadow(1).blur().to(30.0).over(ms(900)),
        ])
        .ease(ease::cubic::ease_in_out),
    ])
}

fn main() -> Result<(), scenery::RunError> {
    fonts::register(FIRA_SANS_BOLD);
    Window::new("Scenery | Box shadows", (1100.0, 620.0))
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
