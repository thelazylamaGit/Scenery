//! What a node provides to those in it, and what a component's part is
//! given once it is known what it is in.
#![cfg(feature = "reactive")]

use std::cell::RefCell;
use std::rc::Rc;

use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, px};
use scenery_ui::{
    Div, Flags, NodeBuilder, NodeId, ParentBuilder, RwSignal, div,
    each, show,
};

/// What a panel provides.
#[derive(Clone)]
struct Panel(Rc<str>);

fn panel(name: &str) -> Div {
    div().provide_context(Panel(name.into()))
}

/// Says what the panel it is in is called.
fn part() -> Div {
    div().with_context(|panel: Option<Panel>, part| {
        let name = panel.map_or("none".into(), |panel| panel.0);
        part.child(&*name)
    })
}

/// What the parts below `id` were given, in order.
fn given(h: &Harness, id: NodeId) -> Vec<String> {
    let nodes = h.ui().descendants(id);
    let words = nodes.filter_map(|id| h.ui().text(id));
    words.map(str::to_owned).collect()
}

#[test]
fn a_part_finds_the_nearest_it_is_in() {
    let mut h = Harness::new();
    let id = h.mount(
        div().child(part()).child(
            panel("outer")
                .child(div().child(div().child(part())))
                .child(panel("inner").child(part()))
                .child(part()),
        ),
    );
    assert_eq!(given(&h, id), ["none", "outer", "inner", "outer"]);
}

#[test]
fn a_node_that_provides_is_a_part_of_what_it_is_in() {
    let mut h = Harness::new();
    let both = part().provide_context(Panel("itself".into()));
    let id = h.mount(panel("outer").child(both.child(part())));
    // Its own name comes after what was in it.
    assert_eq!(given(&h, id), ["itself", "outer"]);
}

#[test]
fn what_is_put_in_later_finds_it_too() {
    let mut h = Harness::new();
    let shown = RwSignal::new(false);
    let rows = RwSignal::new(vec![1]);
    let id = h.mount(
        panel("it")
            .child(show(move || shown.get(), part))
            .child(each(move || rows.get(), |row| *row, |_| part())),
    );
    assert_eq!(given(&h, id), ["it"]);
    shown.set(true);
    rows.set(vec![1, 2]);
    h.frame();
    assert_eq!(given(&h, id), ["it"; 3]);
    shown.set(false);
    h.frame();
    shown.set(true);
    h.frame();
    assert_eq!(given(&h, id), ["it"; 3], "made again");

    h.ui_mut().mount(id, part()).unwrap();
    h.ui_mut().mount_view(id, part).unwrap();
    assert_eq!(given(&h, id), ["it"; 5]);
    assert_eq!(
        h.ui().children(id).count(),
        5,
        "nothing else is made"
    );
}

#[test]
fn what_is_provided_goes_with_its_node() {
    let mut h = Harness::new();
    let name: Rc<str> = "it".into();
    let id = h.mount(
        div().provide_context(Panel(Rc::clone(&name))).child(part()),
    );
    assert!(Rc::strong_count(&name) > 1);
    h.ui_mut().remove(id).unwrap();
    h.frame();
    assert_eq!(Rc::strong_count(&name), 1);
}

mod library {
    scenery_ui::css!("@layer { .base { width: 10px; } }");
}

mod app {
    scenery_ui::css!("@layer { .mine { width: 20px; } }");
}

#[test]
fn what_is_merged_goes_over_what_was_there() {
    let mut h = Harness::new();
    let on = RwSignal::new(false);
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hear = |name| {
        let heard = Rc::clone(&heard);
        move |_: &mut scenery_ui::EventCx<'_>| {
            heard.borrow_mut().push(name);
        }
    };
    let own = div()
        .class(library::base)
        .aria_label("Part")
        .aria_checked(move || on.get())
        .aria_value_now(move || 1.0)
        .set_disabled(move || true)
        .state("lit", move || on.get())
        .focusable(true)
        .height(move || px(1.0))
        .top(px(3.0))
        .on_click(hear("own"))
        .child("own");
    let user = div()
        .class(app::mine)
        .aria_label(move || format!("Mine {}", on.get()))
        .aria_value_now(7.0)
        .set_disabled(false)
        .state("lit", true)
        .focusable(false)
        .height(px(5.0))
        .on_click(hear("user"))
        .child("user");
    let id = h.mount(own.merge(user));
    h.frame();
    on.set(true);
    h.frame();
    on.set(false);
    h.frame();

    assert_eq!(h.rect(id).size(), (20.0, 5.0).into());
    assert_eq!(
        h.ui().classes(id),
        [library::base, app::mine],
        "the later class wins between two sheets' layers"
    );
    let window = h.window();
    h.ui_mut().set_accessible(window, true);
    h.frame();
    let told = h.ui_mut().take_access_update(window).unwrap().nodes;
    let told = told.iter().find(|(_, n)| n.label().is_some());
    let (_, node) = told.expect("one with a label");
    assert_eq!(node.label(), Some("Mine false"));
    assert_eq!(node.numeric_value(), Some(7.0));
    assert!(h.ui().has_state(id, "lit"));
    let flags = h.ui().flags(id).unwrap();
    assert!(!flags.intersects(Flags::FOCUSABLE | Flags::DISABLED));
    let words = h.ui().children(id).map(|id| h.ui().text(id));
    assert_eq!(
        words.collect::<Vec<_>>(),
        [Some("own"), Some("user")]
    );
    h.click(id);
    assert_eq!(*heard.borrow(), ["own", "user"]);
}

#[test]
fn a_part_is_finished_with_all_that_was_set_on_it() {
    let mut h = Harness::new();
    let part = div()
        .with_context(|_: Option<Panel>, part| {
            div().width(px(1.0)).height(px(2.0)).merge(part)
        })
        // After it, but before it is put anywhere.
        .width(px(9.0));
    let id = h.mount(part);
    h.frame();
    assert_eq!(h.rect(id).size(), (9.0, 2.0).into());
}
