//! Real-font text animated as a whole, word by word and letter by letter.
//! Selections refer to source text, not glyph indices; shaping stays cached
//! while fill, opacity, position, scale and rotation animate. Scrub
//! backwards to test it.

use motiongfx::prelude::{ms, s};
use scenery_motiongfx::canvas::{
    CompiledScene, FontWeight, Scene, Text, TextAlign, colors::*,
};
use scenery_motiongfx::{all, chain, flow, wait};
use vello_winit_example::Window;

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    // Fira Sans is embedded by default. Register other font files on the
    // renderer before using their family names; no OS font install is needed.
    let title = scene.add(
        Text::new("Make words move.")
            .font_size(72.0)
            .font_weight(FontWeight::BOLD)
            .align(TextAlign::Center)
            .position((0.0, 30.0)),
    );
    // Arrays of selections, split from the content above: 14 letters
    // (spaces left out) and 3 words. Letters inside a word move with it.
    let letters = title.letters(&scene);
    let words = title.words(&scene);
    let move_word = &words[2];

    scene.compile([
        // Hide every letter below its place, then raise them in one by
        // one.
        all(letters.iter().map(|letter| {
            all([
                letter.opacity().set(0.0),
                letter.position_y().set(-40.0),
            ])
        })),
        flow(
            ms(40),
            letters.iter().map(|letter| {
                all([
                    letter.opacity().to(1.0).over(ms(400)),
                    letter.position_y().to(0.0).over(ms(400)),
                ])
            }),
        ),
        // Each word in turn grows and turns orange.
        flow(
            ms(200),
            words.iter().map(|word| {
                all([
                    word.fill().to(ORANGE).over(ms(300)),
                    word.scale()
                        .to(1.2)
                        .over(ms(300))
                        .back()
                        .over(ms(300)),
                ])
            }),
        ),
        // "move" rocks side to side.
        chain([
            move_word.rotation().to(0.2).over(ms(150)),
            move_word.rotation().to(-0.2).over(ms(300)),
            move_word.rotation().to(0.0).over(ms(150)),
        ]),
        wait(s(1)),
        // The letters drop away, last first.
        flow(
            ms(30),
            letters.iter().rev().map(|letter| {
                all([
                    letter.opacity().to(0.0).over(ms(300)),
                    letter.position_y().offset(-40.0).over(ms(300)),
                ])
            }),
        ),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    let animation = build_animation();

    Window::new(
        "MotionGfx | Text by word and by letter",
        (1100.0, 500.0),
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
