use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::{
    Camera, Chevron, Circle, Fillable, Handle, Line, Path, Rectangle,
    Scene, Text, TextSelectionHandle, Triangle,
};
use scenery_motiongfx::{
    AnimationErrorKind, CompileError, all, wait,
};
use std::mem::{needs_drop, size_of, size_of_val};

#[test]
fn generated_fields_keep_their_original_motiongfx_keys() {
    use motiongfx::path;
    use scenery_motiongfx::canvas::{
        Color, Group, NodeId, TextSelection, fields,
    };
    use scenery_motiongfx::{DeferredTarget, Field, Target};

    // Builder writes and handwritten animation steps still use these paths.
    assert_eq!(
        fields::node::opacity::Marker::path().field.untyped(),
        path!(f64).field.untyped()
    );
    assert_eq!(
        fields::text_selection::fill::Marker::path().field.untyped(),
        path!(Color).field.untyped()
    );
    assert_eq!(
        fields::text_selection::position_x::Marker::path()
            .field
            .untyped(),
        path!(TextSelection.transform.position.x).field.untyped()
    );
    // A group's optional storage, each with its own root type.
    assert_eq!(
        fields::group::clip_top_left_radius::Marker::path()
            .field
            .untyped(),
        path!(scenery_2d::Clip.radii.top_left).field.untyped()
    );
    assert_eq!(
        fields::group::mask_feather::Marker::path().field.untyped(),
        path!(scenery_2d::Mask.feather).field.untyped()
    );
    assert_eq!(
        fields::group::clip_path::Marker::path().field.untyped(),
        path!(scenery_2d::ClipPath.path).field.untyped()
    );
    // Builders pass direct getters as functions, so they take their handle
    // by value; a shared field's subject is the node, not its typed ID.
    let _: fn(
        Handle<Circle>,
    )
        -> Target<NodeId, fields::node::position_x::Marker> =
        Handle::position_x;
    let _: fn(
        Handle<Group>,
    )
        -> Target<NodeId, fields::group::mask_rect::Marker> =
        Handle::mask_rect;
    let _: fn(
        &TextSelectionHandle,
    ) -> DeferredTarget<
        TextSelectionHandle,
        fields::text_selection::position_x::Marker,
    > = TextSelectionHandle::position_x;
}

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
    assert_eq!(size_of::<Handle<Camera>>(), id);
    // A selection carries its query inline. Accessing a field must
    // add no storage beyond that query and its caller location.
    let part = text.select_range(0..1);
    assert_eq!(
        size_of_val(&part.opacity()),
        size_of::<TextSelectionHandle>()
    );
    assert_eq!(
        size_of_val(&part.fill()),
        size_of::<TextSelectionHandle>()
    );
}

/// A clip's four radii include each corner; a clip's rectangle
/// and the mask's don't, though both are a group's `rect`.
#[test]
fn a_clips_radii_replace_their_corners_but_not_other_storage() {
    use scenery_motiongfx::canvas::{
        Group, Mask, Rect, RoundedRectRadii,
    };
    let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
    let mut scene = Scene::new();
    let group =
        scene.add(Group::new().clip(rect).mask(Mask::rect(rect)));
    let result = scene.try_compile([
        all([
            group.clip().to(rect),
            group.mask_rect().to(rect),
            group.clip_top_left_radius().to(1.0),
            group.clip_top_right_radius().to(2.0),
        ]),
        all([
            group.clip_bottom_left_radius().to(4.0),
            group.clip_radius().to(RoundedRectRadii::from(3.0)),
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

#[test]
fn immediate_helpers_preserve_timeline_time_and_backward_seeks() {
    use scenery_motiongfx::canvas::{Text, colors};
    let mut scene = Scene::new();
    let label = scene.add(Text::new("Start"));
    let mut compiled = scene.compile([
        wait(ms(100)),
        label.set_content("Done"),
        label.set_fill(colors::ORANGE),
        wait(ms(100)),
    ]);
    assert_eq!(compiled.duration(), ms(200));
    for (time, content, fill) in [
        (0, "Start", colors::WHITE),
        (150, "Done", colors::ORANGE),
        (0, "Start", colors::WHITE),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[label.content()].as_ref(), content);
        assert_eq!(compiled[label.fill()], fill);
    }
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(1.0));
    let compiled = scene.compile([dot.fill_to(colors::ORANGE)]);
    assert_eq!(compiled.duration(), motiongfx::prelude::s(1));
}

#[test]
fn compact_fields_remain_sources_and_general_property_targets() {
    let mut scene = Scene::new();
    let a = scene.add(Circle::new(10.0));
    let b = scene.add(Circle::new(a.radius()).position(a.position()));
    scene.defaults(ms(1000), ease::linear);
    let mut compiled = scene.compile([all([
        a.radius().to(20.0),
        a.position_x().to(100.0),
    ])]);
    for (time, radius, x) in
        [(500, 15.0, 50.0), (1000, 20.0, 100.0), (0, 10.0, 0.0)]
    {
        compiled.sample(ms(time));
        assert_eq!(compiled[b.radius()], radius);
        assert_eq!(compiled[b.position_x()], x);
    }
}

/// Of a whole point and one of its axes that start together, the later one
/// wins: an axis takes its part, and the point would leave nothing of an
/// axis, which is a mistake.
#[test]
fn an_axis_takes_its_part_of_a_position_that_would_replace_it() {
    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    let mut compiled = scene.compile([all([
        dot.position().to_xy(1.0, 1.0),
        dot.position_x().to(3.0),
    ])]);
    compiled.sample(compiled.duration());
    assert_eq!(compiled[dot.position()], (3.0, 1.0).into());

    let mut scene = Scene::new();
    let dot = scene.add(Circle::new(2.0));
    let result = scene.try_compile([
        all([dot.position_x().to(10.0), dot.position_y().to(5.0)]),
        all([
            dot.position_x().to(3.0),
            dot.position().to_xy(1.0, 1.0),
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
