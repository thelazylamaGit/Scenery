//! Instruction counts for `scenery_2d`'s world: painting, updating,
//! removing and adding, and seeking across lifetimes. The same scenes as
//! the crate's Criterion bench; setup is not counted.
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

/// Each object under the one added `index / 10`: about four levels deep.
fn nested(count: usize) -> (World, NodeId) {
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
    (world, parents[0])
}

/// A world and a painter that has drawn it once, so caches are warm.
fn painted(world: World) -> (World, Painter, DisplayList) {
    let mut painter = Painter::default();
    let mut list = DisplayList::new();
    painter.paint(&world, VIEW, &mut list);
    (world, painter, list)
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
            world.deactivate(id);
        }
    }
    world.update();
    painted(world)
}

#[library_benchmark]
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
#[bench::nested_10k(setup = nested, args = (10_000))]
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
        world.deactivate(id);
    }
    world.update();
    for &id in ids.iter().step_by(10) {
        world.activate(id);
    }
    world.update();
    world
}

library_benchmark_group!(
    name = world;
    benchmarks = paint, update_nested, update_flat, churn, seek
);
main!(library_benchmark_groups = world);
