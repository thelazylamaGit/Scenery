//! `:has()`: nodes styled by what is in them, as that comes, goes and
//! changes.
#![cfg(feature = "reactive")]

use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, px};
use scenery_ui::{
    Condition, Div, NodeBuilder, NodeId, NodeRef, ParentBuilder,
    Role, RwSignal, div, show,
};

mod css {
    scenery_ui::css!(
        "
        .card:has(.badge) { width: 10px; }
        .card:not(:has(.badge)) { width: 20px; }
        .row:has(:checked, .badge:state(on)) .name { width: 30px; }
        .list:has(:hover)::part(bar) { width: 40px; }
        .form:has(.field:disabled) { width: 50px; }
        :root:has(.alarm) .name { width: 60px; }
        :root:has(.alarm) { padding-left: 5px; }
        .badge, .alarm, .field {}
        "
    );
}

fn node(of: NodeRef) -> NodeId {
    of.get_untracked().expect("it is there")
}

fn width(h: &Harness, id: NodeRef) -> f64 {
    h.ui().rect(node(id)).expect("it is there").width()
}

/// A box of 1 by 1, but for what the stylesheet says.
fn small() -> Div {
    div().height(px(1.0))
}

fn signal(on: RwSignal<bool>) -> impl Into<Condition> {
    move || on.get()
}

#[test]
fn a_node_follows_what_comes_and_goes_in_it() {
    let mut h = Harness::new();
    let shown = RwSignal::new(false);
    let card = NodeRef::new();
    h.mount(div().class(css::card).node_ref(card).child(
        div().child(show(
            move || shown.get(),
            || div().child(div().class(css::badge)),
        )),
    ));
    h.settle();
    assert_eq!(width(&h, card), 20.0);
    shown.set(true);
    h.frame();
    assert_eq!(width(&h, card), 10.0);
    shown.set(false);
    h.frame();
    assert_eq!(width(&h, card), 20.0);
}

#[test]
fn a_node_isnt_in_itself() {
    let mut h = Harness::new();
    let card = NodeRef::new();
    h.mount(div().class(css::card).class(css::badge).node_ref(card));
    h.settle();
    assert_eq!(width(&h, card), 20.0);
}

#[test]
fn what_is_in_one_follows_another_in_it() {
    let mut h = Harness::new();
    let (checked, on) = (RwSignal::new(false), RwSignal::new(false));
    let (name, other) = (NodeRef::new(), NodeRef::new());
    h.mount(
        div()
            .child(
                div()
                    .class(css::row)
                    .child(small().class(css::name).node_ref(name))
                    .child(
                        small()
                            .role(Role::CheckBox)
                            .aria_checked(move || checked.get()),
                    )
                    .child(
                        small()
                            .class(css::badge)
                            .state("on", signal(on)),
                    ),
            )
            .child(
                div()
                    .class(css::row)
                    .child(small().class(css::name).node_ref(other)),
            ),
    );
    h.settle();
    let unset = width(&h, name);
    assert_ne!(unset, 30.0);
    checked.set(true);
    h.frame();
    assert_eq!(width(&h, name), 30.0);
    assert_eq!(width(&h, other), unset);
    checked.set(false);
    h.frame();
    assert_eq!(width(&h, name), unset);
    on.set(true);
    h.frame();
    assert_eq!(width(&h, name), 30.0);
}

#[test]
fn a_part_follows_what_is_in_its_component() {
    let mut h = Harness::new();
    let (list, bar) = (NodeRef::new(), NodeRef::new());
    h.mount(
        div()
            .class(css::list)
            .node_ref(list)
            .parts(&["bar"])
            .child(small().part_of(list, "bar").node_ref(bar))
            .child(div().height(px(10.0))),
    );
    h.move_to((5.0, 200.0));
    h.settle();
    assert_ne!(width(&h, bar), 40.0);
    h.move_to((5.0, 5.0));
    h.settle();
    assert_eq!(width(&h, bar), 40.0);
    h.move_to((5.0, 200.0));
    h.settle();
    assert_ne!(width(&h, bar), 40.0);
}

#[test]
fn being_disabled_is_asked_of_what_inherits_it() {
    let mut h = Harness::new();
    let off = RwSignal::new(false);
    let form = NodeRef::new();
    h.mount(
        div().set_disabled(signal(off)).child(
            div()
                .class(css::form)
                .node_ref(form)
                .child(small().class(css::field)),
        ),
    );
    h.settle();
    assert_ne!(width(&h, form), 50.0);
    off.set(true);
    h.frame();
    assert_eq!(width(&h, form), 50.0);
    off.set(false);
    h.frame();
    assert_ne!(width(&h, form), 50.0);
}

#[test]
fn a_whole_window_follows_what_is_in_it() {
    let mut h = Harness::new();
    h.ui_mut().add_stylesheet(&css::STYLESHEET);
    let alarm = RwSignal::new(false);
    let name = NodeRef::new();
    h.mount(
        div()
            .child(small().class(css::name).node_ref(name))
            .child(small().class_if(signal(alarm), css::alarm)),
    );
    h.settle();
    let left =
        |h: &Harness| h.ui().rect(node(name)).expect("there").x0;
    let unset = width(&h, name);
    assert_eq!(left(&h), 0.0);
    alarm.set(true);
    h.frame();
    assert_eq!((left(&h), width(&h, name)), (5.0, 60.0));
    alarm.set(false);
    h.frame();
    assert_eq!((left(&h), width(&h, name)), (0.0, unset));
}

#[test]
fn moving_a_node_tells_what_it_leaves_and_what_it_enters() {
    let mut h = Harness::new();
    let (from, to, badge) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let card = |id| div().class(css::card).node_ref(id);
    h.mount(
        div()
            .child(
                card(from)
                    .child(div().class(css::badge).node_ref(badge)),
            )
            .child(card(to)),
    );
    h.settle();
    assert_eq!((width(&h, from), width(&h, to)), (10.0, 20.0));
    let (parent, child) = (node(to), node(badge));
    h.ui_mut().append(parent, child).expect("it can");
    h.frame();
    assert_eq!((width(&h, from), width(&h, to)), (20.0, 10.0));
}
