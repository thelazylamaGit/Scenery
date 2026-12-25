//! Nodes that come and go: `show`, `each`, and `Selector`.
#![cfg(feature = "reactive")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use scenery_ui::harness::Harness;
use scenery_ui::style::{Display, Styled, Tailwind, pct, px};
use scenery_ui::{
    Div, Effect, Flags, IntoChild, NodeBuilder, NodeId,
    ParentBuilder, RwSignal, Selector, Ui, div, each, on_cleanup,
    show, text,
};

mod css {
    scenery_ui::css!(
        ".row { opacity: 1; }
         .row:first-child { opacity: 0.25; }
         .row:last-child { opacity: 0.75; }"
    );
}

/// Counts calls, and hands out a handle to count with.
#[derive(Clone, Default)]
struct Calls(Rc<Cell<u32>>);

impl Calls {
    fn add(&self) {
        self.0.set(self.0.get() + 1);
    }

    /// How many since this was last asked.
    fn take(&self) -> u32 {
        self.0.take()
    }
}

/// The text of everything in `id`, in order.
fn texts(ui: &Ui, id: NodeId) -> Vec<String> {
    ui.descendants(id)
        .filter_map(|id| ui.text(id).map(str::to_owned))
        .collect()
}

fn children(ui: &Ui, id: NodeId) -> Vec<NodeId> {
    ui.children(id).collect()
}

#[test]
fn show_puts_nodes_in_where_it_is_and_takes_them_out() {
    let mut h = Harness::new();
    let open = RwSignal::new(false);
    let made = Calls::default();
    let counted = made.clone();
    let id = h.mount(div().child("before").child(show(
        move || open.get(),
        move || {
            counted.add();
            "shown"
        },
    )));
    let after = h.ui_mut().mount(id, text("after")).unwrap();
    h.frame();
    assert_eq!(texts(h.ui(), id), ["before", "after"]);
    let closed = h.ui().rect(after).unwrap();

    open.set(true);
    h.frame();
    assert_eq!(texts(h.ui(), id), ["before", "shown", "after"]);
    assert!(h.ui().rect(after).unwrap().y0 > closed.y0);
    open.set(true);
    h.frame();
    assert_eq!(made.take(), 1, "it already held");

    open.set(false);
    h.frame();
    assert_eq!(texts(h.ui(), id), ["before", "after"]);
    assert_eq!(h.ui().rect(after).unwrap(), closed);
    assert!(!h.ui().next_frame().is_some());
}

#[test]
fn show_drops_what_it_made_and_shows_its_fallback() {
    let mut h = Harness::new();
    let open = RwSignal::new(true);
    let gone = Calls::default();
    let counted = gone.clone();
    let id = h.mount(
        div().child(
            show(
                move || open.get(),
                move || {
                    let counted = counted.clone();
                    on_cleanup(move || counted.add());
                    "open"
                },
            )
            .fallback(|| "closed"),
        ),
    );
    assert_eq!(texts(h.ui(), id), ["open"], "before a frame");
    open.set(false);
    h.frame();
    assert_eq!(texts(h.ui(), id), ["closed"]);
    assert_eq!(gone.take(), 1);
    open.set(true);
    h.frame();
    assert_eq!(texts(h.ui(), id), ["open"]);
    h.ui_mut().remove(id).unwrap();
    assert_eq!(gone.take(), 1);

    let fixed = h.mount(
        div()
            .child(show(false, || "never"))
            .child(show(true, || "always")),
    );
    assert_eq!(texts(h.ui(), fixed), ["always"]);
}

#[test]
fn nothing_in_a_show_runs_once_its_condition_fails() {
    let mut h = Harness::new();
    let user = RwSignal::new(Some("Ada"));
    let name = move || user.get().expect("there is a user");
    // Made first, so that it would also be told first.
    let outer = h.mount(div().child(show(
        move || user.with(Option::is_some),
        move || {
            Effect::new(move || {
                name();
            });
            div().child(name).child(show(
                move || name().len() > 1,
                move || div().width(move || px(name().len() as f64)),
            ))
        },
    )));
    h.frame();
    user.set(Some("Grace"));
    h.frame();
    assert_eq!(texts(h.ui(), outer), ["Grace"]);
    user.set(None);
    h.frame();
    assert_eq!(h.ui().children(outer).count(), 0);
}

#[test]
fn nothing_in_a_show_runs_once_an_effect_fails_its_condition() {
    let mut h = Harness::new();
    let quit = RwSignal::new(false);
    let user = RwSignal::new(Some("Ada"));
    Effect::new(move || {
        if quit.get() {
            user.set(None);
        }
    });
    let outer = h.mount(div().child(show(
        move || user.with(Option::is_some),
        move || {
            // Woken by the same signal, after the one above.
            Effect::new(move || {
                quit.get();
                user.get().expect("there is a user");
            });
            "signed in"
        },
    )));
    h.frame();
    quit.set(true);
    h.frame();
    assert_eq!(h.ui().children(outer).count(), 0);
}

#[test]
fn each_keeps_the_rows_whose_keys_stay() {
    let mut h = Harness::new();
    let items = RwSignal::new(vec!["a", "b", "c", "d"]);
    let (made, gone) = (Calls::default(), Calls::default());
    let (make, go) = (made.clone(), gone.clone());
    let list = h.mount(div().child(each(
        move || items.get(),
        |item| *item,
        move |item| {
            make.add();
            let go = go.clone();
            on_cleanup(move || go.add());
            item
        },
    )));
    assert_eq!(texts(h.ui(), list), ["a", "b", "c", "d"]);
    assert_eq!(made.take(), 4);
    h.frame();
    let [a, b, c, d] = children(h.ui(), list)[..] else {
        panic!("four rows");
    };

    items.set(vec!["d", "a", "e", "c"]);
    h.frame();
    assert_eq!(texts(h.ui(), list), ["d", "a", "e", "c"]);
    let now = children(h.ui(), list);
    assert_eq!([now[0], now[1], now[3]], [d, a, c]);
    assert!(!h.ui().contains(b));
    assert_eq!((made.take(), gone.take()), (1, 1));

    items.update(Vec::clear);
    h.frame();
    assert_eq!(h.ui().children(list).count(), 0);
    assert_eq!(gone.take(), 4);
}

#[test]
fn a_row_keeps_its_state_as_it_moves() {
    let mut h = Harness::new();
    let items = RwSignal::new(vec![1, 2, 3]);
    let list = h.mount(div().child(each(
        move || items.get(),
        |item| *item,
        |_| {
            let count = RwSignal::new(0);
            div()
                .focusable(true)
                .size(10)
                .on_click(move |_| count.update(|n| *n += 1))
                .child(move || count.get().to_string())
        },
    )));
    h.frame();
    let third = children(h.ui(), list)[2];
    h.click(third);
    items.set(vec![3, 1, 2]);
    h.frame();
    assert_eq!(texts(h.ui(), list), ["1", "0", "0"]);
    assert_eq!(children(h.ui(), list)[0], third);
    let flags = h.ui().flags(third).unwrap();
    assert!(flags.contains(Flags::FOCUS));
}

#[test]
fn markers_are_not_children() {
    let mut h = Harness::new();
    let (open, items) =
        (RwSignal::new(false), RwSignal::new(vec![1, 2, 3]));
    let row = || div().class(css::row).size(5);
    let list = h.mount(
        div()
            .child(show(move || open.get(), row))
            .child(each(move || items.get(), |i| *i, move |_| row()))
            .child(show(move || open.get(), row)),
    );
    h.frame();
    assert_eq!(h.ui().children(list).count(), 3);
    assert_eq!(h.ui().descendants(list).count(), 4);
    let opacities = |h: &Harness| -> Vec<f64> {
        children(h.ui(), list)
            .iter()
            .map(|&id| h.ui().style(id).unwrap().opacity)
            .collect()
    };
    assert_eq!(opacities(&h), [0.25, 1.0, 0.75]);
    open.set(true);
    h.frame();
    assert_eq!(opacities(&h), [0.25, 1.0, 1.0, 1.0, 0.75]);
    open.set(false);
    items.set(vec![9, 2]);
    h.frame();
    assert_eq!(opacities(&h), [0.25, 0.75]);

    // A lone marker doesn't stop the one node being both.
    let alone = h.mount(
        div()
            .child(show(false, row))
            .child(row())
            .child(show(false, row)),
    );
    h.frame();
    let only = children(h.ui(), alone)[0];
    let style = h.ui().style(only).unwrap();
    assert_eq!(style.opacity, 0.75);
}

#[test]
fn a_gap_is_only_between_nodes() {
    let mut h = Harness::new();
    let box_ = || div().width(px(10.0)).height(px(10.0));
    let row = h.mount(
        div()
            .display(Display::Flex)
            .column_gap(px(5.0))
            .child(show(false, box_))
            .child(box_())
            .child(each(|| 0..0, |i: &i32| *i, move |_| box_()))
            .child(box_()),
    );
    h.frame();
    let rects: Vec<_> = children(h.ui(), row)
        .iter()
        .map(|&id| h.ui().rect(id).unwrap().x0)
        .collect();
    assert_eq!(rects, [0.0, 15.0]);
    let empty = h.mount(div().child(show(false, box_)));
    h.frame();
    assert_eq!(h.ui().rect(empty).unwrap().height(), 0.0);
}

#[test]
fn rows_and_branches_may_themselves_come_and_go() {
    let mut h = Harness::new();
    let items = RwSignal::new(vec![1, 2, 3, 4]);
    let even = RwSignal::new(true);
    let row = move |n: i32| {
        show(
            move || even.get() == (n % 2 == 0),
            move || {
                each(
                    move || 0..n,
                    |i| *i,
                    move |i| format!("{n}.{i}"),
                )
            },
        )
    };
    let id = h.mount(
        div()
            .child("[")
            .child(
                show(
                    move || items.with(|items| !items.is_empty()),
                    move || each(move || items.get(), |n| *n, row),
                )
                .fallback(|| "none"),
            )
            .child("]"),
    );
    let shown = |h: &Harness| texts(h.ui(), id).join(" ");
    assert_eq!(shown(&h), "[ 2.0 2.1 4.0 4.1 4.2 4.3 ]");
    items.set(vec![4, 3, 2, 1]);
    h.frame();
    assert_eq!(shown(&h), "[ 4.0 4.1 4.2 4.3 2.0 2.1 ]");
    even.set(false);
    h.frame();
    assert_eq!(shown(&h), "[ 3.0 3.1 3.2 1.0 ]");
    items.set(vec![1, 5, 3]);
    h.frame();
    assert_eq!(shown(&h), "[ 1.0 5.0 5.1 5.2 5.3 5.4 3.0 3.1 3.2 ]");
    items.set(Vec::new());
    h.frame();
    assert_eq!(shown(&h), "[ none ]");
    items.set(vec![1]);
    h.frame();
    assert_eq!(shown(&h), "[ 1.0 ]");
}

/// A row of each kind, for a list between two fixed nodes.
fn mixed(items: RwSignal<Vec<usize>>, odd: RwSignal<bool>) -> Div {
    let block = |n: usize| {
        div()
            .class(css::row)
            .width(px(20.0))
            .height(px(5.0 + n as f64))
            .child(n.to_string())
    };
    div()
        .child(block(100))
        .child(each(
            move || items.get(),
            |n| *n,
            move |n| match n % 3 {
                0 => block(n).into_child(),
                1 => show(move || odd.get(), move || block(n))
                    .into_child(),
                _ => show(move || !odd.get(), move || block(n))
                    .fallback(move || block(n + 1_000))
                    .into_child(),
            },
        ))
        .child(block(200))
}

#[test]
fn any_change_ends_as_if_built_so() {
    let mut seed = 1_u32;
    let mut next = move |below: usize| {
        seed =
            seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % below
    };
    let mut h = Harness::new();
    let items = RwSignal::new(Vec::new());
    let odd = RwSignal::new(false);
    let list = h.mount(mixed(items, odd));
    for step in 0..200 {
        items.update(|items| {
            for _ in 0..next(4) {
                let at = next(items.len() + 1);
                match next(5) {
                    // Keys may repeat.
                    0 | 1 => items.insert(at, next(12)),
                    2 if at < items.len() => {
                        items.remove(at);
                    }
                    3 if at < items.len() => {
                        let item = items.remove(at);
                        items.insert(next(items.len() + 1), item);
                    }
                    4 if next(8) == 0 => items.reverse(),
                    _ => {}
                }
            }
        });
        if next(3) == 0 {
            odd.update(|odd| *odd = !*odd);
        }
        h.frame();

        let mut fresh = Harness::new();
        let expected = fresh.mount(mixed(items, odd));
        fresh.frame();
        let drawn = |h: &Harness, id| -> Vec<_> {
            h.ui()
                .descendants(id)
                .map(|id| {
                    let style = h.ui().style(id).unwrap();
                    let text = h.ui().text(id).map(str::to_owned);
                    (text, h.ui().rect(id).unwrap(), style.opacity)
                })
                .collect()
        };
        assert_eq!(
            drawn(&h, list),
            drawn(&fresh, expected),
            "step {step}: {:?}",
            items.get()
        );
    }
}

#[test]
fn rows_the_application_removed_or_moved_dont_stop_the_rest() {
    let mut h = Harness::new();
    let items = RwSignal::new(vec!["a", "b", "c", "d"]);
    let list = h.mount(div().child(each(
        move || items.get(),
        |item| *item,
        |item| item,
    )));
    let elsewhere = h.mount(div());
    let rows = children(h.ui(), list);
    h.ui_mut().remove(rows[1]).unwrap();
    h.ui_mut().append(elsewhere, rows[2]).unwrap();
    items.set(vec!["e", "b", "c", "d", "a"]);
    h.frame();
    assert_eq!(texts(h.ui(), list), ["e", "d", "a"]);
    assert_eq!(texts(h.ui(), elsewhere), ["c"]);
}

#[test]
fn a_selector_runs_only_the_closures_whose_answer_changes() {
    let mut h = Harness::new();
    let selected = RwSignal::new(3);
    let selector = Selector::new(move || selected.get());
    let ran = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&ran);
    let list = h.mount(div().child(each(
        || 0..1_000,
        |row| *row,
        move |row| {
            let log = Rc::clone(&log);
            div().width(move || {
                log.borrow_mut().push(row);
                pct(if selector.is_selected(&row) {
                    1.0
                } else {
                    0.5
                })
            })
        },
    )));
    h.frame();
    assert_eq!(ran.take().len(), 1_000);
    selected.set(7);
    assert!(selector.is_selected(&7), "at once");
    h.frame();
    let mut again = ran.take();
    again.sort_unstable();
    assert_eq!(again, [3, 7]);
    let rows = children(h.ui(), list);
    let width = |row: usize| h.ui().rect(rows[row]).unwrap().width();
    assert_eq!(width(7), 2.0 * width(3));
    selected.set(7);
    h.frame();
    assert_eq!(ran.take(), []);
}

#[test]
fn what_a_closure_makes_as_it_runs_goes_with_its_component() {
    let mut h = Harness::new();
    let held = Rc::new(());
    let again = RwSignal::new(0);
    let root = h.root();
    let keep = Rc::clone(&held);
    let view = move || {
        text(move || {
            let _ = RwSignal::new(Rc::clone(&keep));
            again.get().to_string()
        })
    };
    let id = h.ui_mut().mount_view(root, view).unwrap();
    again.set(1);
    h.frame();
    assert_eq!(Rc::strong_count(&held), 4);
    h.ui_mut().remove(id).unwrap();
    assert_eq!(Rc::strong_count(&held), 1);
}
