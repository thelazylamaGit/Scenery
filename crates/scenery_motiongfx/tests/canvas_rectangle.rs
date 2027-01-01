use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::{
    Point, Rectangle, Scene, Size, Text, Vec2, anchor,
};
use scenery_motiongfx::{
    AnimationError, AnimationErrorKind, CompileError, all, signal,
    wait,
};

#[test]
fn width_and_height_animate_separately_but_size_replaces_them() {
    let mut scene = Scene::new();
    scene.defaults(s(1), ease::linear);
    let bar = scene.add(Rectangle::new(10.0, 20.0));
    let mut compiled = scene.compile([all([
        bar.height().to(60.0),
        bar.width().to(30.0),
    ])]);
    for (time, size) in [
        (500, Size::new(20.0, 40.0)),
        (1000, Size::new(30.0, 60.0)),
        (0, Size::new(10.0, 20.0)),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[bar.size()], size, "at {time}ms");
    }

    let mut scene = Scene::new();
    let bar = scene.add(Rectangle::new(10.0, 20.0));
    let result = scene.try_compile([all([
        bar.height().to(5.0),
        bar.size().to((1.0, 1.0)),
    ])]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected an overlap error");
    };
    assert!(matches!(
        errors[..],
        [AnimationError {
            kind: AnimationErrorKind::Overlap { .. },
            ..
        }]
    ));
}

#[test]
fn anchor_animates_and_follows_a_signal() {
    let mut scene = Scene::new();
    scene.defaults(s(1), ease::linear);
    let bar = scene.add(Rectangle::new(10.0, 10.0));
    let mut compiled =
        scene.compile([bar.anchor().to(anchor::BOTTOM_LEFT)]);
    for (time, anchor) in [
        (500, Vec2::new(-0.5, -0.5)),
        (1000, anchor::BOTTOM_LEFT),
        (0, anchor::CENTER),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[bar.anchor()], anchor, "at {time}ms");
    }

    let mut scene = Scene::new();
    scene.defaults(s(1), ease::linear);
    let side = signal(anchor::LEFT);
    let bar = scene.add(Rectangle::new(10.0, 10.0).anchor(&side));
    let mut compiled = scene.compile([side.to(anchor::RIGHT)]);
    for (time, anchor) in [
        (500, anchor::CENTER),
        (1000, anchor::RIGHT),
        (0, anchor::LEFT),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[bar.anchor()], anchor, "at {time}ms");
    }
}

#[test]
fn children_hang_off_the_anchor_point() {
    let mut scene = Scene::new();
    let bar = scene.add(
        Rectangle::new(10.0, 40.0)
            .anchor(anchor::BOTTOM)
            .position((100.0, 0.0)),
    );
    let label =
        scene.add_to(bar, Text::new("1").position((0.0, -10.0)));
    let mut compiled = scene.compile([wait(ms(0))]);
    compiled.sample(ms(0));
    let mut world = compiled.model().clone();
    world.update();
    // The bar's position is its bottom edge, so a child at the origin
    // sits there, not at the bar's centre 20 units higher. World
    // transforms flip y to point down.
    let origin = world.world_transform(bar).unwrap() * Point::ZERO;
    assert_eq!(origin, Point::new(100.0, 0.0));
    assert_eq!(compiled[label.position()], Point::new(0.0, -10.0));
}

#[test]
fn nested_setters_replace_only_the_exact_binding() {
    use scenery_motiongfx::canvas::Line;
    let mut scene = Scene::new();
    let size = signal(Size::new(21., 32.));
    let x = signal(4.);
    let y = signal(8.);
    let rect = scene.add(
        Rectangle::new(1., 2.)
            .size(&size)
            .width(9.)
            .radius(2.)
            .top_left_radius(&x)
            .top_left_radius(5.),
    );
    let line = scene.add(
        Line::new(Point::ZERO, Point::ZERO).start_x(&x).start_y(&y),
    );
    let other =
        scene.add(Rectangle::new(1., 2.).width(&x).size((10., 12.)));
    let mut compiled = scene.compile([x.to(7.).over(ms(100))]);
    for (time, value) in [(100, 7.), (0, 4.)] {
        compiled.sample(ms(time));
        assert_eq!(compiled[rect.size()], Size::new(21., 32.));
        assert_eq!(compiled[rect.top_left_radius()], 5.);
        assert_eq!(compiled[rect.bottom_right_radius()], 2.);
        assert_eq!(compiled[line.start()], Point::new(value, 8.));
        assert_eq!(compiled[other.size()], Size::new(value, 12.));
    }
}

#[test]
fn nested_setters_reject_competing_size_bindings() {
    let mut scene = Scene::new();
    let size = signal(Size::new(21., 32.));
    let width = signal(4.);
    scene.add(Rectangle::new(1., 2.).size(&size).width(&width));
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(
            scenery_motiongfx::BindingError::ConflictingWriters(_)
        ))
    ));
}
