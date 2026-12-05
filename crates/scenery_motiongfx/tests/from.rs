//! `from`: entrances that start somewhere else and end where
//! the property is, on object fields, signals and text selections.

use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::{Circle, Scene, Text};
use scenery_motiongfx::{all, flow, signal, wait};

#[test]
fn a_field_holds_its_start_until_its_entrance() {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(10.0));
    scene.defaults(s(1), ease::linear);
    let mut compiled =
        scene.compile([wait(s(1)), dot.radius().from(0.0)]);
    for (time, radius) in
        [(ms(500), 0.0), (ms(1500), 5.0), (s(2), 10.0), (s(0), 0.0)]
    {
        compiled.sample(time);
        assert_eq!(compiled[dot.radius()], radius, "at {time:?}");
    }
}

#[test]
fn a_later_entrance_jumps_to_its_start() {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(10.0));
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene
        .compile([dot.radius().to(20.0), dot.radius().from(0.0)]);
    for (time, radius) in [
        (ms(500), 15.0),
        (ms(1500), 10.0),
        (s(2), 20.0),
        (s(0), 10.0),
    ] {
        compiled.sample(time);
        assert_eq!(compiled[dot.radius()], radius, "at {time:?}");
    }
}

#[test]
fn a_signal_flash_decays_from_its_start() {
    let glow = signal(0.0_f64);
    let mut scene = Scene::new();
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([glow.from(1.0)]);
    for (time, value) in [(ms(250), 0.75), (s(1), 0.0), (s(0), 1.0)] {
        compiled.sample(time);
        let sampled = *compiled.world().signal_value(&glow).unwrap();
        assert_eq!(sampled, value, "at {time:?}");
    }
}

#[test]
fn staggered_letters_wait_hidden_and_below_for_their_turn() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("abc"));
    let letters = title.letters(&scene);
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([flow(
        s(1),
        letters.iter().map(|letter| {
            all([
                letter.opacity().from(0.0),
                letter.position_y().from(-40.0),
            ])
        }),
    )]);
    // Forward from the start first: the waiting letters must already
    // be hidden without a seek back over their entrances.
    for (time, opacities, last_y) in [
        (ms(500), [0.5, 0.0, 0.0], -40.0),
        (ms(2500), [1.0, 1.0, 0.5], -20.0),
        (s(3), [1.0, 1.0, 1.0], 0.0),
        (ms(500), [0.5, 0.0, 0.0], -40.0),
    ] {
        compiled.sample(time);
        let selections = compiled[title].selections();
        let sampled: Vec<f64> =
            selections.iter().map(|part| part.opacity).collect();
        assert_eq!(sampled, opacities, "at {time:?}");
        assert_eq!(
            selections[2].transform.position.y, last_y,
            "at {time:?}"
        );
    }
}

#[test]
fn a_return_after_an_entrance_goes_back_to_the_value_before_it() {
    // Grow to 30, enter again from 0, then return: to 30, from before
    // the entrance, not to its start.
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(10.0));
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([
        dot.radius().to(30.0),
        dot.radius().from(0.0).back(),
    ]);
    for (time, radius) in
        [(ms(1500), 15.0), (s(3), 30.0), (s(0), 10.0)]
    {
        compiled.sample(time);
        assert_eq!(compiled[dot.radius()], radius, "at {time:?}");
    }
}
