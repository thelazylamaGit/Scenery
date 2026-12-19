//! Components build into one scene and keep ordinary, independently animatable handles.
use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::canvas::prelude::*;

struct Badge {
    root: Handle<Group>,
    dot: Handle<Circle>,
    label: Handle<Text>,
}

impl Badge {
    fn new() -> impl Component<Output = Self> {
        component(Group::new(), |scene, root| {
            let (dot, label) = scene.add((
                Circle::new(4.0).position((10.0, 0.0)),
                Text::new("Ready"),
            ));
            Self { root, dot, label }
        })
    }
}

#[test]
fn placement_and_sources_apply_to_the_root_and_seek_backwards() {
    let position = signal(Point::new(100.0, 20.0));
    let scale = signal(2.0);
    let rotation = signal(0.0);
    let opacity = signal(0.5);
    let mut scene = Scene::new();
    let badge = scene.add(
        Badge::new()
            .position(&position)
            .scale(&scale)
            .rotation(&rotation)
            .opacity(&opacity),
    );
    let direct = scene.add(
        Group::new()
            .position(&position)
            .scale(&scale)
            .rotation(&rotation)
            .opacity(&opacity),
    );
    let mut compiled = scene.compile([all([
        position.to((200.0, 40.0)).over(s(1)).ease(ease::linear),
        scale.to(3.0).over(s(1)).ease(ease::linear),
        rotation.to(0.5).over(s(1)).ease(ease::linear),
        opacity.to(0.0).over(s(1)).ease(ease::linear),
        badge.dot.radius().to(8.0).over(s(1)).ease(ease::linear),
    ])]);
    for time in [s(1), ms(500), ms(0)] {
        compiled.sample(time);
        assert_eq!(
            compiled[badge.root.position()],
            compiled[direct.position()]
        );
        assert_eq!(
            compiled[badge.root.scale()],
            compiled[direct.scale()]
        );
        assert_eq!(
            compiled[badge.root.rotation()],
            compiled[direct.rotation()]
        );
        assert_eq!(
            compiled[badge.root.opacity()],
            compiled[direct.opacity()]
        );
        let t = time.as_secs_f64();
        assert_eq!(
            compiled[badge.root.position()],
            Point::new(100.0 + 100.0 * t, 20.0 + 20.0 * t)
        );
        assert_eq!(compiled[badge.root.scale()], 2.0 + t);
        assert_eq!(compiled[badge.root.rotation()], 0.5 * t);
        assert_eq!(compiled[badge.root.opacity()], 0.5 * (1.0 - t));
        assert_eq!(compiled[badge.dot.radius()], 4.0 + 4.0 * t);
        assert_eq!(
            compiled[badge.dot.position()],
            Point::new(10.0, 0.0)
        );
    }
    assert_eq!(
        compiled.model().parent(badge.dot),
        Some(badge.root.into())
    );
    assert_eq!(
        compiled.model().parent(badge.label),
        Some(badge.root.into())
    );
    let mut world = compiled.model().clone();
    world.update();
    assert_eq!(
        world.world_transform(badge.dot).unwrap() * Point::ZERO,
        Point::new(120.0, -20.0)
    );
}

#[test]
fn nested_components_scope_adds_and_honor_explicit_parents() {
    let mut scene = Scene::new();
    let outside = scene.add(Group::new());
    let (root, inner, sibling, leaf) = scene.add_to(
        outside,
        component(Group::new(), |scene, root| {
            let inner = scene.add(Badge::new());
            let sibling = scene.add(Circle::new(1.0));
            let leaf = scene.add_to(inner.dot, Circle::new(2.0));
            (root, inner, sibling, leaf)
        }),
    );
    let unrelated = scene.add(Circle::new(3.0));
    let world = scene.model();
    assert_eq!(world.parent(root), Some(outside.into()));
    assert_eq!(world.parent(inner.root), Some(root.into()));
    assert_eq!(world.parent(inner.dot), Some(inner.root.into()));
    assert_eq!(world.parent(sibling), Some(root.into()));
    assert_eq!(world.parent(leaf), Some(inner.dot.into()));
    assert_eq!(world.parent(unrelated), None);
}

#[test]
fn a_shape_can_be_the_root_and_a_non_clone_capture_is_consumed_once()
{
    struct Name(String);
    impl Name {
        fn into_content(self) -> String {
            self.0
        }
    }
    let name = Name("owned label".to_owned());
    let description =
        component(Circle::new(5.0), move |scene, root| {
            let label = scene.add(Text::new(name.into_content()));
            (root, label)
        });
    let mut scene = Scene::new();
    let (root, label) = scene.add(description.position((30.0, 0.0)));
    assert_eq!(
        scene.model().len(),
        2,
        "no implicit group is inserted"
    );
    assert_eq!(scene.model().parent(root), None);
    assert_eq!(scene.model().parent(label), Some(root.into()));
    let compiled = scene.compile([]);
    assert_eq!(compiled[root.radius()], 5.0);
    assert_eq!(compiled[root.position()], Point::new(30.0, 0.0));
}

#[test]
fn cloned_descriptions_and_collections_build_independent_nodes() {
    let description = component(Group::new(), |scene, root| {
        let dots = scene.add([Circle::new(1.0), Circle::new(2.0)]);
        (root, dots)
    });
    let mut scene = Scene::new();
    let [(first, a), (second, b)] =
        scene.add([description.clone(), description]);
    assert_ne!(first, second);
    assert_ne!(a, b);
    for dot in a {
        assert_eq!(scene.model().parent(dot), Some(first.into()));
    }
    for dot in b {
        assert_eq!(scene.model().parent(dot), Some(second.into()));
    }
    let (third, _) = scene.add((Badge::new(), Circle::new(3.0)));
    assert_eq!(scene.model().parent(third.root), None);
}

#[test]
fn a_twelve_object_tuple_adds_every_object_under_one_parent() {
    let mut scene = Scene::new();
    let parent = scene.add(Group::new());
    let (a, b, c, d, e, f, g, h, i, j, k, l) = scene.add_to(
        parent,
        (
            Circle::new(1.0),
            Rectangle::new(1.0, 1.0),
            Line::new((0.0, 0.0), (1.0, 0.0)),
            Text::new("a"),
            Circle::new(2.0),
            Rectangle::new(2.0, 2.0),
            Line::new((0.0, 0.0), (2.0, 0.0)),
            Text::new("b"),
            Circle::new(3.0),
            Rectangle::new(3.0, 3.0),
            Line::new((0.0, 0.0), (3.0, 0.0)),
            Text::new("c"),
        ),
    );
    let ids: [scenery_motiongfx::canvas::NodeId; 12] = [
        a.into(),
        b.into(),
        c.into(),
        d.into(),
        e.into(),
        f.into(),
        g.into(),
        h.into(),
        i.into(),
        j.into(),
        k.into(),
        l.into(),
    ];
    for id in ids {
        assert_eq!(scene.model().parent(id), Some(parent.into()));
    }
}

#[test]
fn components_work_with_composite_models() {
    #[derive(Default)]
    struct Model {
        canvas: scenery_2d::World,
    }
    impl Model2d for Model {
        fn canvas(&self) -> &scenery_2d::World {
            &self.canvas
        }
        fn canvas_mut(&mut self) -> &mut scenery_2d::World {
            &mut self.canvas
        }
    }
    let mut scene = scenery_motiongfx::Scene::<Model>::new();
    let (root, dot) = scene.add(
        component(Group::new(), |scene, root| {
            (root, scene.add(Circle::new(1.0)))
        })
        .position((10.0, 0.0)),
    );
    let compiled = scene.compile([dot.radius().to(2.0)]);
    assert_eq!(
        compiled.model().canvas.parent(dot),
        Some(root.into())
    );
    assert_eq!(compiled[root.position()], Point::new(10.0, 0.0));
}

#[test]
fn root_bindings_can_be_overridden_without_losing_builder_children() {
    let position = signal(Point::new(1.0, 2.0));
    let description = component(
        Circle::new(5.0).position(&position).child(Circle::new(1.0)),
        |_, root| root,
    )
    .position((10.0, 20.0));
    let mut scene = Scene::new();
    let root = scene.add(description);
    assert_eq!(
        scene.model().len(),
        2,
        "root's builder child is retained"
    );
    let mut compiled = scene.compile([position.to((30.0, 40.0))]);
    compiled.sample(s(1));
    assert_eq!(compiled[root.position()], Point::new(10.0, 20.0));
}
