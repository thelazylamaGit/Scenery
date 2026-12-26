//! Labels: a click on one uses its control.
#![cfg(all(feature = "reactive", feature = "text-input"))]

use std::cell::Cell;
use std::rc::Rc;

use kurbo::{Point, Size};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, px};
use scenery_ui::{
    Div, Flags, IntoNode, Label, NodeBuilder, NodeId, NodeRef,
    ParentBuilder, RwSignal, div, label, show, text_input,
};

/// A box of its own, wide enough to point at.
fn square() -> Div {
    div().width(px(20.0)).height(px(20.0))
}

/// A thing to click, and how often it was.
fn counted() -> (Div, Rc<Cell<u32>>) {
    let count = Rc::new(Cell::new(0));
    let clicks = Rc::clone(&count);
    let button = square()
        .focusable(true)
        .on_click(move |_| clicks.set(clicks.get() + 1));
    (button, count)
}

fn mount(content: impl IntoNode) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let id = h.mount(content);
    h.frame();
    (h, id)
}

fn child(h: &Harness, id: NodeId, at: usize) -> NodeId {
    h.ui().children(id).nth(at).unwrap()
}

fn focused(h: &Harness) -> Option<NodeId> {
    h.ui().focused(h.window())
}

#[test]
fn a_click_on_a_label_focuses_and_clicks_what_is_in_it() {
    let (button, count) = counted();
    let (mut h, row) =
        mount(label().child(square()).child(square().child(button)));
    let words = child(&h, row, 0);
    let button = child(&h, child(&h, row, 1), 0);
    h.click(words);
    assert_eq!(count.get(), 1);
    assert_eq!(focused(&h), Some(button));
    // On the control itself it is one click, not two.
    h.click(button);
    assert_eq!(count.get(), 2);
}

#[test]
fn a_click_on_a_label_focuses_a_field() {
    let (mut h, row) =
        mount(label().child(square()).child(text_input()));
    let words = child(&h, row, 0);
    h.click(words);
    assert_eq!(focused(&h), Some(child(&h, row, 1)));
}

#[test]
fn what_else_can_have_focus_in_a_label_is_for_itself() {
    let (button, first) = counted();
    let (other, second) = counted();
    let (mut h, row) = mount(label().child(button).child(other));
    let other = child(&h, row, 1);
    h.click(other);
    assert_eq!((first.get(), second.get()), (0, 1));
    assert_eq!(focused(&h), Some(other));
}

#[test]
fn a_label_is_for_the_control_it_names() {
    let (button, count) = counted();
    let named = NodeRef::new();
    let (mut h, all) = mount(
        div()
            .child(label().label_for(named).child(square()))
            .child(button.node_ref(named)),
    );
    let words = child(&h, child(&h, all, 0), 0);
    h.click(words);
    assert_eq!(count.get(), 1);
    assert_eq!(focused(&h), Some(child(&h, all, 1)));
}

#[test]
fn nothing_is_clicked_if_it_is_disabled_or_a_handler_prevents_it() {
    let clicked = |change: fn(Label, Div) -> Label| {
        let (button, count) = counted();
        let row = change(label().child(square()), button);
        let (mut h, row) = mount(row);
        let words = child(&h, row, 0);
        h.click(words);
        (count.get(), focused(&h).is_some())
    };
    let disabled =
        |row: Label, b: Div| row.child(b.set_disabled(true));
    assert_eq!(clicked(disabled), (0, false));
    let prevented = |row: Label, b: Div| {
        row.child(b).on_click(|cx| cx.prevent_default())
    };
    assert_eq!(clicked(prevented), (0, false));
    assert_eq!(clicked(|row, b| row.child(b)), (1, true));
}

#[test]
fn a_label_may_go_as_it_is_clicked() {
    let shown = RwSignal::new(true);
    let (mut h, all) = mount(div().child(show(
        move || shown.get(),
        move || {
            let button = square().focusable(true);
            label()
                .child(square())
                .child(button.on_click(move |_| shown.set(false)))
        },
    )));
    let row = child(&h, all, 0);
    let words = child(&h, row, 0);
    h.click(words);
    h.frame();
    assert!(!h.ui().contains(row));
}

mod css {
    scenery_ui::css!(
        ".control { width: 20px; height: 20px }
         .control:hover { height: 30px }
         .control:active { height: 40px }"
    );
}

#[test]
fn a_control_is_hovered_and_active_with_its_label() {
    let named = NodeRef::new();
    let control = || div().class(css::control).focusable(true);
    let (mut h, all) = mount(
        div()
            .child(label().child(square()).child(control()))
            .child(label().label_for(named).child(square()))
            .child(div().child(control().node_ref(named))),
    );
    let inner = child(&h, all, 0);
    let (words, inside) = (child(&h, inner, 0), child(&h, inner, 1));
    let elsewhere = child(&h, child(&h, all, 1), 0);
    let around = child(&h, all, 2);
    let outside = child(&h, around, 0);
    let mut heights = |point: Option<NodeId>, down: bool| {
        let at = point.map_or(Point::new(190.0, 190.0), |id| {
            h.rect(id).center()
        });
        h.move_to(at);
        if down {
            h.press();
        }
        h.frame();
        let heights = [inside, outside].map(|id| h.rect(id).height());
        if down {
            h.release();
        }
        heights
    };
    assert_eq!(heights(None, false), [20.0, 20.0]);
    assert_eq!(heights(Some(words), false), [30.0, 20.0]);
    assert_eq!(heights(Some(words), true), [40.0, 20.0]);
    assert_eq!(heights(Some(elsewhere), false), [20.0, 30.0]);
    // From its label onto it: what it is in is hovered now too.
    assert_eq!(heights(Some(outside), false), [20.0, 30.0]);
    assert!(h.ui().flags(around).unwrap().contains(Flags::HOVER));
    h.move_to(Point::new(190.0, 190.0));
    h.frame();
    for id in [around, outside, inside] {
        assert!(!h.ui().flags(id).unwrap().contains(Flags::HOVER));
    }
}

#[test]
fn what_a_label_hovered_may_go() {
    let shown = RwSignal::new(true);
    let named = NodeRef::new();
    let (mut h, all) = mount(
        div().child(label().label_for(named).child(square())).child(
            div().child(show(
                move || shown.get(),
                move || square().focusable(true).node_ref(named),
            )),
        ),
    );
    let words = child(&h, child(&h, all, 0), 0);
    let around = child(&h, all, 1);
    h.move_to(h.rect(words).center());
    assert!(h.ui().flags(around).unwrap().contains(Flags::HOVER));
    shown.set(false);
    h.frame();
    assert!(!h.ui().flags(around).unwrap().contains(Flags::HOVER));
}
