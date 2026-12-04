//! The storage measurements of `docs/scenery-2d.md`:
//!
//! - `paint`: walking a world into a display list (M1).
//! - `write`: sampled writes through IDs, with change bits (M2).
//! - `update`: transform propagation (M3).
//! - `propagate`: propagation alone, the writes before it untimed: how
//!   its cost grows with the share of rows written, where nested writes
//!   overlap, and under a parent whose children are mostly inactive.
//! - `idle`: a frame where nothing changed (M5).
//! - `churn`: removing and adding objects (M4).
//! - `active`: objects leaving and returning over a seek, and painting a
//!   world where most are inactive (M4).
//!
//! Sizes (M6) are printed once. Run pinned to the performance cores:
//!   ./scripts/bench.ps1 -p scenery_2d --bench world

use std::hint::black_box;

use std::time::{Duration, Instant};

use criterion::{
    BenchmarkId, Criterion, criterion_group, criterion_main,
};
use kurbo::{Affine, Size};
use peniko::Color;
use scenery_2d::{
    Chevron, Circle, Group, Line, NodeId, Painter, Path, Rectangle,
    Transform, Triangle, World,
};
use scenery_render::{DisplayList, View};

const VIEW: View = View {
    viewport: Size::new(1920.0, 1080.0),
    canvas: Size::new(1920.0, 1080.0),
    scale_factor: 1.0,
};

/// A position spread over the canvas for object `index`.
fn spot(index: usize) -> (f64, f64) {
    let x = (index * 37 % 1900) as f64 - 950.0;
    let y = (index * 53 % 1060) as f64 - 530.0;
    (x, y)
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([0.3 + 0.7 * t, 0.9 - 0.6 * t, 0.5, 1.0])
}

/// `count` objects at the top level, alternating rectangles (half with an
/// outline) and circles.
pub fn flat(count: usize) -> (World, Vec<NodeId>) {
    let mut world = World::new();
    let mut ids = Vec::with_capacity(count);
    for index in 0..count {
        let id: NodeId = if index % 2 == 0 {
            let mut bar =
                Rectangle::new(8.0, 4.0 + (index % 20) as f64)
                    .fill(hue(index));
            if index % 4 == 0 {
                bar = bar.stroke(Color::WHITE, 1.0);
            }
            world.add(bar).into()
        } else {
            world.add(Circle::new(3.0).fill(hue(index))).into()
        };
        *world.transform_mut(id).unwrap() =
            Transform::at(spot(index));
        ids.push(id);
    }
    world.update();
    (world, ids)
}

/// `count` objects, each under the object added `index / 10`: groups of
/// ten, about four levels deep. Returns the world and every object, in
/// the order added.
fn nested(count: usize) -> (World, Vec<NodeId>) {
    let mut world = World::new();
    let mut parents: Vec<NodeId> = Vec::new();
    for index in 0..count {
        let parent = parents.get(index / 10).copied();
        let id: NodeId = match (parent, index % 3) {
            (Some(parent), 0) => {
                world.add_to(parent, Circle::new(2.0)).into()
            }
            (Some(parent), _) => world.add_to(parent, Group).into(),
            (None, _) => world.add(Group).into(),
        };
        world.transform_mut(id).unwrap().position =
            spot(index).into();
        parents.push(id);
    }
    world.update();
    (world, parents)
}

fn bench_paint(c: &mut Criterion) {
    let mut group = c.benchmark_group("paint");
    let mut list = DisplayList::new();
    let mut painter = Painter::default();
    for count in [1_000, 10_000, 100_000] {
        let (world, _) = flat(count);
        group.bench_with_input(
            BenchmarkId::new("flat", count),
            &world,
            |b, world| {
                b.iter(|| {
                    list.clear();
                    painter.paint(world, VIEW, &mut list);
                    black_box(&list);
                });
            },
        );
    }
    let (world, _) = nested(10_000);
    group.bench_function("nested/10000", |b| {
        b.iter(|| {
            list.clear();
            painter.paint(&world, VIEW, &mut list);
            black_box(&list);
        });
    });
    group.finish();
}

fn bench_write(c: &mut Criterion) {
    let (mut world, ids) = flat(100_000);
    // A scattered tenth of the objects, as a busy frame touches them.
    let touched: Vec<NodeId> =
        (0..10_000).map(|i| ids[i * 7919 % ids.len()]).collect();
    let mut group = c.benchmark_group("write");
    group.bench_function("transform/10000", |b| {
        let mut x = 0.0;
        b.iter(|| {
            x += 1.0;
            for &id in &touched {
                world.transform_mut(id).unwrap().position.x = x;
            }
        });
    });
    group.bench_function("plain_vec/10000", |b| {
        // The floor: the same writes into a `Vec` by index.
        let mut plain = vec![Transform::IDENTITY; ids.len()];
        let rows: Vec<usize> =
            (0..10_000).map(|i| i * 7919 % ids.len()).collect();
        let mut x = 0.0;
        b.iter(|| {
            x += 1.0;
            for &row in &rows {
                plain[row].position.x = x;
            }
            black_box(&plain);
        });
    });
    group.finish();
}

fn bench_update(c: &mut Criterion) {
    let mut group = c.benchmark_group("update");
    let (mut world, ids) = flat(100_000);
    group.bench_function("flat/100000", |b| {
        b.iter(|| {
            world.transform_mut(ids[0]).unwrap().rotation += 0.01;
            world.update();
        });
    });
    let touched: Vec<NodeId> =
        (0..10_000).map(|i| ids[i * 7919 % ids.len()]).collect();
    group.bench_function("flat/10000_of_100000", |b| {
        b.iter(|| {
            for &id in &touched {
                world.transform_mut(id).unwrap().rotation += 0.01;
            }
            world.update();
        });
    });
    let (mut world, ids) = nested(10_000);
    let root = ids[0];
    group.bench_function("nested/10000", |b| {
        b.iter(|| {
            // Everything is under `root`, so all of it is recomputed.
            world.transform_mut(root).unwrap().rotation += 0.01;
            world.update();
            black_box(&world);
        });
    });
    group.finish();
}

/// Times only `world.update()`, after `write` marks rows untimed.
fn time_update(
    world: &mut World,
    iters: u64,
    mut write: impl FnMut(&mut World),
) -> Duration {
    let mut total = Duration::ZERO;
    for _ in 0..iters {
        write(world);
        let start = Instant::now();
        world.update();
        total += start.elapsed();
    }
    total
}

fn bench_propagate(c: &mut Criterion) {
    const COUNT: usize = 100_000;
    let mut group = c.benchmark_group("propagate");
    let (mut world, ids) = flat(COUNT);
    for percent in [1, 5, 10, 15, 20, 30, 50] {
        let written = COUNT * percent / 100;
        // Rows side by side, as objects added together are.
        let sequential = &ids[..written];
        group.bench_function(
            BenchmarkId::new("flat_sequential", percent),
            |b| {
                b.iter_custom(|iters| {
                    time_update(&mut world, iters, |world| {
                        for &id in sequential {
                            world
                                .transform_mut(id)
                                .unwrap()
                                .rotation += 0.01;
                        }
                    })
                });
            },
        );
        // Spread over every row; 7919 is coprime with the count, so no
        // row repeats.
        let scattered: Vec<NodeId> =
            (0..written).map(|i| ids[i * 7919 % COUNT]).collect();
        group.bench_function(
            BenchmarkId::new("flat_scattered", percent),
            |b| {
                b.iter_custom(|iters| {
                    time_update(&mut world, iters, |world| {
                        for &id in &scattered {
                            world
                                .transform_mut(id)
                                .unwrap()
                                .rotation += 0.01;
                        }
                    })
                });
            },
        );
    }
    // Every `step`th object of a nested tree: many written objects lie
    // under other written ones.
    let (mut world, ids) = nested(COUNT);
    for step in [100, 20, 10] {
        group.bench_function(
            BenchmarkId::new("nested_every", step),
            |b| {
                b.iter_custom(|iters| {
                    time_update(&mut world, iters, |world| {
                        for &id in ids.iter().step_by(step) {
                            world
                                .transform_mut(id)
                                .unwrap()
                                .rotation += 0.01;
                        }
                    })
                });
            },
        );
    }
    // A moving parent of 100k objects, 1% of them active: a scene's
    // section switched out, under a group that moves.
    let mut world = World::new();
    let root: NodeId = world.add(Group).into();
    for index in 0..COUNT {
        let id = world
            .add_to(root, Circle::new(3.0).position(spot(index)));
        if index % 100 != 0 {
            world.set_active(id, false);
        }
    }
    world.update();
    group.bench_function("parent_of_1000_active_of_100000", |b| {
        b.iter_custom(|iters| {
            time_update(&mut world, iters, |world| {
                world.transform_mut(root).unwrap().rotation += 0.01;
            })
        });
    });
    group.finish();
}

fn bench_idle(c: &mut Criterion) {
    let (mut world, _) = flat(100_000);
    world.clear_changes();
    c.bench_function("idle/100000", |b| {
        b.iter(|| {
            world.update();
            black_box(world.is_changed())
        });
    });
}

fn bench_churn(c: &mut Criterion) {
    let (mut world, mut ids) = flat(10_000);
    c.bench_function("churn/1000_of_10000", |b| {
        b.iter(|| {
            for slot in ids.iter_mut().step_by(10) {
                world.remove(*slot);
                *slot = world.add(Circle::new(3.0)).into();
            }
            world.update();
        });
    });
}

fn bench_active(c: &mut Criterion) {
    let mut group = c.benchmark_group("active");
    let (mut world, ids) = flat(10_000);
    // A seek across 1k lifetimes, there and back.
    group.bench_function("seek/1000_of_10000", |b| {
        b.iter(|| {
            for &id in ids.iter().step_by(10) {
                world.set_active(id, false);
            }
            world.update();
            for &id in ids.iter().step_by(10) {
                world.set_active(id, true);
            }
            world.update();
        });
    });
    // 1% active, every hundredth object: compare with `paint/flat/1000`.
    let (mut world, ids) = flat(100_000);
    for (index, &id) in ids.iter().enumerate() {
        if index % 100 != 0 {
            world.set_active(id, false);
        }
    }
    world.update();
    let mut list = DisplayList::new();
    let mut painter = Painter::default();
    group.bench_function("paint/1000_of_100000", |b| {
        b.iter(|| {
            list.clear();
            painter.paint(&world, VIEW, &mut list);
            black_box(&list);
        });
    });
    // The same 1% added together, so their rows sit side by side, as a
    // timeline section's objects usually do.
    for (index, &id) in ids.iter().enumerate() {
        if index < 1_000 {
            world.set_active(id, true);
        } else {
            world.set_active(id, false);
        }
    }
    world.update();
    group.bench_function("paint/1000_adjacent_of_100000", |b| {
        b.iter(|| {
            list.clear();
            painter.paint(&world, VIEW, &mut list);
            black_box(&list);
        });
    });
    group.finish();
}

fn sizes() {
    eprintln!(
        "World {} B; FontSystem {} B (allocated only for text)",
        size_of::<World>(),
        size_of::<scenery_2d::scenery_text::FontSystem>()
    );
    let node = size_of::<Transform>()       // local
        + size_of::<f64>()                  // opacity
        + size_of::<Affine>()               // world
        + size_of::<f64>()                  // total opacity
        + 8                                 // which table and row
        + 1                                 // active
        + 4 + 8                             // tree: slot, parent
        + 16                                // tree: sibling and child links
        + 8                                 // slot entry
        + 4 + 4; // drawing order, live order
    eprintln!(
        "sizes: node columns {node} B (+2 change bits); per kind, +4 B node link each: Rectangle {} B, Circle {} B, Triangle {} B, Chevron {} B, Path {} B, Line {} B",
        size_of::<Rectangle>(),
        size_of::<Circle>(),
        size_of::<Triangle>(),
        size_of::<Chevron>(),
        size_of::<Path>(),
        size_of::<Line>(),
    );
}

fn all(c: &mut Criterion) {
    sizes();
    bench_paint(c);
    bench_write(c);
    bench_update(c);
    bench_propagate(c);
    bench_idle(c);
    bench_churn(c);
    bench_active(c);
}

criterion_group!(benches, all);
criterion_main!(benches);
