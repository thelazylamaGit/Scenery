//! Changing a row's children: a card is inserted, moved and removed, and
//! its siblings move out of its way each time (FLIP), as in Motion
//! Canvas's `insert` and `remove`.
//!
//! - **Insert.** The blue card is put second: it scales in where it lands
//!   while the cards after it move right.
//! - **Gap.** The row's gap widens, which animates as an input: layout
//!   runs again every frame.
//! - **Move.** The blue card moves to fourth, and the cards it passes
//!   move left to make room.
//! - **Remove.** The blue card leaves the row at once and shrinks where it
//!   was while the others close up; then the gap narrows again.

use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::Object;
use scenery_motiongfx::canvas::prelude::*;
use vello_winit_example::Window;

const BACKGROUND: Color = Color::from_rgb8(30, 30, 46);
const BLUE: Color = Color::from_rgb8(137, 180, 250);
/// The row's cards, by fill.
const PALETTE: [Color; 4] = [
    Color::from_rgb8(243, 139, 168),
    Color::from_rgb8(250, 179, 135),
    Color::from_rgb8(249, 226, 175),
    Color::from_rgb8(166, 227, 161),
];

fn card(fill: Color) -> Object<Rectangle> {
    Rectangle::new(90.0, 120.0).radius(12.0).fill(fill)
}

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    scene.defaults(ms(600), ease::cubic::ease_in_out);

    let group =
        scene.add(Group::new().flex_row().gap(20.0).padding(20.0));
    for fill in PALETTE {
        scene.add_to(group, card(fill));
    }
    // In the row from the start, but out of the scene until inserted.
    let extra = scene.add_to(group, card(BLUE).active(false));

    scene.compile([
        wait(ms(300)),
        group.insert(1, extra).over(ms(600)),
        wait(ms(200)),
        group.layout().gap().to(56.0).over(ms(600)),
        wait(ms(200)),
        group.move_child(extra, 3).over(ms(600)),
        wait(ms(200)),
        extra.remove().over(ms(600)),
        group.layout().gap().to(20.0).over(ms(600)),
        wait(ms(400)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("Scenery | Layout children", (900.0, 400.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}
