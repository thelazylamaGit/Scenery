//! `each` over more rows than are made: which are, that nothing seen
//! jumps as the rest are measured, and what works though a row isn't
//! there.
#![cfg(feature = "reactive")]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use kurbo::{Rect, Size, Vec2};
use scenery_ui::accesskit::TreeUpdate;
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Display, FlexDirection, Overflow, Styled, px,
};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, Modifiers, NamedKey};
use scenery_ui::{
    Div, NodeBuilder, NodeId, ParentBuilder, Role, RwSignal,
    ScrollPhase, div, each, show, text,
};

const FRAME: Duration = Duration::from_millis(16);

/// How tall item `id`'s row is: from 20 to 68 px, in no order.
fn height(id: u32) -> f64 {
    f64::from(20 + (id.wrapping_mul(2_654_435_761) >> 24) % 7 * 8)
}

/// A row naming its item, with something to focus.
fn row(id: u32) -> Div {
    let height = height(id);
    div()
        .height(px(height))
        .flex_shrink(0.0)
        .focusable(true)
        .child(text(id.to_string()))
}

struct List {
    h: Harness,
    node: NodeId,
    items: RwSignal<Vec<u32>>,
}

/// A list 300 px tall and what is in `items`, each a `row`.
fn list_of(
    items: Vec<u32>,
    style: impl Fn(Div) -> Div,
    row: impl Fn(u32) -> Div + 'static,
) -> List {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 400.0));
    let items = RwSignal::new(items);
    let list =
        div().height(px(300.0)).overflow_y(Overflow::Auto).child(
            each(move || items.get(), |id| *id, row).virtualized(),
        );
    let node = h.mount(style(list));
    h.frame();
    List { h, node, items }
}

fn list(count: u32) -> List {
    list_of((0..count).collect(), |list| list, row)
}

impl List {
    /// The rows made, by item, where they are in the window.
    fn made(&self) -> BTreeMap<u32, Rect> {
        self.rows().collect()
    }

    /// The same, in order.
    fn rows(&self) -> impl Iterator<Item = (u32, Rect)> {
        let ui = self.h.ui();
        ui.children(self.node).filter_map(|row| {
            let label = ui.children(row).next()?;
            let item = ui.text(label)?.parse().ok()?;
            Some((item, self.h.rect(row)))
        })
    }

    fn row(&self, item: u32) -> NodeId {
        let ui = self.h.ui();
        ui.children(self.node)
            .find(|&row| {
                let label = ui.children(row).next();
                label.and_then(|label| ui.text(label))
                    == Some(&item.to_string())
            })
            .unwrap_or_else(|| panic!("row {item} isn't made"))
    }

    fn offset(&self) -> f64 {
        self.h.ui().scroll_offset(self.node).unwrap().y
    }

    fn scroll_to(&mut self, to: f64) {
        self.h.ui_mut().scroll_to(self.node, Vec2::new(0.0, to));
        self.h.frame();
    }

    /// Those that can be seen, after checking that they are the items
    /// one after the other, with nothing between them.
    fn seen(&self) -> BTreeMap<u32, Rect> {
        let port = self.h.rect(self.node);
        let items = self.items.get_untracked();
        let mut below = f64::NEG_INFINITY;
        let mut previous = None;
        let mut seen = BTreeMap::new();
        for (item, rect) in self.rows() {
            assert!(rect.y0 >= below, "{item} is over another");
            below = rect.y1;
            if rect.y1 <= port.y0 || rect.y0 >= port.y1 {
                continue;
            }
            let at = items.iter().position(|it| *it == item).unwrap();
            match previous.replace((at, rect.y1)) {
                None => assert!(rect.y0 <= port.y0, "a gap before"),
                Some((before, bottom)) => {
                    assert_eq!(before + 1, at, "one is missing");
                    assert!((rect.y0 - bottom).abs() < 1.5);
                }
            }
            seen.insert(item, rect);
        }
        let last = previous.map(|(at, _)| at + 1);
        assert!(
            below >= port.y1.min(below) && last.is_some()
                || items.is_empty(),
            "nothing shows"
        );
        if last != Some(items.len()) {
            let bottom = previous.map_or(0.0, |(_, y)| y);
            assert!(bottom >= port.y1, "a gap at the end");
        }
        seen
    }

    fn key(&mut self, key: NamedKey) {
        self.h.key(Key::Named(key));
        self.h.frame();
    }

    fn focused(&self) -> Option<u32> {
        let ui = self.h.ui();
        let row = ui.focused(self.h.window())?;
        ui.text(ui.children(row).next()?)?.parse().ok()
    }
}

#[test]
fn only_the_rows_near_the_view_are_made() {
    let mut l = list(100_000);
    let made = l.made();
    assert!(made.len() < 30, "{} are made", made.len());
    assert!(made.contains_key(&0) && made.contains_key(&99_999));
    let last = *l.seen().keys().next_back().unwrap();
    assert_eq!(l.seen().len(), last as usize + 1);

    // Far away at once, and none of it is empty.
    l.scroll_to(1_500_000.0);
    let seen = l.seen();
    assert!(*seen.keys().next().unwrap() > 20_000);
    assert!(l.made().len() < 30);
    // A rest is a rest.
    l.h.settle();
    assert_eq!(l.h.ui().next_frame(), None);
}

#[test]
fn a_list_shorter_than_its_view_is_all_there() {
    let mut l = list(3);
    assert_eq!(l.made().len(), 3);
    assert_eq!(l.h.ui().children(l.node).count(), 3, "no boxes");
    l.items.set(vec![]);
    l.h.frame();
    assert_eq!(l.h.ui().children(l.node).count(), 0);
    l.items.set(vec![7]);
    l.h.frame();
    assert_eq!(l.made().len(), 1);
}

/// Whatever is seen in one frame and the next moved by exactly what was
/// scrolled, though the rows around it were only guessed at.
#[test]
fn what_is_seen_moves_only_as_it_is_scrolled() {
    let mut l = list(20_000);
    l.scroll_to(200_000.0);
    for (at, by) in [-7.0, 40.0, -90.0, 133.0, -200.0]
        .iter()
        .cycle()
        .enumerate()
    {
        if at == 400 {
            break;
        }
        let before = l.seen();
        let to = l.offset() + by;
        l.scroll_to(to);
        let mut kept = 0;
        for (item, rect) in l.seen() {
            if let Some(was) = before.get(&item) {
                let moved = rect.y0 - was.y0;
                assert_eq!(moved, -by, "{item} at {at}");
                kept += 1;
            }
        }
        assert!(kept > 0, "{at}: {:?}, {before:?}", l.seen());
    }
}

/// Rows of text aren't whole pixels tall, and a screen's pixels needn't
/// be whole either: the row held is still exact.
#[test]
fn rows_of_a_fraction_of_a_pixel_are_held_too() {
    let mut l = list_of(
        (0..20_000).collect(),
        |list| list,
        |id| row(id).height(px(height(id) + 0.3)),
    );
    let window = l.h.window();
    let size = Size::new(200.0, 400.0);
    l.h.ui_mut().set_viewport(window, size, 1.5);
    l.scroll_to(200_000.0);
    for _ in 0..200 {
        let before = l.seen();
        // Two whole pixels of the screen's at a time.
        let to = l.offset() - 4.0 / 1.5;
        l.scroll_to(to);
        let now = l.seen();
        let moved = |item| now.get(item).map(|r| r.y0);
        for (item, was) in &before {
            let Some(now) = moved(item) else { continue };
            let off = (now - was.y0 - 4.0 / 1.5).abs();
            assert!(off < 1.0 / 1.5 + 1e-6, "{item} by {off}");
        }
        let (first, was) = before.first_key_value().unwrap();
        let by = moved(first).unwrap() - was.y0;
        assert!((by - 4.0 / 1.5).abs() < 1e-6, "{first} by {by}");
    }
}

#[test]
fn what_is_seen_stays_as_items_come_and_go_above() {
    let mut l = list(5_000);
    l.scroll_to(60_000.0);
    let before = l.seen();
    // More above, some gone, and the rest in another order.
    l.items.update(|items| {
        items.splice(0..0, 10_000..10_400);
        items.drain(500..700);
        items[..300].reverse();
    });
    l.h.frame();
    assert_eq!(l.seen(), before);

    // The one held goes: the next takes its place.
    let first = *before.keys().next().unwrap();
    l.items.update(|items| items.retain(|item| *item != first));
    l.h.frame();
    let next = l.seen();
    let second = next.keys().next().unwrap();
    assert_eq!(*second, first + 1);
    assert_eq!(next[second].y0, before[&first].y0);

    // At the very top, what is added shows.
    l.scroll_to(0.0);
    l.items.update(|items| items.insert(0, 77_777));
    l.h.frame();
    assert_eq!(l.offset(), 0.0);
    assert!(l.seen().contains_key(&77_777));
}

#[test]
fn a_filtered_list_shows_what_is_left() {
    let mut l = list(50_000);
    l.scroll_to(1_000_000.0);
    let near = *l.seen().keys().next().unwrap();
    let all = l.items.get_untracked();
    let some =
        |n: u32| all.iter().copied().filter(move |i| i % n == 0);
    l.items.set(some(1_000).collect());
    l.h.frame();
    let seen = l.seen();
    let first = *seen.keys().next().unwrap();
    assert!(first.abs_diff(near) <= 2_000, "{first}, not {near}");
    l.items.set(some(40_000).collect());
    l.h.frame();
    assert_eq!(l.seen().len(), 2);
    assert_eq!(l.offset(), 0.0);
    l.items.set(all.clone());
    l.h.frame();
    l.seen();
}

/// The same as a list whose rows are all made, after anything.
#[test]
fn rows_are_in_order_after_random_changes() {
    let mut l = list(300);
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let mut fresh = 1_000;
    for _ in 0..600 {
        let count = l.items.with_untracked(Vec::len);
        match next(6) {
            0 if count > 0 => {
                let from = next(count);
                let to = (from + next(40)).min(count);
                l.items.update(|items| drop(items.drain(from..to)));
            }
            1 => {
                let new = 1 + next(40) as u32;
                let at = next(count + 1);
                l.items.update(|items| {
                    items.splice(at..at, fresh..fresh + new);
                });
                fresh += new;
            }
            2 if count > 1 => l.items.update(|items| {
                items.swap(next(count), next(count));
            }),
            3 if count > 1 => l.items.update(|items| {
                let at = next(count);
                items.rotate_left(at);
            }),
            _ => {
                let to = l.offset() + next(900) as f64 - 450.0;
                l.h.ui_mut().scroll_to(l.node, Vec2::new(0.0, to));
            }
        }
        l.h.frame();
        l.seen();
        let items = l.items.get_untracked();
        let order: Vec<_> = l
            .rows()
            .map(|(item, _)| {
                items.iter().position(|it| *it == item).unwrap()
            })
            .collect();
        assert!(order.is_sorted(), "{order:?}");
    }
}

#[test]
fn gaps_and_margins_are_part_of_the_heights() {
    for flex in [false, true] {
        let mut l = list_of(
            (0..2_000).collect(),
            |list| match flex {
                true => list
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .gap(px(6.0)),
                false => list,
            },
            move |id| match flex {
                true => row(id),
                false => row(id).margin((px(9.0), px(0.0))),
            },
        );
        l.scroll_to(30_000.0);
        for by in [-50.0, -130.0, 70.0, -200.0] {
            let before = l.made();
            l.scroll_to(l.offset() + by);
            for (item, rect) in l.made() {
                if let Some(was) = before.get(&item)
                    && was.y1 > 0.0
                    && was.y0 < 300.0
                {
                    assert_eq!(rect.y0 - was.y0, -by, "{item}");
                }
            }
        }
        // It ends where it would with every row made.
        l.scroll_to(f64::INFINITY);
        let bottom = l.made()[&1_999].y1;
        l.items.set((1_990..2_000).collect());
        l.h.frame();
        l.scroll_to(f64::INFINITY);
        assert_eq!(l.rows().count(), 10);
        assert_eq!(l.made()[&1_999].y1, bottom);
    }
}

#[test]
fn rows_that_change_height_above_move_nothing_seen() {
    let tall = RwSignal::new(false);
    let mut l = list_of(
        (0..500).collect(),
        |list| list,
        move |id| {
            row(id).height(move || {
                px(height(id) + if tall.get() { 11.0 } else { 0.0 })
            })
        },
    );
    l.scroll_to(9_000.0);
    let before = l.seen();
    tall.set(true);
    l.h.frame();
    let (first, rect) = before.first_key_value().unwrap();
    assert_eq!(l.seen()[first].y0, rect.y0);
    // Near the end too, where the shrunken list reaches less far.
    l.scroll_to(f64::INFINITY);
    l.scroll_to(l.offset() - 400.0);
    let before = l.seen();
    tall.set(false);
    l.h.frame();
    let (first, rect) = before.first_key_value().unwrap();
    assert_eq!(l.seen()[first].y0, rect.y0);
}

#[test]
fn a_header_above_scrolls_with_it() {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 300.0));
    let tall = RwSignal::new(100.0);
    let page = h.mount(
        div()
            .height(px(300.0))
            .overflow_y(Overflow::Auto)
            .child(div().height(move || px(tall.get())))
            .child(div().child(
                each(|| 0..5_000_u32, |id| *id, row).virtualized(),
            )),
    );
    h.frame();
    h.ui_mut().scroll_to(page, Vec2::new(0.0, 20_000.0));
    h.frame();
    let list = h.ui().children(page).nth(1).unwrap();
    let place = |h: &Harness| {
        let rows = h.ui().children(list);
        let mut seen = rows.filter(|&row| {
            let rect = h.rect(row);
            rect.y1 > 0.0 && rect.y0 < 300.0
        });
        let row = seen.next().unwrap();
        (row, h.rect(row))
    };
    let before = place(&h);
    tall.set(260.0);
    h.frame();
    assert_eq!(place(&h), before);
}

#[test]
fn it_glides_to_both_ends_exactly() {
    let mut l = list(10_000);
    let first = l.row(0);
    l.h.ui_mut().focus(first);
    for _ in 0..2 {
        l.h.key(Key::Named(NamedKey::End));
        while l.h.ui().next_frame().is_some() {
            l.h.wait(FRAME);
            l.seen();
        }
        let seen = l.seen();
        assert_eq!(seen[&9_999].y1, 300.0);
        l.h.key(Key::Named(NamedKey::Home));
        while l.h.ui().next_frame().is_some() {
            l.h.wait(FRAME);
            l.seen();
        }
        assert_eq!(l.offset(), 0.0);
        assert_eq!(l.seen()[&0].y0, 0.0);
    }
}

#[test]
fn a_flick_coasts_over_rows_never_seen() {
    let mut l = list(10_000);
    l.scroll_to(100_000.0);
    l.h.move_to((50.0, 100.0));
    let pixels = |y| {
        ScrollDelta::PixelDelta(dpi::PhysicalPosition::new(0.0, y))
    };
    l.h.scroll_in(pixels(0.0), ScrollPhase::Started);
    for _ in 0..5 {
        l.h.wait(FRAME);
        l.h.scroll_in(pixels(60.0), ScrollPhase::Moved);
    }
    l.h.scroll_in(pixels(0.0), ScrollPhase::Ended);
    l.h.wait(FRAME);
    let mut last = f64::INFINITY;
    let mut frames = 0;
    while l.h.ui().next_frame().is_some() && frames < 600 {
        let before = l.seen();
        l.h.wait(FRAME);
        // By how much a row seen in both went.
        let went = l.seen().iter().find_map(|(item, rect)| {
            Some(rect.y0 - before.get(item)?.y0)
        });
        let went = went.expect("not that fast");
        assert!((0.0..=last + 1.0).contains(&went), "{went}, {last}");
        last = went;
        frames += 1;
    }
    assert!(frames > 30, "{frames}");
}

#[test]
fn tab_goes_on_from_a_row_scrolled_away() {
    let mut l = list(10_000);
    let row = l.row(5);
    l.h.ui_mut().focus(row);
    l.scroll_to(150_000.0);
    assert_eq!(l.focused(), Some(5), "it is still there");
    assert!(l.h.rect(row).y1 < 0.0);
    l.key(NamedKey::Tab);
    assert_eq!(l.focused(), Some(6));
    assert!(l.seen().contains_key(&6), "and in view again");
    // On and on, each made in time.
    for item in 7..60 {
        l.key(NamedKey::Tab);
        assert_eq!(l.focused(), Some(item));
        assert!(l.seen().contains_key(&item));
    }
}

#[test]
fn tab_enters_at_the_ends() {
    let mut h = list(10_000);
    h.scroll_to(150_000.0);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(0));
    let window = h.h.window();
    h.h.ui_mut().blur(window);
    let root = h.h.root();
    let after = div().focusable(true).height(px(10.0));
    let after = h.h.ui_mut().mount(root, after).unwrap();
    h.h.frame();
    h.h.ui_mut().focus(after);
    h.h.hold(Modifiers::SHIFT);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(9_999));
    assert_eq!(h.seen()[&9_999].y1, 300.0);
}

#[test]
fn a_row_can_be_gone_to_before_it_is_made() {
    let mut l = list(50_000);
    let window = l.h.window();
    for row in [30_000, 29_000, 29_001, 49_999, 0] {
        assert!(l.h.ui_mut().scroll_to_row(l.node, row));
        assert!(l.h.ui().next_frame().is_some());
        l.h.frame();
        let seen = l.seen();
        let rect = seen[&(row as u32)];
        assert!(rect.y0 >= 0.0 && rect.y1 <= 300.0, "{row}: {rect}");
        // Only its scrollbar has more to do.
        l.h.settle();
        assert_eq!(l.seen()[&(row as u32)], rect);
    }
    // One just added, and past the end.
    l.items.update(|items| items.push(70_000));
    l.h.ui_mut().scroll_to_row(l.node, 50_000);
    l.h.frame();
    assert_eq!(l.seen()[&70_000].y1, 300.0);
    l.h.ui_mut().scroll_to_row(l.node, usize::MAX);
    l.h.frame();
    let root = l.h.ui().content(window);
    assert!(!l.h.ui_mut().scroll_to_row(root, 0), "no list there");
}

#[test]
fn rows_may_come_and_go_in_their_items() {
    let odd = RwSignal::new(true);
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 300.0));
    let list = h.mount(
        div().height(px(300.0)).overflow_y(Overflow::Auto).child(
            each(
                || 0..4_000_u32,
                |id| *id,
                move |id| {
                    show(
                        move || id % 2 == 0 || odd.get(),
                        move || row(id),
                    )
                },
            )
            .virtualized(),
        ),
    );
    h.frame();
    let items = |h: &Harness| -> Vec<u32> {
        let ui = h.ui();
        ui.children(list)
            .filter(|&row| {
                let rect = h.rect(row);
                rect.y1 > 0.0 && rect.y0 < 300.0
            })
            .map(|row| {
                let label = ui.children(row).next().expect("a row");
                ui.text(label).unwrap().parse().unwrap()
            })
            .collect()
    };
    h.ui_mut().scroll_to(list, Vec2::new(0.0, 40_000.0));
    h.frame();
    let before = items(&h);
    assert!(before.windows(2).all(|two| two[0] + 1 == two[1]));
    odd.set(false);
    h.frame();
    let after = items(&h);
    assert!(after.windows(2).all(|two| two[0] + 2 == two[1]));
    assert!(after[0].abs_diff(before[0]) <= 1);
}

#[test]
fn assistive_technology_is_told_how_many_there_are() {
    let mut l = list_of(
        (0..10_000).collect(),
        |list| list.role(Role::List).aria_label("Things"),
        |id| row(id).role(Role::ListItem).aria_label(id.to_string()),
    );
    let window = l.h.window();
    l.h.ui_mut().set_accessible(window, true);
    l.scroll_to(100_000.0);
    let update = l.h.ui_mut().take_access_update(window).unwrap();
    let named = |update: &TreeUpdate, name: &str| {
        let mut nodes = update.nodes.iter().map(|(_, node)| node);
        nodes.find(|n| n.label() == Some(name)).unwrap().clone()
    };
    let things = named(&update, "Things");
    assert_eq!(things.size_of_set(), Some(10_000));
    let seen = l.seen();
    for &item in seen.keys() {
        let row = named(&update, &item.to_string());
        assert_eq!(row.position_in_set(), Some(item as usize));
    }
    // One gone before them moves every place.
    l.items.update(|items| {
        items.remove(3);
    });
    l.h.frame();
    let update = l.h.ui_mut().take_access_update(window).unwrap();
    let item = *seen.keys().next().unwrap();
    let row = named(&update, &item.to_string());
    assert_eq!(row.position_in_set(), Some(item as usize - 1));
    let things = named(&update, "Things");
    assert_eq!(things.size_of_set(), Some(9_999));
}

#[test]
fn scrolls_are_told_once_a_frame_and_shown_in_it() {
    let mut h = Harness::new();
    let told = Rc::new(RefCell::new(Vec::new()));
    let y = RwSignal::new(0.0);
    let log = Rc::clone(&told);
    let outer = Rc::clone(&told);
    let page = h.mount(
        div()
            .on_scroll(move |_, _| {
                outer.borrow_mut().push((-1.0, -1.0));
            })
            .child(
                div()
                    .height(px(100.0))
                    .overflow_y(Overflow::Auto)
                    .child(div().height(px(500.0)))
                    .on_scroll(move |_, scroll| {
                        y.set(scroll.offset.y);
                        let end = scroll.end.y;
                        log.borrow_mut().push((scroll.offset.y, end));
                    }),
            )
            .child(move || y.get().to_string()),
    );
    h.frame();
    let list = h.ui().children(page).next().unwrap();
    let label = h.ui().children(page).nth(1).unwrap();
    let take = || std::mem::take(&mut *told.borrow_mut());
    assert_eq!(take(), []);
    h.ui_mut().scroll_to(list, Vec2::new(0.0, 30.0));
    h.ui_mut().scroll_to(list, Vec2::new(0.0, 50.0));
    h.frame();
    assert_eq!(take(), [(50.0, 400.0)]);
    assert_eq!(h.ui().text(label), Some("50"));
    h.settle();
    assert_eq!(take(), []);
    // As far as it goes, and not again for asking for more.
    h.ui_mut().scroll_to(list, Vec2::new(0.0, 9_000.0));
    h.frame();
    assert_eq!(take(), [(400.0, 400.0)]);
    h.ui_mut().scroll_to(list, Vec2::new(0.0, 9_000.0));
    h.frame();
    assert_eq!(take(), []);
    // Content that shrinks takes the offset with it, and says so.
    let inner = h.ui().children(list).next().unwrap();
    h.ui_mut().set_style(inner, |s| s.height(px(300.0)));
    h.frame();
    assert_eq!(take(), [(200.0, 200.0)]);
}
