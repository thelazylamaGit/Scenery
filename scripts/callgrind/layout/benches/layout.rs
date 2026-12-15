//! Instruction counts for `scenery_2d`'s layout: one `update` after a
//! write, in scenes with laid-out rows and cards. Setup, including the
//! first layout, is not counted.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use scenery_2d::{Align, Id, Layout, Rectangle, World};

/// A row of `count` bars in a fixed-size panel, standing on its floor;
/// changes cleared, as a host clears them after painting.
fn row(count: usize) -> (World, Vec<Id<Rectangle>>) {
    let mut world = World::new();
    let panel = world.add(Rectangle::new(count as f64 * 10.0, 400.0));
    world.set_layout(
        panel,
        Layout::new().flex_row().gap(2.0).align_items(Align::End),
    );
    let bars = (0..count)
        .map(|index| {
            world.add_to(
                panel,
                Rectangle::new(8.0, 10.0 + (index % 300) as f64),
            )
        })
        .collect();
    world.update();
    world.clear_changes();
    (world, bars)
}

/// A wrapping row of `count` cards, each a column of a title bar and
/// three lines: nested containers, as a dashboard lays out.
fn cards(count: usize) -> (World, Vec<Id<Rectangle>>) {
    let mut world = World::new();
    let grid = world.add(Rectangle::new(1600.0, 900.0));
    world.set_layout(grid, Layout::new().flex_row().wrap().gap(16.0));
    let mut titles = Vec::new();
    for _ in 0..count {
        let card = world.add_to(grid, Rectangle::new(180.0, 120.0));
        world.set_layout(
            card,
            Layout::new().flex_col().gap(6.0).padding(10.0),
        );
        titles.push(world.add_to(card, Rectangle::new(120.0, 20.0)));
        for line in 0..3 {
            world.add_to(card, Rectangle::new(140.0 - 20.0 * line as f64, 8.0));
        }
    }
    world.update();
    world.clear_changes();
    (world, titles)
}

/// A frame that moves something outside any layout.
fn moved(count: usize) -> World {
    let (mut world, _) = row(count);
    let dot = world.add(Rectangle::new(4.0, 4.0));
    world.update();
    world.clear_changes();
    world.transform_mut(dot).unwrap().position.x = 3.0;
    world
}

/// One bar's height changes.
fn resized(count: usize) -> World {
    let (mut world, bars) = row(count);
    world[bars[count / 2]].size.height = 333.0;
    world
}

/// One bar moves to the end of the row.
fn reordered(count: usize) -> World {
    let (mut world, bars) = row(count);
    world.raise(bars[count / 2]);
    world
}

/// One card's title widens.
fn retitled(count: usize) -> World {
    let (mut world, titles) = cards(count);
    world[titles[count / 2]].size.width = 150.0;
    world
}

#[library_benchmark]
#[bench::row_1000(setup = moved, args = (1000,))]
fn update_outside_layout(mut world: World) -> World {
    black_box(&mut world).update();
    world
}

#[library_benchmark]
#[bench::row_1000(setup = resized, args = (1000,))]
fn update_resized_item(mut world: World) -> World {
    black_box(&mut world).update();
    world
}

#[library_benchmark]
#[bench::row_1000(setup = reordered, args = (1000,))]
fn update_reordered_item(mut world: World) -> World {
    black_box(&mut world).update();
    world
}

#[library_benchmark]
#[bench::cards_200(setup = retitled, args = (200,))]
fn update_nested_card(mut world: World) -> World {
    black_box(&mut world).update();
    world
}

library_benchmark_group!(
    name = layout,
    benchmarks = [
        update_outside_layout,
        update_resized_item,
        update_reordered_item,
        update_nested_card
    ]
);

main!(library_benchmark_groups = layout);
