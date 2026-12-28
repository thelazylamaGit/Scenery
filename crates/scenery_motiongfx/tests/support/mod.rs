//! The scene the ways of authoring are compared on, and what its frames
//! hold. The example `radius_area`, written with closures; also included
//! by the scripting crates' tests.
use std::f64::consts::{FRAC_PI_3, PI};

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::PaintedScene;
use scenery_motiongfx::canvas::prelude::*;
use scenery_render::{DisplayList, Movie, View};

#[path = "../../../../examples/scenery_examples/examples/support/close.rs"]
mod close;
#[expect(dead_code, reason = "frames are compared, not hashed")]
#[path = "../../../../examples/scenery_examples/examples/support/fingerprint.rs"]
mod fingerprint;

pub const SCALE: f64 = 100.0;
pub const RED: Color = Color::from_rgb8(225, 50, 56);
pub const INK: Color = Color::from_rgb8(36, 36, 36);

pub fn with_closures() -> CompiledScene {
    let mut scene = Scene::new();
    let radius = signal(3.0);
    let area = radius.map(|r| PI * r * r);
    let text_style = TextStyle::new()
        .font_size(32.0)
        .align(TextAlign::Center)
        .tabular_numbers(true);

    scene.add(Circle::new(radius.map(|r| r * SCALE)).fill(RED));
    scene.add(
        Line::new((0.0, 0.0), radius.map(|r| (r * SCALE, 0.0)))
            .line_dash([20.0, 20.0])
            .start_tip(Tip::rounded_triangle(24.0, FRAC_PI_3, 2.0))
            .end_tip(Tip::rounded_triangle(24.0, FRAC_PI_3, 2.0))
            .end_offset(8.0)
            .stroke(INK, 8.0),
    );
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

    scene.defaults(s(2), ease::cubic::ease_in_out);
    scene.compile([
        radius.to(4.0),
        wait(ms(100)),
        radius.to(3.0),
        wait(s(1)),
    ])
}

/// What each frame's display list holds: forwards, then jumping back and
/// forth.
pub fn frames(scene: CompiledScene) -> Vec<String> {
    let mut movie = PaintedScene::new(scene);
    let end = movie.duration();
    let size = Size::new(1280.0, 720.0);
    let view = View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut list = DisplayList::new();
    (0..=96)
        .chain([14, 62, 4, 90, 38, 0, 76, 22, 96, 46, 45, 0])
        .map(|step| {
            list.clear();
            let _ = movie.update(end * step / 96);
            movie.paint(view, &mut list);
            assert!(!list.is_empty(), "frame {step} draws something");
            fingerprint::describe(&list)
        })
        .collect()
}

/// Check that two scenes paint the same frames but for rounding, and that
/// the frames differ from one another.
pub fn assert_same_frames(
    found: CompiledScene,
    expected: CompiledScene,
) {
    assert_eq!(found.duration(), expected.duration());
    let (found, expected) = (frames(found), frames(expected));
    assert!(expected[0] != expected[20], "the scene moves");
    for (found, expected) in found.iter().zip(&expected) {
        close::assert_close(found, expected);
    }
}
