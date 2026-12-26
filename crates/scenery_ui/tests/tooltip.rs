//! `.tooltip()`: what it shows, where, how it is styled, and that nothing is
//! left of it once it is out of sight.
#![cfg(feature = "reactive")]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::{Point, Rect, Size};
use scenery_ui::accesskit::Role;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, ms, px};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{
    Div, Flags, IntoNode, NodeBuilder, NodeId, NodeRef,
    ParentBuilder, Popover, RwSignal, Tag, Ui, div, on_cleanup, text,
};

mod css {
    scenery_ui::css!(
        "
        ::tooltip { width: 30px; height: 10px; margin: 2px; }
        .wide::tooltip { width: 50px; }
        .wide:hover::tooltip:popover-open { height: 12px; }
        .side ::tooltip { position-area: right; }
        .fades::tooltip {
            opacity: 0;
            transition: opacity 100ms, display 100ms allow-discrete,
                overlay 100ms allow-discrete;
        }
        .fades::tooltip:popover-open { opacity: 1; }
        .cell:last-child { padding-left: 7px; }
        .slow[interestfor] { interest-delay-start: 900ms; }
        "
    );
}

const fn t(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn node(of: NodeRef) -> NodeId {
    of.get_untracked().expect("it is there")
}

/// A control of 20 by 10, 100 from the window's top and left.
fn control() -> Div {
    div().width(px(20.0)).height(px(10.0)).focusable(true)
}

fn window(content: impl IntoNode) -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(400.0, 400.0));
    h.ui_mut().add_stylesheet(&css::STYLESHEET);
    h.mount(div().padding(px(100.0)).child(content));
    h.move_to((390.0, 390.0));
    h.settle();
    h
}

/// Every tooltip there is.
fn tooltips(ui: &Ui) -> Vec<NodeId> {
    ui.roots()
        .flat_map(|root| ui.descendants(root))
        .filter(|&id| ui.tag(id) == Some(Tag::Tooltip))
        .collect()
}

/// What the one tooltip says.
fn said(h: &Harness) -> String {
    let all = tooltips(h.ui());
    let [tooltip] = all[..] else {
        panic!("{} tooltips", all.len());
    };
    let texts = h.ui().descendants(tooltip);
    texts.filter_map(|id| h.ui().text(id)).collect()
}

fn point(h: &mut Harness, x: f64, y: f64) {
    h.move_to((x, y));
    h.frame();
}

/// Rests the pointer on the control, below where the text of its tooltip
/// reaches.
fn rest(h: &mut Harness) {
    point(h, 105.0, 109.0);
    h.wait(t(250));
}

fn leave(h: &mut Harness) {
    point(h, 390.0, 390.0);
    h.wait(t(150));
}

#[test]
fn it_is_there_only_while_it_shows() {
    let mut h = window(control().tooltip("Play"));
    let before = h.ui().descendants(h.root()).count();
    assert!(tooltips(h.ui()).is_empty());
    rest(&mut h);
    assert_eq!(said(&h), "Play");
    // Over the control, in the middle, with its margin as the gap.
    assert_eq!(
        h.rect(tooltips(h.ui())[0]),
        Rect::from_origin_size((95.0, 88.0), (30.0, 10.0))
    );
    h.settle();
    leave(&mut h);
    assert_eq!(h.ui().descendants(h.root()).count(), before);
    h.settle();
    rest(&mut h);
    assert_eq!(said(&h), "Play");
}

#[test]
fn it_goes_under_where_there_is_no_room() {
    let mut h = Harness::new();
    h.ui_mut().add_stylesheet(&css::STYLESHEET);
    h.mount(
        div()
            .padding_left(px(100.0))
            .child(control().tooltip("Play")),
    );
    h.settle();
    point(&mut h, 105.0, 5.0);
    h.wait(t(250));
    let place = h.rect(tooltips(h.ui())[0]);
    assert_eq!(place.origin(), Point::new(95.0, 12.0));
}

#[test]
fn the_keyboard_shows_it_and_escape_hides_it() {
    let mut h = window(control().tooltip("Play"));
    h.key(Key::Named(NamedKey::Tab));
    h.frame();
    h.wait(t(250));
    assert_eq!(said(&h), "Play");
    h.key(Key::Named(NamedKey::Escape));
    h.frame();
    assert!(tooltips(h.ui()).is_empty());
    h.settle();
    assert!(tooltips(h.ui()).is_empty());
}

#[test]
fn it_is_styled_by_what_has_it_and_what_that_is_in() {
    let mut h = window(control().class(css::wide).tooltip("Play"));
    rest(&mut h);
    let size = h.rect(tooltips(h.ui())[0]).size();
    assert_eq!(size, Size::new(50.0, 12.0));

    let side = div().class(css::side);
    let mut h = window(side.child(control().tooltip("Play")));
    rest(&mut h);
    assert_eq!(h.rect(tooltips(h.ui())[0]).x0, 122.0);
}

#[test]
fn the_control_says_how_long_it_waits() {
    let mut h = window(control().class(css::slow).tooltip("Play"));
    rest(&mut h);
    h.wait(t(600));
    assert!(tooltips(h.ui()).is_empty());
    h.wait(t(50));
    assert_eq!(said(&h), "Play");
}

#[test]
fn it_stays_until_it_has_faded_and_is_taken_up_again_meanwhile() {
    let quick = control().interest_delay_start(ms(0.0));
    let mut h = window(quick.class(css::fades).tooltip("Play"));
    rest(&mut h);
    h.settle();
    let first = tooltips(h.ui());
    leave(&mut h);
    h.wait(t(50));
    point(&mut h, 105.0, 109.0);
    h.settle();
    assert_eq!(tooltips(h.ui()), first);
    leave(&mut h);
    h.settle();
    assert!(tooltips(h.ui()).is_empty());
}

#[test]
fn the_next_takes_over_from_the_last() {
    let mut h = window(
        div()
            .child(control().tooltip("Play"))
            .child(control().tooltip("Stop")),
    );
    rest(&mut h);
    assert_eq!(said(&h), "Play");
    point(&mut h, 105.0, 119.0);
    h.wait(t(100));
    assert_eq!(said(&h), "Play");
    h.wait(t(150));
    assert_eq!(said(&h), "Stop");
}

#[test]
fn the_pointer_can_go_onto_it_and_a_click_there_isnt_one_on_the_control()
 {
    let clicks = Rc::new(Cell::new(0));
    let hears = Rc::clone(&clicks);
    let mut h = window(
        control()
            .tooltip("Play")
            .on_click(move |_| hears.set(hears.get() + 1)),
    );
    rest(&mut h);
    point(&mut h, 105.0, 95.0);
    h.wait(t(1000));
    assert_eq!(said(&h), "Play");
    h.press();
    h.release();
    h.frame();
    assert_eq!(clicks.get(), 0);
}

#[test]
fn a_closure_makes_it_each_time_and_as_what_it_reads_changes() {
    let playing = RwSignal::new(false);
    let (made, gone) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let counts = [Rc::clone(&made), Rc::clone(&gone)];
    let mut h = window(control().tooltip(move || {
        let [made, gone] = counts.clone();
        made.set(made.get() + 1);
        on_cleanup(move || gone.set(gone.get() + 1));
        div().child(if playing.get() { "Pause" } else { "Play" })
    }));
    let counted = || (made.get(), gone.get());
    assert_eq!(counted(), (0, 0));
    rest(&mut h);
    assert_eq!((&*said(&h), counted()), ("Play", (1, 0)));
    playing.set(true);
    h.frame();
    assert_eq!((&*said(&h), counted()), ("Pause", (2, 1)));
    leave(&mut h);
    playing.set(false);
    h.frame();
    assert_eq!(counted(), (2, 2));
    rest(&mut h);
    assert_eq!((&*said(&h), counted()), ("Play", (3, 2)));
}

#[test]
fn it_goes_with_its_control_and_stays_where_that_is() {
    let (from, to, id) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let mut h = window(
        div()
            .child(
                div()
                    .node_ref(from)
                    .child(control().tooltip("Play").node_ref(id)),
            )
            .child(div().node_ref(to)),
    );
    rest(&mut h);
    let [tooltip] = tooltips(h.ui())[..] else {
        panic!("it isn't there");
    };
    assert_eq!(h.ui().parent(tooltip), from.get_untracked());
    let (control, to) = (node(id), node(to));
    h.ui_mut().append(to, control).expect("it can");
    assert!(tooltips(h.ui()).is_empty());
    h.frame();
    leave(&mut h);
    rest(&mut h);
    assert_eq!(said(&h), "Play");
    h.ui_mut().remove(control).expect("it can");
    assert!(tooltips(h.ui()).is_empty());
    h.settle();
}

/// Text holds no children, and its tooltip isn't one.
#[test]
fn any_node_can_have_one_and_its_siblings_dont_count_it() {
    let last = NodeRef::new();
    let cell = |of| control().class(css::cell).node_ref(of);
    let mut h = window(
        div()
            .child(text("Name").height(px(10.0)).tooltip("Full name"))
            .child(cell(NodeRef::new()))
            .child(cell(last)),
    );
    let padding = |h: &Harness| {
        h.ui().style(node(last)).expect("it is there").padding.left
    };
    let before = padding(&h);
    assert_eq!(before, 7.0);
    point(&mut h, 105.0, 109.0);
    h.wait(t(250));
    assert_eq!(said(&h), "Full name");
    assert_eq!(padding(&h), before);
}

#[test]
fn a_popover_of_ones_own_goes_over_it() {
    let own = NodeRef::new();
    let mut h = window(
        div()
            .child(control().tooltip("Play").interest_for(own))
            .child(div().popover(Popover::Hint).node_ref(own)),
    );
    rest(&mut h);
    assert!(tooltips(h.ui()).is_empty());
    assert!(
        h.ui()
            .flags(node(own))
            .is_some_and(|flags| { flags.contains(Flags::OPEN) })
    );
}

/// What a screen reader is told of the one button there is.
fn told(h: &mut Harness) -> (Option<String>, Option<String>) {
    let window = h.window();
    // As if it had just begun to listen, so as to hear of everything.
    h.ui_mut().set_accessible(window, false);
    h.ui_mut().set_accessible(window, true);
    h.frame();
    let update = h.ui_mut().take_access_update(window);
    let nodes = update.expect("it listens").nodes;
    let mut nodes = nodes.iter().map(|(_, node)| node);
    let button = nodes.find(|node| node.role() == Role::Button);
    let button = button.expect("there is one");
    (
        button.label().map(String::from),
        button.description().map(String::from),
    )
}

#[test]
fn a_screen_reader_is_told_what_it_says() {
    let button = || control().on_click(|_| ());
    let some = |said: &str| Some(String::from(said));

    // Its name if it has no other, whether or not it shows.
    let mut h = window(button().tooltip("Play"));
    assert_eq!(told(&mut h), (some("Play"), None));
    rest(&mut h);
    assert_eq!(told(&mut h), (some("Play"), None));

    let mut h = window(button().child("Save").tooltip("Ctrl+S"));
    assert_eq!(told(&mut h), (some("Save"), some("Ctrl+S")));

    // What a closure makes, while it is there.
    let mut h =
        window(button().aria_label("Save").tooltip(|| "Ctrl+S"));
    assert_eq!(told(&mut h), (some("Save"), None));
    rest(&mut h);
    assert_eq!(told(&mut h), (some("Save"), some("Ctrl+S")));
}
