//! The world's storage, checked through its API and its columns.

use kurbo::Point;

use super::*;
use crate::{Circle, Group, Rectangle};

#[test]
fn children_follow_their_parent() {
    let mut world = World::new();
    let row = world.add(Group);
    let bar = world.add_child(row, Rectangle::new(10.0, 10.0));
    *world.transform_mut(row).unwrap() = Transform::at((100.0, 0.0));
    *world.transform_mut(bar).unwrap() = Transform::at((0.0, 5.0));
    *world.opacity_mut(row).unwrap() = 0.5;
    world.update();
    let at = world.world_transform(bar).unwrap() * Point::ZERO;
    assert_eq!(at, Point::new(100.0, -5.0));
    let r = world.row(bar.into()).unwrap() as usize;
    assert_eq!(world.nodes.total_opacity[r], 0.5);
}

#[test]
fn placed_children_start_where_placed_in_order() {
    let mut world = World::new();
    let row = world.add(Group.position((100.0, 0.0)).opacity(0.5));
    let [a, b] = world.add_children(
        row,
        [
            Circle::new(1.0).position((-10.0, 0.0)),
            Circle::new(2.0).position((10.0, 0.0)).scale(2.0),
        ],
    );
    let (bar, dot) = world.add_children(
        row,
        (Rectangle::new(1.0, 1.0).rotation(0.5), Circle::new(3.0)),
    );
    world.update();
    assert_eq!(
        world.world_transform(a).unwrap() * Point::ZERO,
        Point::new(90.0, 0.0)
    );
    assert_eq!(world.transform(b).unwrap().scale, 2.0);
    assert_eq!(world.transform(bar).unwrap().rotation, 0.5);
    assert_eq!(world.transform(dot), Some(&Transform::IDENTITY));
    let r = world.row(dot.into()).unwrap() as usize;
    assert_eq!(world.nodes.total_opacity[r], 0.5);
    // Children draw in the order they were added.
    let order: Vec<_> =
        world.drawn().map(|drawn| drawn.draws).collect();
    let draws = |id: NodeId| {
        world.nodes.draws[world.row(id).unwrap() as usize]
    };
    assert_eq!(
        order,
        [a.into(), b.into(), bar.into(), dot.into()].map(draws)
    );
}

#[test]
#[should_panic(expected = "which has been removed")]
fn adding_a_child_to_a_removed_parent_panics() {
    let mut world = World::new();
    let group = world.add(Group);
    world.remove(group);
    world.add_child(group, Circle::new(1.0));
}

#[test]
fn removing_a_parent_removes_its_subtree_and_keeps_the_rest() {
    let mut world = World::new();
    let a = world.add(Circle::new(1.0));
    let group = world.add(Group);
    let inner = world.add_child(group, Rectangle::new(1.0, 1.0));
    let deeper = world.add_child(inner, Circle::new(2.0));
    let b = world.add(Circle::new(3.0));
    assert!(world.remove(group));
    assert!(!world.contains(inner) && !world.contains(deeper));
    assert_eq!(world.len(), 2);
    assert_eq!(world[a].radius, 1.0);
    assert_eq!(world[b].radius, 3.0);
    assert_eq!(world.kinds.circles.len(), 2);
    assert_eq!(world.kinds.rectangles.len(), 0);
    assert!(!world.remove(group));
    // The freed slots are reused without reviving the old handles.
    let c = world.add(Circle::new(4.0));
    assert!(!world.contains(deeper));
    assert_eq!(world[c].radius, 4.0);
}

#[test]
fn writes_are_recorded_until_cleared() {
    let mut world = World::new();
    let dot = world.add(Circle::new(1.0));
    world.update();
    world.clear_changes();
    assert!(!world.is_changed());
    world[dot].radius = 2.0;
    assert!(world.is_changed());
    world.clear_changes();
    world.transform_mut(dot).unwrap().scale = 2.0;
    assert!(world.is_changed());
    assert!(!world.is_current());
}

#[test]
#[should_panic(expected = "its own ancestor")]
fn a_cycle_is_refused() {
    let mut world = World::new();
    let a = world.add(Group);
    let b = world.add_child(a, Group);
    world.set_parent(a, Some(b.into()));
}

/// Writes, reparents and removals over many updates, each checked
/// against recomputing every row from scratch.
#[test]
fn updating_written_subtrees_matches_a_full_recompute() {
    let mut world = World::new();
    let mut ids: Vec<NodeId> = Vec::new();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound.max(1) as u64) as usize
    };
    for index in 0..400 {
        let parent = ids.get(random(ids.len() + 4)).copied();
        let id: NodeId = match parent {
            Some(parent) => world.add_child(parent, Group).into(),
            None => world.add(Group).into(),
        };
        *world.transform_mut(id).unwrap() =
            Transform::at((index as f64, 1.0));
        ids.push(id);
    }
    world.update();
    for _ in 0..200 {
        for _ in 0..random(6) {
            let id = ids[random(ids.len())];
            match random(8) {
                0 => {
                    let target = ids[random(ids.len())];
                    let parent = (random(3) != 0
                        && world.contains(id)
                        && world.contains(target)
                        && world.parent(target) != Some(id)
                        && target != id)
                        .then_some(target);
                    if world.contains(id)
                        && parent.is_none_or(|p| {
                            let p = world.row(p).unwrap();
                            !world.tree.is_within(p, id.index)
                        })
                    {
                        world.set_parent(id, parent);
                    }
                }
                1 => {
                    world.remove(id);
                }
                2 => {
                    if let Some(opacity) = world.opacity_mut(id) {
                        *opacity *= 0.9;
                    }
                }
                _ => {
                    if let Some(transform) = world.transform_mut(id) {
                        transform.rotation += 0.1;
                        transform.scale *= 1.01;
                    }
                }
            }
        }
        world.update();
        let mut full = world.clone();
        for row in 0..full.len() as u32 {
            full.nodes.moved.insert(row);
        }
        full.update();
        assert_eq!(world.nodes.world, full.nodes.world);
        assert_eq!(
            world.nodes.total_opacity,
            full.nodes.total_opacity
        );
    }
    assert!(world.len() > 50, "the world kept objects");
}

#[test]
fn a_kind_is_reached_only_through_its_own_ids() {
    let mut world = World::new();
    let dot = world.add(Circle::new(1.0));
    let as_rect: Id<Rectangle> = dot.cast();
    assert_eq!(world.get(as_rect), None);
}
