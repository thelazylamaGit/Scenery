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
//!
//! `insert` and `remove` change only the row; how the card enters and
//! leaves is the scene's own, here a `Pop` trait every object gets.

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

/// Entrances and exits that scale an object in and out about its centre:
/// a trait of this scene's own, implemented for every handle. Each takes
/// 600 ms with an ease-out-back overshoot unless the caller sets its own
/// `.over(..)` or `.ease(..)`, which replace these.
trait Pop {
    /// Insert into `container` at `index`, scaling up from nothing.
    fn pop_into<G: Layoutable>(
        self,
        container: Handle<G>,
        index: usize,
    ) -> Animation;
    /// Remove, scaling down to nothing while the others close up.
    fn pop_out(self) -> Animation;
}

impl<T: Node2d> Pop for Handle<T> {
    fn pop_into<G: Layoutable>(
        self,
        container: Handle<G>,
        index: usize,
    ) -> Animation {
        all([container.insert(index, self), self.scale().to(1.0)])
            .over(ms(600))
            .ease(ease::back::ease_out)
    }

    fn pop_out(self) -> Animation {
        all([self.remove(), self.scale().to(0.0)])
            .over(ms(600))
            .ease(ease::cubic::ease_in)
    }
}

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
    let extra =
        scene.add_to(group, card(BLUE).scale(0.0).active(false));

    scene.compile([
        wait(ms(300)),
        extra.pop_into(group, 1),
        wait(ms(200)),
        group.layout().gap().to(56.0).over(ms(600)),
        wait(ms(200)),
        group.move_child(extra, 3).over(ms(600)),
        wait(ms(200)),
        extra.pop_out(),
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
