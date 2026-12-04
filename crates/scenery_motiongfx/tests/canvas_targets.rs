use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::{
    Camera, Chevron, Circle, Handle, Line, Path, Rectangle, Scene,
    Text, TextSelectionHandle, Triangle,
};
use scenery_motiongfx::{
    AnimationErrorKind, CompileError, all, wait,
};
use std::mem::{needs_drop, size_of, size_of_val};

#[test]
fn built_in_targets_store_only_object_ids() {
    // An ID is a 32-bit slot index and a 32-bit generation.
    let id = size_of::<u64>();
    assert_eq!(
        size_of::<
            scenery_motiongfx::canvas::fields::text::fill::Marker,
        >(),
        0
    );
    let text = Scene::new().add(Text::new(""));
    assert_eq!(size_of_val(&text.opacity()), id);
    assert_eq!(size_of_val(&text.fill()), id);
    assert!(!needs_drop::<Handle<Text>>());
    assert_eq!(size_of::<Handle<Text>>(), id);
    assert_eq!(size_of::<Handle<Circle>>(), id);
    assert_eq!(size_of::<Handle<Rectangle>>(), id);
    assert_eq!(size_of::<Handle<Line>>(), id);
    assert_eq!(size_of::<Handle<Path>>(), id);
    assert_eq!(size_of::<Handle<Triangle>>(), id);
    assert_eq!(size_of::<Handle<Chevron>>(), id);
    assert_eq!(size_of::<Handle<Camera>>(), 0);
    assert_eq!(
        size_of::<TextSelectionHandle>(),
        2 * size_of::<usize>()
    );
}

#[test]
fn immediate_helpers_preserve_timeline_time_and_backward_seeks() {
    use scenery_motiongfx::canvas::{Text, colors};
    let mut scene = Scene::new();
    let label = scene.add(Text::new("Start"));
    let mut animation = scene.compile([
        wait(ms(100)),
        label.set_content("Done"),
        label.set_fill(colors::ORANGE),
        wait(ms(100)),
    ]);
    assert_eq!(animation.duration(), ms(200));
    for (time, content, fill) in [
        (0, "Start", colors::WHITE),
        (150, "Done", colors::ORANGE),
        (0, "Start", colors::WHITE),
    ] {
        animation.sample(ms(time));
        assert_eq!(animation.get(label).content.as_ref(), content);
        assert_eq!(animation.get(label).fill, fill);
    }
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(1.0));
    let animation = scene.compile([dot.fill_to(colors::ORANGE)]);
    assert_eq!(animation.duration(), motiongfx::prelude::s(1));
}

#[test]
fn compact_fields_remain_sources_and_general_property_targets() {
    let mut scene = Scene::new();
    let a = scene.add(Circle::new(10.0));
    let b = scene.add(Circle::new(a.radius()).position(a.position()));
    scene.defaults(ms(1000), ease::linear);
    let mut animation = scene.compile([all([
        a.radius().to(20.0),
        a.position_x().to(100.0),
    ])]);
    for (time, radius, x) in
        [(500, 15.0, 50.0), (1000, 20.0, 100.0), (0, 10.0, 0.0)]
    {
        animation.sample(ms(time));
        assert_eq!(animation.get(b).radius, radius);
        assert_eq!(
            animation.model().transform(b).unwrap().position.x,
            x
        );
    }
}

/// A whole point and one of its axes write the same field, so animating
/// both at once is an overlap; separate axes are not.
#[test]
fn position_and_its_axis_overlap_but_separate_axes_do_not() {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    let result = scene.try_compile([
        all([dot.position_x().to(10.0), dot.position_y().to(5.0)]),
        all([
            dot.position().to_xy(1.0, 1.0),
            dot.position_x().to(3.0),
        ]),
    ]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected an overlap error");
    };
    assert!(matches!(
        errors[..],
        [scenery_motiongfx::AnimationError {
            kind: AnimationErrorKind::Overlap { .. },
            ..
        }]
    ));
}
