//! Adding objects under others: one, several, nested, and placed in one
//! step.
use motiongfx::prelude::*;
use scenery_motiongfx::canvas::prelude::*;

#[test]
fn children_are_added_under_their_parent_with_their_placement() {
    let mut scene = Scene::new();
    let row = scene.add(Group::new().position((100.0, 0.0)));
    let [a, b] = scene.add_children(
        row,
        [
            Circle::new(4.0).position((-10.0, 0.0)),
            Circle::new(4.0).position((10.0, 0.0)).opacity(0.5),
        ],
    );
    let (bar, label) = scene.add_children(
        row,
        (Rectangle::new(4.0, 20.0).rotation(0.25), Text::new("a")),
    );
    let dot = scene.add_child(bar, Circle::new(1.0).scale(2.0));

    let mut compiled =
        scene.compile([row.position_x().to(0.0).over(s(1))]);
    compiled.sample(s(1));
    assert_eq!(compiled[a.position()], Point::new(-10.0, 0.0));
    assert_eq!(compiled[b.opacity()], 0.5);
    assert_eq!(compiled[bar.rotation()], 0.25);
    assert_eq!(compiled[dot.scale()], 2.0);

    let mut world = compiled.model().clone();
    world.update();
    let at = |id: scenery_2d::NodeId| {
        world.world_transform(id).unwrap() * Point::ZERO
    };
    // The row moved to the origin, taking its children with it.
    assert_eq!(at(a.into()), Point::new(-10.0, 0.0));
    assert_eq!(world.parent(label), Some(row.into()));
    assert_eq!(world.parent(dot), Some(bar.into()));
}

#[test]
fn a_child_follows_a_signal_like_any_object() {
    let offset = signal(0.0);
    let mut scene = Scene::new();
    let parent = scene.add(Circle::new(10.0));
    let child = scene.add_child(
        parent,
        Circle::new(2.0).position(offset.map(|x| (x, 0.0))),
    );
    let mut compiled = scene
        .compile([offset.to(20.0).over(s(1)).ease(ease::linear)]);
    compiled.sample(ms(500));
    assert_eq!(compiled[child.position_x()], 10.0);
}

#[test]
#[should_panic(expected = "the camera cannot be a child")]
fn the_camera_cannot_be_a_child() {
    let mut scene = Scene::new();
    let parent = scene.add(Group::new());
    scene.add_child(parent, Camera::new());
}
