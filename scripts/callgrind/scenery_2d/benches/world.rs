//! Instruction counts for `scenery_2d`'s world: painting, updating,
//! removing and adding, and seeking across lifetimes. The same scenes as
//! the crate's Criterion bench; setup is not counted, so the `propagate`
//! cases count `update` alone, after writes made in setup.
//!
//! The `before` feature builds against the names lifetimes had before
//! `set_active` (`hide`/`show`): to compare with a revision
//! older than the rename, add a `Cargo.before.toml` that copies
//! `Cargo.toml` with `default = ["before"]`, which `ab.sh` uses for the
//! "before" side.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::Size;
use peniko::Color;
use scenery_2d::{
    Circle, Group, NodeId, Painter, Rectangle, Transform, World,
};
use scenery_render::{DisplayList, View};

const VIEW: View = View {
    viewport: Size::new(1920.0, 1080.0),
    canvas: Size::new(1920.0, 1080.0),
    scale_factor: 1.0,
};

fn spot(index: usize) -> (f64, f64) {
    let x = (index * 37 % 1900) as f64 - 950.0;
    let y = (index * 53 % 1060) as f64 - 530.0;
    (x, y)
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([0.3 + 0.7 * t, 0.9 - 0.6 * t, 0.5, 1.0])
}

/// Top-level rectangles (half outlined) and circles.
fn flat(count: usize) -> (World, Vec<NodeId>) {
    let mut world = World::new();
    let mut ids = Vec::with_capacity(count);
    for index in 0..count {
        let id: NodeId = if index % 2 == 0 {
            let mut bar = Rectangle::new(8.0, 4.0 + (index % 20) as f64)
                .fill(hue(index));
            if index % 4 == 0 {
                bar = bar.stroke(Color::WHITE, 1.0);
            }
            world.add(bar).into()
        } else {
            world.add(Circle::new(3.0).fill(hue(index))).into()
        };
        *world.transform_mut(id).unwrap() = Transform::at(spot(index));
        ids.push(id);
    }
    world.update();
    (world, ids)
}

/// Puts `id` and its subtree in the scene or takes them out.
fn set_active(world: &mut World, id: NodeId, active: bool) {
    #[cfg(feature = "before")]
    if active {
        world.show(id);
    } else {
        world.hide(id);
    }
    #[cfg(not(feature = "before"))]
    world.set_active(id, active);
}

/// Each object under the one added `index / 10`: about four levels deep.
/// Returns every object, in the order added.
fn nested(count: usize) -> (World, Vec<NodeId>) {
    let mut world = World::new();
    let mut parents: Vec<NodeId> = Vec::new();
    for index in 0..count {
        let parent = parents.get(index / 10).copied();
        let id: NodeId = match (parent, index % 3) {
            (Some(parent), 0) => world.add_to(parent, Circle::new(2.0)).into(),
            (Some(parent), _) => world.add_to(parent, Group).into(),
            (None, _) => world.add(Group).into(),
        };
        world.transform_mut(id).unwrap().position = spot(index).into();
        parents.push(id);
    }
    world.update();
    (world, parents)
}

/// [`nested`] and its first root.
fn nested_root(count: usize) -> (World, NodeId) {
    let (world, ids) = nested(count);
    (world, ids[0])
}

/// A world and a painter that has drawn it once, so caches are warm.
fn painted(world: World) -> (World, Painter, DisplayList) {
    let mut painter = Painter::default();
    let mut list = DisplayList::new();
    painter.paint(&world, VIEW, &mut list);
    (world, painter, list)
}

fn text_scene(count: usize) -> (World, Painter, DisplayList) {
    use scenery_2d::{Text, scenery_text::TextRange};
    let mut world = World::new();
    let text = world.add(Text::new("a".repeat(1_000)));
    let content = world[text].content.clone();
    for index in 0..count {
        let range = TextRange::new(content.clone(), index..index + 1).unwrap();
        let slot = world[text].select(range);
        world[text].selection_mut(slot).opacity = 0.5;
    }
    world.update();
    painted(world)
}

fn flat_10k() -> (World, Painter, DisplayList) {
    painted(flat(10_000).0)
}

fn nested_10k() -> (World, Painter, DisplayList) {
    painted(nested(10_000).0)
}

/// Every hundredth of 100k objects active.
fn active_1k_of_100k() -> (World, Painter, DisplayList) {
    let (mut world, ids) = flat(100_000);
    for (index, &id) in ids.iter().enumerate() {
        if index % 100 != 0 {
            set_active(&mut world, id, false);
        }
    }
    world.update();
    painted(world)
}

#[library_benchmark]
#[bench::text_plain(setup = text_scene, args = (0))]
#[bench::text_sparse(setup = text_scene, args = (1))]
#[bench::text_dense(setup = text_scene, args = (1_000))]
#[bench::flat_10k(setup = flat_10k)]
#[bench::nested_10k(setup = nested_10k)]
#[bench::active_1k_of_100k(setup = active_1k_of_100k)]
fn paint(
    (world, mut painter, mut list): (World, Painter, DisplayList),
) -> (World, Painter, DisplayList) {
    list.clear();
    painter.paint(black_box(&world), VIEW, &mut list);
    // Returned rather than dropped here, so freeing the world isn't counted.
    (world, painter, list)
}

// One write at the root: the whole 10k tree recomputes.
#[library_benchmark]
#[bench::nested_10k(setup = nested_root, args = (10_000))]
fn update_nested((mut world, root): (World, NodeId)) -> World {
    world.transform_mut(root).unwrap().rotation += 0.01;
    world.update();
    world
}

// 10k writes spread over 100k objects.
#[library_benchmark]
#[bench::flat_10k_of_100k(setup = flat, args = (100_000))]
fn update_flat((mut world, ids): (World, Vec<NodeId>)) -> World {
    for &id in ids.iter().step_by(10) {
        world.transform_mut(id).unwrap().rotation += 0.01;
    }
    world.update();
    world
}

// Remove and add 1k of 10k.
#[library_benchmark]
#[bench::flat_1k_of_10k(setup = flat, args = (10_000))]
fn churn((mut world, mut ids): (World, Vec<NodeId>)) -> World {
    for slot in ids.iter_mut().step_by(10) {
        world.remove(*slot);
        *slot = world.add(Circle::new(3.0)).into();
    }
    world.update();
    world
}

// 1k of 10k objects leave and come back.
#[library_benchmark]
#[bench::flat_1k_of_10k(setup = flat, args = (10_000))]
fn seek((mut world, ids): (World, Vec<NodeId>)) -> World {
    for &id in ids.iter().step_by(10) {
        set_active(&mut world, id, false);
    }
    world.update();
    for &id in ids.iter().step_by(10) {
        set_active(&mut world, id, true);
    }
    world.update();
    world
}

const COUNT: usize = 100_000;

/// Writes `percent`% of 100k flat objects, side by side.
fn written_sequential(percent: usize) -> World {
    let (mut world, ids) = flat(COUNT);
    for &id in &ids[..COUNT * percent / 100] {
        world.transform_mut(id).unwrap().rotation += 0.01;
    }
    world
}

/// Writes `percent`% of 100k flat objects, spread over every row.
fn written_scattered(percent: usize) -> World {
    let (mut world, ids) = flat(COUNT);
    for i in 0..COUNT * percent / 100 {
        world.transform_mut(ids[i * 7919 % COUNT]).unwrap().rotation += 0.01;
    }
    world
}

/// Writes every `step`th object of a 100k nested tree.
fn written_nested(step: usize) -> World {
    let (mut world, ids) = nested(COUNT);
    for &id in ids.iter().step_by(step) {
        world.transform_mut(id).unwrap().rotation += 0.01;
    }
    world
}

/// Moves the parent of 100k objects, 1% of them active.
fn moved_parent_of_mostly_inactive() -> World {
    let mut world = World::new();
    let root: NodeId = world.add(Group).into();
    let mut children = Vec::with_capacity(COUNT);
    for index in 0..COUNT {
        children.push(NodeId::from(
            world.add_to(root, Circle::new(3.0).position(spot(index))),
        ));
    }
    for (index, &id) in children.iter().enumerate() {
        if index % 100 != 0 {
            set_active(&mut world, id, false);
        }
    }
    world.update();
    world.transform_mut(root).unwrap().rotation += 0.01;
    world
}

// Propagation alone, after the writes in setup.
#[library_benchmark]
#[bench::sequential_1(setup = written_sequential, args = (1))]
#[bench::sequential_5(setup = written_sequential, args = (5))]
#[bench::sequential_10(setup = written_sequential, args = (10))]
#[bench::sequential_15(setup = written_sequential, args = (15))]
#[bench::sequential_20(setup = written_sequential, args = (20))]
#[bench::sequential_30(setup = written_sequential, args = (30))]
#[bench::sequential_50(setup = written_sequential, args = (50))]
#[bench::scattered_1(setup = written_scattered, args = (1))]
#[bench::scattered_5(setup = written_scattered, args = (5))]
#[bench::scattered_10(setup = written_scattered, args = (10))]
#[bench::scattered_15(setup = written_scattered, args = (15))]
#[bench::scattered_20(setup = written_scattered, args = (20))]
#[bench::scattered_30(setup = written_scattered, args = (30))]
#[bench::scattered_50(setup = written_scattered, args = (50))]
#[bench::nested_every_100(setup = written_nested, args = (100))]
#[bench::nested_every_20(setup = written_nested, args = (20))]
#[bench::nested_every_10(setup = written_nested, args = (10))]
#[bench::parent_of_1k_active_of_100k(setup = moved_parent_of_mostly_inactive)]
fn propagate(mut world: World) -> World {
    world.update();
    world
}

library_benchmark_group!(
    name = world;
    benchmarks = paint, update_nested, update_flat, churn, seek, propagate
);
main!(library_benchmark_groups = world);
