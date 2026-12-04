use motiongfx::prelude::{ms, s};
use scenery_motiongfx::canvas::{
    Animation, Circle, Color, Point, Scene, Text,
};
use scenery_motiongfx::{
    AnimationError, AnimationErrorKind, CompileError, Spring, all,
    signal, wait,
};

#[test]
fn properties_positions_and_signals_use_core_spring_sampling() {
    let cases: [Spring; 2] = [
        Spring::visual(ms(500)).bounce(0.5).into(),
        Spring::timed(ms(500)).bounce(0.5).into(),
    ];
    for settings in cases {
        let curve = settings.prepare().unwrap();
        let root = signal(2.0);
        let mut scene = Scene::new();
        let a = scene.add(Circle::new(&root));
        let b = scene.add(Circle::new(3.0));
        let mut animation = scene
            .try_compile([
                all([
                    root.to(12.0).spring(settings),
                    b.position().to_xy(100.0, 50.0).spring(settings),
                ]),
                wait(s(1)),
            ])
            .unwrap();
        assert_eq!(animation.duration(), curve.duration() + s(1));
        for time in [ms(250), curve.duration(), ms(100), ms(0)] {
            animation.sample(time);
            let amount = curve.sample(time).position;
            assert!(
                (animation.get(a).radius - (2.0 + 10.0 * amount))
                    .abs()
                    < 0.0001
            );
            let expected = Point::new(amount * 100.0, amount * 50.0);
            assert!(
                animation
                    .model()
                    .transform(b)
                    .unwrap()
                    .position
                    .distance(expected)
                    < 0.0001
            );
        }
    }
}

#[test]
fn checked_preparation_reports_invalid_spring_options() {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    let Err(CompileError::Animation(errors)) =
        scene.try_compile([dot
            .position_x()
            .to(100.0)
            .spring(Spring::physical().mass(-1.0))])
    else {
        panic!("invalid spring settings must be reported");
    };
    assert!(matches!(
        errors[..],
        [AnimationError {
            kind: AnimationErrorKind::Spring(_),
            ..
        }]
    ));
    assert!(errors[0].location.file().ends_with("canvas_springs.rs"));
}

#[test]
fn relative_helpers_use_spring_timing_and_preserve_action_start_values()
 {
    let settings: Spring = Spring::timed(ms(500)).bounce(0.4).into();
    let curve = settings.prepare().unwrap();
    let mut scene = Scene::new();
    let dot = scene.add(
        Circle::new(2.0)
            .position((20.0, -10.0))
            .scale(2.0)
            .rotation(0.2),
    );
    let mut animation = scene.compile([all([
        dot.shift(100.0, 50.0).spring(settings),
        dot.scale_by(0.5).spring(settings),
        dot.rotate(0.4).spring(settings),
    ])]);
    assert_eq!(animation.duration(), curve.duration());
    for time in [ms(0), ms(250), ms(500), ms(100), ms(0)] {
        animation.sample(time);
        let amount = curve.sample(time).position;
        let state = *animation.model().transform(dot).unwrap();
        assert!(
            state.position.distance(Point::new(
                20.0 + 100.0 * amount,
                -10.0 + 50.0 * amount
            )) < 1e-4
        );
        assert!((state.scale - (2.0 - amount)).abs() < 1e-4);
        assert!((state.rotation - (0.2 + 0.4 * amount)).abs() < 1e-4);
    }
}

/// Colours can spring. Channels overshoot past the target (rendering
/// saturates them), and the spring settles exactly on the target.
#[test]
fn colors_can_spring_overshoot_and_settle() {
    let spring = Spring::timed(ms(500)).bounce(0.6);
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0).fill(Color::BLACK));
    let mut animation =
        scene.compile([dot.fill_to(Color::WHITE).spring(spring)]);
    let mut peak = 0.0_f32;
    for time in 0..=500 {
        animation.sample(ms(time));
        peak = peak.max(animation.get(dot).fill.components[0]);
    }
    assert!(
        peak > 1.0,
        "red channel should overshoot, peaked at {peak}"
    );
    assert_eq!(animation.get(dot).fill, Color::WHITE);
}

#[test]
fn handle_helpers_report_the_callers_location() {
    let mut scene = Scene::new();
    let text = scene.add(Text::new("a"));
    let line = line!();
    let result = scene.try_compile([
        text.content().to("b").spring(Spring::physical()),
        text.shift(1.0, 0.0).spring(Spring::physical().mass(-1.0)),
    ]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected animation errors");
    };
    assert!(matches!(
        errors[..],
        [
            AnimationError {
                kind: AnimationErrorKind::DiscreteSpring,
                ..
            },
            AnimationError {
                kind: AnimationErrorKind::Spring(_),
                ..
            },
        ]
    ));
    for (offset, error) in (2..).zip(&errors) {
        assert!(error.location.file().ends_with("canvas_springs.rs"));
        assert_eq!(error.location.line(), line + offset);
    }
}

#[test]
#[should_panic(expected = "a spring sets its own timing")]
fn springing_an_instant_change_panics() {
    let mut scene = Scene::new();
    let text = scene.add(Text::new("a"));
    let _: Animation =
        text.set_content("b").spring(Spring::physical());
}
