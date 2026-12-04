//! Adding objects under others: one, several, nested, and placed in one
//! step.
use motiongfx::prelude::*;
use scenery_motiongfx::canvas::Painter;
use scenery_motiongfx::canvas::prelude::*;
use scenery_motiongfx::wait;
use scenery_render::Item;

#[test]
fn children_are_added_under_their_parent_with_their_placement() {
    let mut scene = Scene::new();
    let row = scene.add(Group::new().position((100.0, 0.0)));
    let [a, b] = scene.add_to(
        row,
        [
            Circle::new(4.0).position((-10.0, 0.0)),
            Circle::new(4.0).position((10.0, 0.0)).opacity(0.5),
        ],
    );
    let (bar, label) = scene.add_to(
        row,
        (Rectangle::new(4.0, 20.0).rotation(0.25), Text::new("a")),
    );
    let dot = scene.add_to(bar, Circle::new(1.0).scale(2.0));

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
    let child = scene.add_to(
        parent,
        Circle::new(2.0).position(offset.map(|x| (x, 0.0))),
    );
    let mut compiled = scene
        .compile([offset.to(20.0).over(s(1)).ease(ease::linear)]);
    compiled.sample(ms(500));
    assert_eq!(compiled[child.position_x()], 10.0);
}

#[test]
fn a_camera_rides_with_its_parent() {
    let mut scene = Scene::new();
    let ship = scene.add(Circle::new(10.0));
    let camera =
        scene.add_to(ship, Camera::new().position((0.0, 20.0)));
    let mut compiled =
        scene.compile([ship.position_x().to(100.0).over(s(1))]);
    compiled.sample(s(1));
    let mut world = compiled.model().clone();
    world.update();
    assert_eq!(world.camera(), Some(camera.id()));
    let at = world.world_transform(camera).unwrap() * Point::ZERO;
    // World transforms point y down.
    assert_eq!(at, Point::new(100.0, -20.0));
}

/// What painting `compiled` at its current time draws, in order: each
/// circle's radius, and "rect" or "text" for the rest.
fn drawn(compiled: &mut CompiledScene) -> Vec<String> {
    let size = Size::new(400.0, 400.0);
    let view = scenery_render::View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut list = scenery_render::DisplayList::new();
    Painter::default().paint(compiled, view, &mut list);
    list.items()
        .map(|item| match item {
            Item::Circle { shape, .. } => shape.radius.to_string(),
            Item::Rect { .. } => "rect".to_owned(),
            Item::Glyphs { .. } => "text".to_owned(),
            _ => "other".to_owned(),
        })
        .collect()
}

#[test]
fn builder_children_are_added_under_their_object_in_order() {
    let radius = signal(1.0);
    let mut scene = Scene::new();
    let bar = scene.add(
        Rectangle::new(20.0, 80.0)
            .position((100.0, 0.0))
            .child(
                Text::new("42")
                    .position((0.0, 50.0))
                    .child(Circle::new(&radius)),
            )
            .child([Circle::new(2.0), Circle::new(3.0)]),
    );
    scene.add_to(bar, Circle::new(4.0));
    scene.add(Circle::new(5.0));
    let mut compiled = scene.compile([radius.to(1.5).over(s(1))]);
    compiled.sample(s(1));
    // Each object's children follow it, before what was added later.
    assert_eq!(
        drawn(&mut compiled),
        ["rect", "text", "1.5", "2", "3", "4", "5"]
    );
}

#[test]
fn a_cloned_object_adds_its_children_each_time() {
    let dot = Circle::new(5.0).child(Circle::new(1.0));
    let mut scene = Scene::new();
    scene.add([dot.clone(), dot]);
    let mut compiled = scene.compile([wait(ms(0))]);
    compiled.sample(ms(0));
    assert_eq!(drawn(&mut compiled), ["5", "1", "5", "1"]);
}

#[test]
fn objects_enter_and_exit_with_their_children_across_seeks() {
    let mut scene = Scene::new();
    let row = scene.add(Group::new());
    let bar = scene.add_to(
        row,
        Rectangle::new(4.0, 4.0)
            .active(false)
            .child(Circle::new(2.0)),
    );
    scene.add(Circle::new(1.0));
    // The row moves the whole time; the bar is in the scene from 1 s to
    // 3 s.
    let mut compiled = scene.compile([all([
        row.position_x().to(40.0).over(s(4)).ease(ease::linear),
        chain([
            wait(s(1)),
            bar.set_active(true),
            wait(s(2)),
            bar.set_active(false),
        ]),
    ])]);
    // Where the bar is drawn: it moved with the row while out.
    let bar_x = |compiled: &CompiledScene| {
        let mut world = compiled.model().clone();
        world.update();
        (world.world_transform(bar).unwrap() * Point::ZERO).x
    };
    assert_eq!(drawn(&mut compiled), ["1"]);
    compiled.sample(s(2));
    assert_eq!(drawn(&mut compiled), ["rect", "2", "1"]);
    assert_eq!(bar_x(&compiled), 20.0);
    compiled.sample(s(4));
    assert_eq!(drawn(&mut compiled), ["1"]);
    // Back into its lifetime, and back out before it.
    compiled.sample(ms(1500));
    assert_eq!(drawn(&mut compiled), ["rect", "2", "1"]);
    assert_eq!(bar_x(&compiled), 15.0);
    compiled.sample(ms(500));
    assert_eq!(drawn(&mut compiled), ["1"]);
}
