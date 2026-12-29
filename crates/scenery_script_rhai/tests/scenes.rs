//! Scripts that work: the example, and how the API reads in Rhai.
use scenery_script_rhai::run;

#[path = "../../scenery_motiongfx/tests/support/mod.rs"]
mod support;

const RADIUS_AREA: &str = include_str!(
    "../../../examples/scenery_examples/examples/radius_area.rhai"
);

#[test]
fn radius_area_paints_the_same_frames_as_rust() {
    let scene = run("radius_area.rhai", RADIUS_AREA)
        .unwrap_or_else(|error| panic!("{error}"));
    support::assert_same_frames(scene, support::with_closures());
}

/// A scene with one circle, whose radius is what `lines` leaves in `x`.
/// The signal `r` goes from 1 to 3.
fn frames(lines: &str) -> Vec<String> {
    let source = format!(
        "let scene = scene(); let r = signal(1); let x = r; {lines};
         scene.add(circle(x).fill(rgb(1, 2, 3)));
         scene.compile([r.to(3).over(s(1)).ease(ease::linear)]);"
    );
    let scene = run("test.rhai", &source)
        .unwrap_or_else(|error| panic!("{error} in {lines}"));
    support::frames(scene)
}

#[test]
fn every_way_to_calculate_gives_the_same() {
    let expected = frames("x = r * 2 + 1");
    for lines in [
        "x = 1 + 2.0 * r",
        "x = add(mul(r, 2), 1)",
        "x = r.map(|x| x * 2 + 1)",
        "const TWO = 2; x = r.map(|x| x * TWO + 1)",
        "fn grow(x) { x * 2 + 1 } x = grow(r)",
        "x *= 2; x += 1",
        "x = -(-r * 2 - 1)",
        "for i in 0..1 { x = x * 2 + 1; }",
        "let point = signal([1, 1]); x = r * 2 + 1",
        "let captured = || r; x = r * 2 + 1",
        "x = select(r > 100, 0, r * 2 + 1)",
        "x = select(r > 0 , r * 2 + 1, 0)",
        "x = select(and(r > 0, r <= 3), r * 2 + 1, 0)",
        "x = [1].map(|one| r * 2 + one)[0]",
    ] {
        assert_eq!(frames(lines), expected, "{lines}");
    }
}

#[test]
fn constants_and_shared_values_have_methods() {
    let source = "const scene = scene(); const r = signal(1);
        const dot = circle(r);
        const later = || r;
        scene.add(dot.fill(rgb(1, 2, 3)));
        scene.add(dot.position([10, 0]).fill(rgb(3, 2, 1)));
        const grow = r.to(2);
        scene.compile([grow.over(s(1)).over(s(3))]);";
    let scene = run("test.rhai", source)
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(scene.duration().as_secs(), 3);
}

#[test]
fn properties_animate_and_are_followed_like_signals() {
    let frames = |lines: &str| {
        let source = format!(
            "let scene = scene(); {lines}
             scene.compile([x.to(3).over(s(1)).ease(ease::linear)]);"
        );
        let scene = run("test.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {lines}"));
        support::frames(scene)
    };
    let expected = frames(
        "let x = signal(1);
         scene.add(circle(x)); scene.add(circle(x * 2));",
    );
    for lines in [
        "let dot = scene.add(circle(1)); let x = dot.radius;
         scene.add(circle(x * 2));",
        "const dot = scene.add(circle(1));
         scene.add(circle(dot.radius * 2)); let x = dot.radius;",
        "let dot = scene.add(circle(1)); let get = || dot.radius;
         scene.add(circle(get.call() * 2)); let x = get.call();",
    ] {
        assert_eq!(frames(lines), expected, "{lines}");
    }
}

#[test]
fn objects_are_added_by_name_or_in_lists() {
    let frames = |lines: &str| {
        let source = format!(
            "let scene = scene(); {lines}
             scene.compile([moves.over(s(1)).ease(ease::linear)]);"
        );
        let scene = run("test.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {lines}"));
        support::frames(scene)
    };
    let expected = frames(
        "let a = scene.add(circle(1)); let b = scene.add(circle(2));
         let moves = all([a.radius.to(5), b.radius.to(6)]);",
    );
    for lines in [
        "let a = circle(1); let b = circle(2); scene.add([a, b]);
         let moves = all([a.radius.to(5), b.radius.to(6)]);",
        "let a = circle(1); scene.add(a); let b = scene.add(circle(2));
         let moves = all([a.radius.to(5), b.radius.to(6)]);",
        "let added = scene.add([circle(1), circle(2)]);
         let moves = all([added[0].radius.to(5), added[1].radius.to(6)]);",
        "let dots = scene.add([1, 2].map(|r| circle(r)));
         let moves = all(dots.map(|dot, i| dot.radius.to(5 + i)));",
    ] {
        assert_eq!(frames(lines), expected, "{lines}");
    }
}

#[test]
fn parts_of_points_animate_and_are_followed() {
    let frames = |lines: &str| {
        let source = format!(
            "let scene = scene(); {lines}
             scene.add(circle(5).position([y * 2, 0]));
             scene.compile([change.over(s(1)).ease(ease::linear)]);"
        );
        let scene = run("test.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {lines}"));
        support::frames(scene)
    };
    let expected = frames(
        "let y = signal(1); let change = y.to(3);
         scene.add(circle(5).position([4, y]));",
    );
    for lines in [
        "let dot = scene.add(circle(5).position([4, 1]));
         let y = dot.position.y; let change = dot.position.y.to(3);",
        "let dot = scene.add(circle(5).position([4, 1]));
         let y = dot.position.y; let change = dot.position.to([4, 3]);",
        "let point = signal([4, 1]); scene.add(circle(5).position(point));
         let y = point.y; let change = point.to([4, 3]);",
        "let half = signal([2, 0.5]);
         scene.add(circle(5).position(half * 2));
         let y = (half * 2).y; let change = half.to([2, 1.5]);",
    ] {
        assert_eq!(frames(lines), expected, "{lines}");
    }
}

/// Each spring is written as in Rust, and moves as it does there.
#[test]
fn springs_move_as_in_rust() {
    use motiongfx::prelude::ms;
    use scenery_motiongfx::Animate;
    use scenery_motiongfx::canvas::{Circle, Scene};
    use scenery_motiongfx::spring::{Spring, presets};

    let springs: [(&str, Spring); 6] = [
        ("presets::SMOOTH", presets::SMOOTH.into()),
        ("presets::SNAPPY", presets::SNAPPY.into()),
        ("presets::BOUNCY.bounce(0.6)", {
            presets::BOUNCY.bounce(0.6).into()
        }),
        ("Spring::timed(ms(500))", Spring::timed(ms(500)).into()),
        ("Spring::timed(ms(500)).bounce(0.4)", {
            Spring::timed(ms(500)).bounce(0.4).into()
        }),
        ("Spring::physical(170).bounce(-0.5)", {
            Spring::physical(170.0).bounce(-0.5).into()
        }),
    ];
    for (written, spring) in springs {
        let source = format!(
            "let scene = scene(); let dot = scene.add(circle(1));
             scene.compile([dot.radius.to(3).spring({written})]);"
        );
        let found = run("test.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {written}"));
        let mut scene = Scene::new();
        let dot = scene.add(Circle::new(1.0));
        let expected =
            scene.compile([dot.radius().to(3.0).spring(spring)]);
        support::assert_same_frames(found, expected);
    }
}

/// On one change, before or after its timing, and on a group.
#[test]
fn an_animation_takes_over_as_in_rust() {
    use motiongfx::prelude::{ms, s};
    use scenery_motiongfx::canvas::{Circle, Scene};
    use scenery_motiongfx::{Animate, all, spring::presets};

    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(1.0));
    let expected = support::frames(
        scene.compile([all([
            dot.radius().to(9.0).over(s(1)),
            dot.radius()
                .to(1.0)
                .spring(presets::SNAPPY)
                .delay(ms(200))
                .interrupt(),
        ])]),
    );
    for back in [
        "back.spring(presets::SNAPPY).interrupt()",
        "back.interrupt().spring(presets::SNAPPY)",
        "all([back.spring(presets::SNAPPY)]).interrupt()",
        "back.spring(presets::SNAPPY).interrupt().delay(ms(0))",
    ] {
        let source = format!(
            "let scene = scene(); let dot = scene.add(circle(1));
             let back = dot.radius.to(1);
             scene.compile([all([
                 dot.radius.to(9).over(s(1)),
                 chain([wait(ms(200)), {back}]),
             ])]);"
        );
        let scene = run("test.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {back}"));
        assert_eq!(support::frames(scene), expected, "{back}");
    }
}

/// Alone, interrupted, and as a group, whose return is one motion.
#[test]
fn what_an_animation_changes_goes_back_as_in_rust() {
    use motiongfx::prelude::ms;
    use scenery_motiongfx::canvas::{Circle, Scene};
    use scenery_motiongfx::{Animate, all, spring::presets};

    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(1.0));
    let flash = || {
        dot.radius()
            .to(9.0)
            .over(ms(40))
            .back()
            .over(ms(300))
            .interrupt()
    };
    let expected = scene.compile([
        all([flash(), flash().delay(ms(100))]),
        all([dot.radius().to(5.0), dot.position().to_xy(5.0, 5.0)])
            .over(ms(200))
            .back()
            .spring(presets::SNAPPY),
    ]);
    let found = run(
        "test.rhai",
        "let scene = scene(); let dot = scene.add(circle(1));
         let flash = dot.radius.to(9).over(ms(40)).back()
             .over(ms(300)).interrupt();
         scene.compile([
             all([flash, flash.delay(ms(100))]),
             all([dot.radius.to(5), dot.position.to([5, 5])])
                 .over(ms(200)).back().spring(presets::SNAPPY),
         ]);",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    support::assert_same_frames(found, expected);
}

#[test]
fn bounce_is_an_ease() {
    let source = "let scene = scene(); let r = signal(1);
        scene.add(circle(r));
        scene.compile([r.to(2).ease(ease::bounce::ease_out)]);";
    assert!(run("test.rhai", source).is_ok());
}

/// Rhai's own limit is lower in debug builds.
#[test]
fn long_chains_of_methods_and_sums_run() {
    let chain = ".position([0, 0])".repeat(60);
    frames(&format!("circle(r){chain}"));
    frames(&format!("x = r{}", " + r".repeat(60)));
}

/// A text's own `+` and `print` still work on fixed values.
#[test]
fn fixed_values_are_rhais_own() {
    let source = "let scene = scene(); let r = signal(1);
        let n = 1 + 2;
        if n > 2 { scene.add(text(\"n = \" + n + `${sin(0)}`)); }
        scene.compile([r.to(2).over(s(1))]);";
    assert!(run("test.rhai", source).is_ok());
}
