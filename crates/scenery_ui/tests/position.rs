//! `position`, insets, `auto` margins and `z-index` through the public
//! API.

use std::collections::HashMap;

use kurbo::{Rect, Size, Vec2};
use peniko::Color;
use scenery_render::{DisplayList, Item};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, Display, Overflow, Position, Style, Styled, Tailwind,
    auto, pct, px,
};
use scenery_ui::{Div, NodeBuilder, NodeId, ParentBuilder, Ui, div};

const RED: Color = Color::from_rgb8(255, 0, 0);

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

/// The one node in `id`.
fn only(h: &Harness, id: NodeId) -> NodeId {
    h.ui().children(id).next().expect("it has a child")
}

#[test]
fn absolute_boxes_are_placed_against_what_is_positioned() {
    let mut h = harness();
    // Static between them: it isn't what the corner is placed against.
    let panel = h.mount(
        sized(100.0, 60.0).margin(px(10.0)).relative().child(
            div().padding(px(5.0)).child(
                sized(8.0, 6.0)
                    .absolute()
                    .right(px(2.0))
                    .bottom(pct(50.0)),
            ),
        ),
    );
    h.frame();
    let between = only(&h, panel);
    let corner = only(&h, between);
    assert_eq!(h.rect(corner), Rect::new(100.0, 34.0, 108.0, 40.0));
    // It takes no space where it was.
    assert_eq!(h.rect(between).height(), 10.0);

    // No longer positioned, the panel leaves it to the window.
    h.ui_mut()
        .set_style(panel, |s| s.position(Position::Static));
    h.frame();
    assert_eq!(h.rect(corner), Rect::new(190.0, 44.0, 198.0, 50.0));
}

#[test]
fn fixed_boxes_are_placed_against_the_window() {
    let mut h = harness();
    let panel = h.mount(
        sized(50.0, 50.0)
            .margin(px(10.0))
            .relative()
            .child(div().fixed().inset((px(20.0), px(30.0)))),
    );
    h.frame();
    let cover = only(&h, panel);
    assert_eq!(h.rect(cover), Rect::new(30.0, 20.0, 170.0, 80.0));

    h.resize(Size::new(300.0, 100.0));
    h.frame();
    assert_eq!(h.rect(cover), Rect::new(30.0, 20.0, 270.0, 80.0));
}

#[test]
fn a_relative_box_moves_alone() {
    let mut h = harness();
    let moved = h.mount(
        sized(10.0, 10.0).relative().left(px(5.0)).top(px(3.0)),
    );
    let after = h.mount(sized(10.0, 10.0));
    h.frame();
    assert_eq!(h.rect(moved), Rect::new(5.0, 3.0, 15.0, 13.0));
    assert_eq!(h.rect(after), Rect::new(0.0, 10.0, 10.0, 20.0));
}

#[test]
fn auto_margins_take_what_is_to_spare() {
    let mut h = harness();
    let dialog = h.mount(
        sized(40.0, 20.0).fixed().inset(px(0.0)).margin(auto()),
    );
    let bar = h.mount(
        div()
            .flex()
            .child(sized(10.0, 10.0))
            .child(sized(10.0, 10.0).margin_left(auto())),
    );
    h.frame();
    assert_eq!(h.rect(dialog), Rect::new(80.0, 40.0, 120.0, 60.0));
    let last = h.ui().children(bar).nth(1).unwrap();
    assert_eq!(h.rect(last).x1, 200.0);
}

/// The left edges of the boxes painted, first to last.
fn painted(list: &DisplayList) -> Vec<f64> {
    list.items()
        .filter_map(|item| match item {
            Item::Rect { transform, .. } => {
                Some(transform.translation().x)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn siblings_are_painted_and_found_by_their_level() {
    let mut h = harness();
    // Each overlaps the next, and is found by its left edge.
    let at = |x: f64| {
        sized(50.0, 50.0)
            .absolute()
            .top(px(0.0))
            .left(px(x))
            .background(RED)
    };
    let top = h.mount(at(0.0).z_index(2));
    let first = h.mount(at(1.0));
    let in_flow = h.mount(
        sized(50.0, 50.0).margin_left(px(2.0)).background(RED),
    );
    let under = h.mount(at(3.0).z_index(-1));
    let second = h.mount(at(4.0));
    h.frame();
    assert_eq!(painted(&h.paint()), [3.0, 2.0, 1.0, 4.0, 0.0]);

    let point = (20.0, 20.0).into();
    for expected in [top, second, first, in_flow, under] {
        let hit = h.ui().hit_test(h.window(), point);
        assert_eq!(hit, Some(expected));
        h.ui_mut().remove(expected).unwrap();
        h.frame();
    }
}

#[test]
fn z_index_needs_a_position_or_a_flex_container() {
    let mut h = harness();
    let parent = h.mount(
        div()
            .child(sized(10.0, 10.0).background(RED).z_index(1))
            .child(
                sized(10.0, 10.0)
                    .background(RED)
                    .margin_left(px(5.0)),
            ),
    );
    h.frame();
    assert_eq!(painted(&h.paint()), [0.0, 5.0]);
    h.ui_mut().set_style(parent, |s| s.display(Display::Flex));
    h.frame();
    assert_eq!(painted(&h.paint()), [15.0, 0.0]);
}

#[test]
fn a_new_level_draws_again_all_that_is_in_it() {
    let mut h = harness();
    let panel = h.mount(
        sized(10.0, 10.0)
            .relative()
            .child(sized(30.0, 30.0).background(RED)),
    );
    h.frame();
    h.frame();
    assert!(h.ui().damage(h.window()).is_empty());
    h.ui_mut().set_style(panel, |s| s.z_index(1));
    h.frame();
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 30.0, 30.0))
    );

    h.ui_mut()
        .set_style(panel, |s| s.overflow(Overflow::Hidden));
    h.frame();
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 30.0, 30.0)),
        "what is cut off was drawn"
    );
}

/// `id` and all in it, described again with the styles in `styles`.
fn again(
    ui: &Ui,
    id: NodeId,
    styles: &HashMap<NodeId, Style>,
) -> Div {
    let node = div().style(styles[&id].clone());
    node.child(ui.children(id).map(|id| again(ui, id, styles)))
}

/// How far what is in `id` scrolls, if it does.
fn reach(h: &mut Harness, id: NodeId) -> Option<Vec2> {
    h.ui_mut().scroll_to(id, Vec2::new(1e6, 1e6));
    let reach = h.ui().scroll_offset(id);
    h.ui_mut().scroll_to(id, Vec2::ZERO);
    reach
}

/// `style` with one of its properties `n` pixels, or some other value.
fn nudged(style: Style, property: usize, n: f64) -> Style {
    match property {
        0 | 1 => style.left(px(n)),
        2 => style.top(px(n)),
        3 => style.right(px(n)),
        4 => style.left(auto()),
        5 => style.bottom(auto()),
        6 => style.left(pct(n)),
        7 => style.left(pct(n) + px(3.0)),
        8 => style.width(px(n.max(0.0))),
        9 => style.align_self(Align::End),
        10 => style.align_self(Align::Start),
        11 => style.flex_grow(n.max(0.0)),
        12 => style.translate((px(n), px(0.0))),
        13 => style.top(pct(n)),
        _ => style.margin_left(px(n)),
    }
}

/// Laying out only what changed puts every box where laying out
/// everything does, however boxes change what they are placed against.
#[test]
fn incremental_layout_equals_laying_out_afresh() {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let mut random_style = {
        let mut next = next;
        move || {
            let length = |n: usize| px(n as f64 - 10.0);
            let mut style = Style::new()
                .width(px(next(60) as f64))
                .height(px(next(30) as f64));
            if next(3) == 0 {
                style = style.display(Display::Flex);
            }
            if next(6) == 0 {
                style = style.display(Display::None);
            }
            if next(4) == 0 {
                style = style.overflow(Overflow::Scroll);
            }
            style = match next(6) {
                0 => style.position(Position::Relative),
                1 | 2 => style.position(Position::Absolute),
                3 => style.position(Position::Fixed),
                _ => style,
            };
            if next(2) == 0 {
                style = style.left(length(next(40)));
            }
            if next(2) == 0 {
                style = style.bottom(pct(next(60) as f64));
            }
            match next(5) {
                0 => style.margin_left(auto()),
                1 => style.margin_top(length(next(30))),
                2 => style.width(auto()).right(length(next(30))),
                _ => style,
            }
        }
    };

    let mut h = harness();
    let mut styles = HashMap::new();
    let top = h.mount(div());
    styles.insert(top, Style::new());
    for round in 0..1_500 {
        for _ in 0..=next(3) {
            let nodes: Vec<_> = h.ui().descendants(top).collect();
            let a = nodes[next(nodes.len())];
            let b = nodes[next(nodes.len())];
            match next(12) {
                0..=2 => {
                    let style = random_style();
                    let node = div().style(style.clone());
                    let node = h.ui_mut().mount(a, node).unwrap();
                    styles.insert(node, style);
                }
                // Refused into itself, which is fine here.
                3 => drop(h.ui_mut().append(a, b)),
                4 if nodes.len() > 25 && a != top => {
                    h.ui_mut().remove(a).unwrap();
                }
                8.. if a != top => {
                    let n = next(50) as f64 - 10.0;
                    let style =
                        nudged(styles[&a].clone(), next(15), n);
                    h.ui_mut().set_style(a, |_| style.clone());
                    styles.insert(a, style);
                }
                _ if a != top => {
                    let style = random_style();
                    h.ui_mut().set_style(a, |_| style.clone());
                    styles.insert(a, style);
                }
                _ => {}
            }
        }
        h.frame();
        let mut fresh = harness();
        let copy = fresh.mount(again(h.ui(), top, &styles));
        fresh.frame();
        let pairs =
            h.ui().descendants(top).zip(fresh.ui().descendants(copy));
        let pairs: Vec<_> = pairs.collect();
        for (a, b) in pairs {
            assert_eq!(
                h.rect(a),
                fresh.rect(b),
                "round {round}, {:?}",
                styles[&a]
            );
            assert_eq!(
                reach(&mut h, a),
                reach(&mut fresh, b),
                "round {round}, {:?} scrolls as far",
                styles[&a]
            );
        }
    }
}
