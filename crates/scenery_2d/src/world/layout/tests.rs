//! Layout in a world: where nodes are placed, how places follow edits,
//! and incremental passes checked against cephal's own tree laid out
//! cold.

use kurbo::{Insets, Size, Vec2};
use scenery_render::{DisplayList, View};

use crate::{
    Align, Circle, Group, Justify, Layout, LayoutShift, NodeId,
    Painter, Rectangle, Transform, World, anchor,
};

fn offset(world: &World, id: impl Into<NodeId>) -> (f64, f64) {
    let offset = world.layout_offset(id).expect("in the world");
    (offset.x, offset.y)
}

#[test]
fn a_column_places_children_top_down_inside_its_padding() {
    let mut world = World::new();
    let column = world.add(Group);
    world.set_layout(
        column,
        Layout::new()
            .flex_col()
            .gap(10.0)
            .padding(Insets::new(5.0, 4.0, 5.0, 6.0)),
    );
    let top = world.add_to(column, Rectangle::new(40.0, 20.0));
    let bottom = world.add_to(column, Rectangle::new(40.0, 30.0));
    world.update();
    // The box is 50 wide and 4 + 20 + 10 + 30 + 6 = 70 tall, centred on
    // the group; the top child's centre is 4 + 10 below its top edge.
    assert_eq!(
        world.laid_out_size(column),
        Some(Size::new(50.0, 70.0))
    );
    assert_eq!(offset(&world, top), (0.0, 35.0 - 14.0));
    assert_eq!(offset(&world, bottom), (0.0, 35.0 - 49.0));
    assert_eq!(
        offset(&world, column),
        (0.0, 0.0),
        "a root stays put"
    );
}

#[test]
fn a_rectangle_container_places_children_around_its_anchor() {
    let mut world = World::new();
    let card = world.add(Rectangle {
        anchor: anchor::TOP_LEFT,
        ..Rectangle::new(100.0, 60.0)
    });
    world.set_layout(
        card,
        Layout::new()
            .flex_row()
            .justify_content(Justify::End)
            .align_items(Align::Center),
    );
    let dot = world.add_to(card, Circle::new(10.0));
    world.update();
    // The card hangs right and down from its position; the dot sits
    // against its right edge, halfway down.
    assert_eq!(offset(&world, dot), (90.0, -30.0));
}

#[test]
fn transforms_apply_from_the_laid_out_place() {
    let mut world = World::new();
    let row = world.add(Group.position((100.0, 0.0)));
    world.set_layout(row, Layout::new().flex_row());
    let a = world.add_to(row, Rectangle::new(20.0, 20.0));
    let b = world
        .add_to(row, Rectangle::new(20.0, 20.0).position((0.0, 5.0)));
    world.update();
    assert_eq!(
        world.world_transform(a),
        Some(Transform::at((90.0, 0.0)).affine())
    );
    assert_eq!(
        world.world_transform(b),
        Some(Transform::at((110.0, 5.0)).affine()),
        "a transform moves an item from its place"
    );
    assert_eq!(
        offset(&world, a),
        (-10.0, 0.0),
        "siblings don't move"
    );
}

#[test]
fn painting_draws_where_and_at_the_size_layout_gives() {
    let mut laid_out = World::new();
    let row = laid_out.add(Rectangle::new(300.0, 40.0));
    laid_out.set_layout(
        row,
        Layout::new().flex_row().gap(10.0).align_items(Align::Start),
    );
    let wide = laid_out.add_to(row, Rectangle::new(20.0, 20.0));
    laid_out.set_layout(wide, Layout::new().grow(1.0));
    laid_out.add_to(row, Circle::new(15.0));
    laid_out.add_to(
        row,
        Rectangle::new(200.0, 0.0).position((0.0, -50.0)),
    );
    // The wide rectangle takes the 30 units left; each child hangs from
    // the top edge, 20 above the centre.
    let mut by_hand = World::new();
    let card = by_hand.add(Rectangle::new(300.0, 40.0));
    by_hand.add_to(
        card,
        Rectangle::new(50.0, 20.0).position((-125.0, 10.0)),
    );
    by_hand.add_to(card, Circle::new(15.0).position((-75.0, 5.0)));
    by_hand.add_to(
        card,
        Rectangle::new(200.0, 0.0).position((50.0, -30.0)),
    );
    for world in [&mut laid_out, &mut by_hand] {
        world.update();
    }
    assert_eq!(paint(&laid_out), paint(&by_hand));
}

fn paint(world: &World) -> String {
    let size = Size::new(400.0, 300.0);
    let view = View {
        viewport: size,
        canvas: size,
        scale_factor: 1.0,
    };
    let mut list = DisplayList::new();
    Painter::default().paint(world, view, &mut list);
    format!("{:?}", list.items().collect::<Vec<_>>())
}

#[test]
fn growing_stretching_and_shrinking_change_the_used_size() {
    let mut world = World::new();
    let row = world.add(Rectangle::new(100.0, 40.0));
    world.set_layout(row, Layout::new().flex_row());
    let grows = world.add_to(row, Group);
    world.set_layout(grows, Layout::new().grow(1.0));
    let fixed = world.add_to(row, Rectangle::new(30.0, 10.0));
    world.update();
    assert_eq!(
        world.laid_out_size(grows),
        Some(Size::new(70.0, 40.0))
    );
    assert_eq!(
        world.laid_out_size(fixed),
        Some(Size::new(30.0, 10.0))
    );
    assert_eq!(
        world[fixed].size,
        Size::new(30.0, 10.0),
        "as written"
    );
    world[fixed].size.width = 130.0;
    world.update();
    assert_eq!(
        world.laid_out_size(fixed).map(|size| size.width),
        Some(100.0),
        "shrunk to fit"
    );
}

#[test]
fn edits_to_children_and_layouts_lay_out_again() {
    let mut world = World::new();
    let row = world.add(Group);
    world.set_layout(row, Layout::new().flex_row());
    let [a, b, c] = world.add_to(
        row,
        [
            Rectangle::new(10.0, 10.0),
            Rectangle::new(10.0, 10.0),
            Rectangle::new(10.0, 10.0),
        ],
    );
    world.update();
    assert_eq!(offset(&world, a), (-10.0, 0.0));
    world.set_active(b, false);
    world.update();
    assert_eq!(
        offset(&world, a),
        (-5.0, 0.0),
        "inactive leaves the flow"
    );
    world.set_active(b, true);
    world.raise(a);
    world.update();
    assert_eq!(offset(&world, a), (10.0, 0.0), "raised to the end");
    world.remove(c);
    world.update();
    assert_eq!(offset(&world, b), (-5.0, 0.0));
    world.set_layout(row, Layout::new().flex_col());
    world.update();
    assert_eq!(offset(&world, b), (0.0, 5.0));
    world.set_parent(a, None);
    world.update();
    assert_eq!(offset(&world, a), (0.0, 0.0), "out of the layout");
    assert_eq!(world.laid_out_size(a), None);
    assert_eq!(offset(&world, b), (0.0, 0.0));
    assert_eq!(
        world.clear_layout(row),
        Some(Layout::new().flex_col())
    );
    world.update();
    assert_eq!(world.laid_out_size(b), None);
    assert_eq!(world.layout(row), None);
}

#[test]
fn a_world_without_layouts_is_unchanged() {
    let mut world = World::new();
    let dot = world.add(Circle::new(5.0).position((3.0, 4.0)));
    world.update();
    assert_eq!(world.layout_offset(dot), Some(Vec2::ZERO));
    assert_eq!(world.laid_out_size(dot), None);
}

#[test]
fn a_shift_draws_a_node_from_its_own_box_without_moving_siblings() {
    let mut world = World::new();
    let row = world.add(Group);
    world.set_layout(row, Layout::new().flex_row().gap(10.0));
    let square = Rectangle::new(20.0, 20.0);
    let [a, b] = world.add_to(row, [square.clone(), square.clone()]);
    *world.layout_shift_mut(a).expect("in the world") = LayoutShift {
        offset: Vec2::new(-45.0, 5.0),
        size: Vec2::new(30.0, 16.0),
        progress: 0.0,
    };
    world.update();
    assert_eq!(offset(&world, a), (-45.0, 5.0));
    assert_eq!(offset(&world, b), (15.0, 0.0));
    assert_eq!(world.laid_out_size(a), Some(Size::new(20.0, 20.0)));

    // Drawn as a 30 by 16 rectangle in its own box.
    let mut by_hand = World::new();
    let group = by_hand.add(Group);
    by_hand.add_to(
        group,
        Rectangle::new(30.0, 16.0).position((-45.0, 5.0)),
    );
    by_hand.add_to(group, square.position((15.0, 0.0)));
    by_hand.update();
    assert_eq!(paint(&world), paint(&by_hand));

    // A relayout moves its laid-out box and its sibling, not it.
    world.layout_mut(row).expect("in the world").gap = 30.0;
    world.update();
    assert_eq!(offset(&world, a), (-45.0, 5.0));
    assert_eq!(offset(&world, b), (25.0, 0.0));

    // Halfway to its laid-out box, (-25, 0) at 20 by 20.
    world.layout_shift_mut(a).expect("in the world").progress = 0.5;
    world.update();
    assert_eq!(offset(&world, a), (-35.0, 2.5));

    // No shift: drawn in its box.
    *world.layout_shift_mut(a).expect("in the world") =
        LayoutShift::NONE;
    world.update();
    assert_eq!(offset(&world, a), (-25.0, 0.0));
}

#[test]
fn a_child_order_reorders_the_row_and_follows_other_edits() {
    let mut world = World::new();
    let row = world.add(Group);
    world.set_layout(row, Layout::new().flex_row().gap(10.0));
    let square = Rectangle::new(20.0, 20.0);
    let [a, b, c] =
        world.add_to(row, [square.clone(), square.clone(), square]);
    world.update();
    assert_eq!(world.child_order(row), None, "none until asked for");
    let order = world.child_order_mut(row).unwrap();
    *order = order.moved(a.into(), 2);
    world.update();
    assert_eq!(offset(&world, b), (-30.0, 0.0));
    assert_eq!(offset(&world, a), (30.0, 0.0));
    // Kept up to date as the children change some other way.
    world.raise(b);
    let ids: [NodeId; 3] = [c.into(), a.into(), b.into()];
    assert_eq!(&**world.child_order(row).unwrap(), &ids);
    world.remove(a);
    assert_eq!(&**world.child_order(row).unwrap(), &[ids[0], ids[2]]);
    // Writing the same order again lays nothing out.
    let _ = world.child_order_mut(row);
    world.update();
    world.clear_changes();
    let _ = world.child_order_mut(row);
    world.update();
    assert!(!world.is_changed());
}

#[test]
fn an_absolute_item_leaves_the_flow() {
    let mut world = World::new();
    let row = world.add(Group);
    world.set_layout(row, Layout::new().flex_row().gap(10.0));
    let square = Rectangle::new(20.0, 20.0);
    let [a, b] = world.add_to(row, [square.clone(), square]);
    world.update();
    world.set_layout(a, Layout::new().absolute());
    world.update();
    // `b` is alone in the row, and `a` sits at the row's start.
    assert_eq!(world.laid_out_size(row), Some(Size::new(20.0, 20.0)));
    assert_eq!(offset(&world, b), (0.0, 0.0));
    assert_eq!(offset(&world, a), (0.0, 0.0));
}

#[test]
fn a_shift_outside_a_layout_is_ignored() {
    let mut world = World::new();
    let dot = world.add(Circle::new(5.0));
    *world.layout_shift_mut(dot).expect("in the world") =
        LayoutShift {
            offset: Vec2::new(3.0, 4.0),
            size: Vec2::ZERO,
            progress: 0.0,
        };
    world.update();
    assert_eq!(world.layout_offset(dot), Some(Vec2::ZERO));
    assert_eq!(world.layout_shift(dot), Some(&LayoutShift::NONE));
}

/// A seeded xorshift, as the tree's own random test uses.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound.max(1) as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    fn layout(&mut self) -> Layout {
        let mut layout = if self.below(2) == 0 {
            Layout::new().flex_row()
        } else {
            Layout::new().flex_col()
        };
        layout.gap = self.below(4) as f64 * 3.0;
        layout.padding = Insets::uniform(self.below(3) as f64 * 2.0);
        layout.wrap = self.below(4) == 0;
        layout.align_items = self.pick(&[
            Align::Start,
            Align::Center,
            Align::End,
            Align::Stretch,
        ]);
        layout.justify_content = self.pick(&[
            Justify::Start,
            Justify::Center,
            Justify::SpaceBetween,
            Justify::SpaceEvenly,
        ]);
        layout.grow = self.below(3) as f64;
        layout
    }

    fn size(&mut self) -> Size {
        Size::new(
            5.0 + self.below(6) as f64 * 7.0,
            5.0 + self.below(6) as f64 * 5.0,
        )
    }
}

/// Lays out `world`'s containers cold in cephal's own tree, from the
/// world's current structure, and checks every member's used size and
/// offset against it.
fn check_against_cephal(world: &World) {
    let mut tree: cephal::Tree<()> = cephal::Tree::new();
    tree.disable_rounding();
    let mut expected = Vec::new();
    for (slot, entry) in world.layout.entries.iter() {
        let row = world.tree.row_of(slot);
        let is_root = entry.layout.is_container()
            && world.tree.parent(row).is_none_or(|parent| {
                world.layout.entries.get(parent).is_none_or(
                    |parent| !parent.layout.is_container(),
                )
            });
        if is_root {
            let root = build(world, &mut tree, slot);
            let unbounded = cephal::Size {
                width: cephal::AvailableSpace::MaxContent,
                height: cephal::AvailableSpace::MaxContent,
            };
            tree.compute_layout(root, unbounded);
            collect(world, &tree, slot, root, None, &mut expected);
        }
    }
    for (slot, size, offset) in expected {
        let id = NodeId::new(slot, world.tree.generation(slot));
        assert_eq!(
            world.laid_out_size(id),
            Some(size),
            "{id:?}'s size"
        );
        assert_eq!(
            world.layout_offset(id),
            Some(offset),
            "{id:?}'s offset"
        );
    }
}

fn build(
    world: &World,
    tree: &mut cephal::Tree<()>,
    slot: u32,
) -> cephal::NodeId {
    let entry = world.layout.entries.get(slot).expect("laid out");
    let row = world.tree.row_of(slot) as usize;
    let preferred = match world.nodes.draws[row] {
        crate::kinds::Draws::Rectangle(at) => {
            Some(world.kinds.rectangles.get(at).size)
        }
        _ => None,
    };
    let style = crate::layout::style(&entry.layout, preferred);
    if !entry.layout.is_container() {
        return tree.new_leaf(style);
    }
    let children: Vec<_> = active_children(world, slot)
        .into_iter()
        .map(|child| build(world, tree, child))
        .collect();
    tree.new_with_children(style, &children)
}

fn active_children(world: &World, slot: u32) -> Vec<u32> {
    world
        .tree
        .children(slot)
        .filter(|&child| {
            world.nodes.active[world.tree.row_of(child) as usize]
        })
        .collect()
}

/// Each laid-out node's expected size and offset, for the groups and
/// centred rectangles the random test builds.
fn collect(
    world: &World,
    tree: &cephal::Tree<()>,
    slot: u32,
    node: cephal::NodeId,
    parent: Option<Size>,
    out: &mut Vec<(u32, Size, Vec2)>,
) {
    let layout = tree.unrounded_layout(node);
    let size = Size::new(
        f64::from(layout.size.width),
        f64::from(layout.size.height),
    );
    let offset = parent.map_or(Vec2::ZERO, |parent| {
        Vec2::new(
            f64::from(layout.location.x) + size.width / 2.0
                - parent.width / 2.0,
            -(f64::from(layout.location.y) + size.height / 2.0
                - parent.height / 2.0),
        )
    });
    out.push((slot, size, offset));
    for (child, node) in active_children(world, slot)
        .into_iter()
        .zip(tree.children(node).collect::<Vec<_>>())
    {
        collect(world, tree, child, node, Some(size), out);
    }
}

/// Random edits to a world's layouts and their children, each update
/// checked against a cold layout of the same structure in cephal's own
/// tree: incremental passes must give what laying out from scratch does.
#[test]
fn incremental_passes_match_a_cold_layout_in_cephals_own_tree() {
    let mut world = World::new();
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let root = world.add(Group);
    world.set_layout(root, Layout::new().flex_row().wrap());
    let mut containers: Vec<NodeId> = vec![root.into()];
    let mut items: Vec<NodeId> = Vec::new();
    let mut rectangles = Vec::new();
    for step in 0..600 {
        match random.below(12) {
            0 | 1 => {
                let parent = random.pick(&containers);
                let size = random.size();
                let id = world.add_to(
                    parent,
                    Rectangle::new(size.width, size.height),
                );
                rectangles.push(id);
                items.push(id.into());
            }
            2 => {
                let parent = random.pick(&containers);
                let id = world.add_to(parent, Group);
                world.set_layout(id, random.layout());
                containers.push(id.into());
                items.push(id.into());
            }
            3 if !items.is_empty() => {
                let id = random.pick(&items);
                let active = world.active(id) == Some(&true);
                world.set_active(id, !active);
            }
            4 if !items.is_empty() => {
                let id = random.pick(&items);
                world.raise(id);
            }
            5 if !rectangles.is_empty() => {
                let id = random.pick(&rectangles);
                if world.contains(id) {
                    world[id].size = random.size();
                }
            }
            6 => {
                let id = random.pick(&containers);
                world.set_layout(id, random.layout());
            }
            7 if !items.is_empty() => {
                let id = random.pick(&items);
                let parent = random.pick(&containers);
                if world.contains(id)
                    && world.contains(parent)
                    && !world.tree.is_within(
                        world.row(parent).expect("there"),
                        id.index,
                    )
                {
                    world.set_parent(id, Some(parent));
                }
            }
            8 if items.len() > 40 => {
                let id = random.pick(&items);
                world.remove(id);
            }
            // A container becomes a plain item, or its layout is taken
            // back; either can be made a container again by case 6.
            9 => {
                let id = random.pick(&containers);
                if random.below(2) == 0 {
                    world.set_layout(id, Layout::new().grow(1.0));
                } else {
                    world.clear_layout(id);
                }
            }
            // Activity written as a timeline writes it: sometimes the
            // same value again.
            10 if !items.is_empty() => {
                let id = random.pick(&items);
                let flip = random.below(2) == 0;
                let active = world.active_mut(id).expect("there");
                *active ^= flip;
            }
            // A rectangle written without changing anything.
            11 if !rectangles.is_empty() => {
                let id = random.pick(&rectangles);
                if world.contains(id) {
                    let _written = &mut world[id];
                }
            }
            _ => {}
        }
        items.retain(|&id| world.contains(id));
        containers.retain(|&id| world.contains(id));
        if step % 3 == 0 {
            world.update();
            check_against_cephal(&world);
        }
    }
    assert!(world.len() > 40, "the world grew to {}", world.len());
}
