//! Popovers and dialogs: what opens and closes them, what they are over,
//! and what is out of reach behind them.
#![cfg(feature = "reactive")]

#[path = "support/pixels.rs"]
mod pixels;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::{Rect, Size};
use pixels::draw;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Display, Overflow, Shadow, Styled, px};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, Modifiers, NamedKey};
use scenery_ui::{
    ClosedBy, Dialog, Div, Flags, NodeBuilder, NodeId, NodeRef,
    ParentBuilder, Popover, RwSignal, bind, bind_with, dialog, div,
    show,
};

mod css {
    scenery_ui::css!(
        "
        .clip { width: 40px; height: 40px; overflow: hidden; }
        .menu {
            inset: auto;
            left: 100px;
            top: 50px;
            margin: 0;
            width: 60px;
            height: 40px;
            background: #0000ff;
        }
        .red { background: #ff0000; }
        .blue { background: #0000ff; }
        .dimmed::backdrop { background: #ff0000; }
        .flex:popover-open { display: flex; }
        .modal:modal { background: #0000ff; }
        .open:open { width: 50px; }
        .fades {
            inset: 0 auto auto 0;
            margin: 0;
            width: 60px;
            height: 40px;
            background: #0000ff;
            opacity: 0;
            transition: opacity 100ms linear,
                display 100ms allow-discrete,
                overlay 100ms allow-discrete;
        }
        .fades:popover-open { opacity: 1; }
        @starting-style { .fades:popover-open { opacity: 0; } }
        .fades::backdrop {
            background: transparent;
            transition: background-color 100ms linear,
                display 100ms allow-discrete,
                overlay 100ms allow-discrete;
        }
        .fades:popover-open::backdrop { background: #ff0000; }
        @starting-style {
            .fades:popover-open::backdrop { background: transparent; }
        }
        "
    );
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn button() -> Div {
    sized(10.0, 10.0).focusable(true)
}

fn escape() -> Key {
    Key::Named(NamedKey::Escape)
}

fn tab() -> Key {
    Key::Named(NamedKey::Tab)
}

fn is_open(h: &Harness, id: NodeId) -> bool {
    h.ui().flags(id).unwrap().contains(Flags::OPEN)
}

fn focused(h: &Harness) -> Option<NodeId> {
    h.ui().focused(h.window())
}

fn top_layer(h: &Harness) -> Vec<NodeId> {
    h.ui().top_layer(h.window()).collect()
}

/// The node `of` names.
fn node(of: NodeRef) -> NodeId {
    of.get_untracked().expect("it is there")
}

/// Presses and lets go of the mouse at a point.
fn click_at(h: &mut Harness, x: f64, y: f64) {
    h.move_to((x, y));
    h.press();
    h.release();
}

/// What was told, in order.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn add(&self, what: impl Into<String>) {
        self.0.borrow_mut().push(what.into());
    }

    fn take(&self) -> Vec<String> {
        self.0.take()
    }
}

/// A popover that says when it opens and closes.
fn told(name: &'static str, kind: Popover, log: &Log) -> Div {
    let log = log.clone();
    sized(20.0, 20.0).popover(kind).on_toggle(move |_, open| {
        let what = if open { "opened" } else { "closed" };
        log.add(format!("{name} {what}"));
    })
}

// Opening and closing.

#[test]
fn a_popover_is_there_only_while_open_in_the_middle_of_the_window() {
    let mut h = harness();
    let menu = h
        .mount(div().popover(Popover::Auto).child(sized(40.0, 20.0)));
    let after = h.mount(sized(10.0, 10.0));
    h.frame();
    assert_eq!(h.ui().style(menu).unwrap().display, Display::None);
    assert!(!is_open(&h, menu));
    assert!(h.ui_mut().show_popover(menu));
    assert!(is_open(&h, menu));
    h.frame();
    assert_eq!(top_layer(&h), [menu]);
    assert_eq!(h.rect(menu), Rect::new(80.0, 40.0, 120.0, 60.0));
    assert_eq!(h.rect(after).origin(), h.rect(h.root()).origin());
    assert!(h.ui_mut().hide_popover(menu));
    h.frame();
    assert_eq!(top_layer(&h), []);
    assert_eq!(h.ui().style(menu).unwrap().display, Display::None);
}

#[test]
fn only_popovers_and_dialogs_open() {
    let mut h = harness();
    let plain = h.mount(div());
    let gone = h.mount(div().popover(Popover::Auto));
    h.ui_mut().remove(gone).unwrap();
    assert!(!h.ui_mut().show_popover(plain));
    assert!(!h.ui_mut().show_popover(gone));
    assert!(!h.ui_mut().hide_popover(gone));
}

#[test]
fn a_button_toggles_its_popover_without_a_handler() {
    let mut h = harness();
    let menu = NodeRef::new();
    let log = Log::default();
    let button = h.mount(button().popover_target(menu));
    h.mount(told("menu", Popover::Auto, &log).node_ref(menu));
    h.frame();
    h.click(button);
    h.frame();
    assert_eq!(log.take(), ["menu opened"]);
    // The press alone would close it, and the click then open it again.
    h.click(button);
    h.frame();
    assert_eq!(log.take(), ["menu closed"]);
    h.key(Key::Named(NamedKey::Enter));
    assert!(is_open(&h, node(menu)));
    h.key(Key::Character(" ".into()));
    assert!(!is_open(&h, node(menu)));
}

#[test]
fn a_click_can_be_kept_from_opening() {
    let mut h = harness();
    let menu = NodeRef::new();
    let button = h.mount(
        button()
            .popover_target(menu)
            .on_click(|cx| cx.prevent_default()),
    );
    h.mount(div().popover(Popover::Auto).node_ref(menu));
    h.frame();
    h.click(button);
    assert!(!is_open(&h, node(menu)));
}

#[test]
fn a_click_in_a_popover_in_its_own_button_leaves_it_open() {
    let mut h = harness();
    let menu = NodeRef::new();
    let button = h.mount(button().popover_target(menu).child(
        sized(20.0, 20.0).popover(Popover::Auto).node_ref(menu),
    ));
    h.frame();
    h.click(button);
    h.frame();
    h.click(node(menu));
    assert!(is_open(&h, node(menu)));
    h.click(button);
    assert!(!is_open(&h, node(menu)));
}

#[test]
fn one_auto_popover_at_a_time_unless_it_is_in_the_other() {
    let mut h = harness();
    let log = Log::default();
    let (menu, sub, other) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let opens_sub = NodeRef::new();
    h.mount(
        told("menu", Popover::Auto, &log)
            .node_ref(menu)
            .child(button().popover_target(sub).node_ref(opens_sub)),
    );
    // Not in the menu, but opened from it.
    h.mount(
        told("sub", Popover::Auto, &log)
            .node_ref(sub)
            .margin_left(px(0.0)),
    );
    h.mount(told("other", Popover::Auto, &log).node_ref(other));
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.frame();
    h.click(node(opens_sub));
    assert_eq!(log.take(), ["menu opened", "sub opened"]);
    h.ui_mut().show_popover(node(other));
    assert_eq!(
        log.take(),
        ["sub closed", "menu closed", "other opened"],
        "the last opened closes first"
    );
}

#[test]
fn closing_one_closes_what_was_opened_from_it() {
    let mut h = harness();
    let log = Log::default();
    let (menu, sub) = (NodeRef::new(), NodeRef::new());
    h.mount(
        told("menu", Popover::Auto, &log)
            .node_ref(menu)
            .child(told("sub", Popover::Auto, &log).node_ref(sub)),
    );
    h.frame();
    for of in [menu, sub] {
        h.ui_mut().show_popover(node(of));
    }
    log.take();
    h.ui_mut().hide_popover(node(menu));
    assert_eq!(log.take(), ["sub closed", "menu closed"]);
}

#[test]
fn hints_close_hints_and_manual_ones_nothing() {
    let mut h = harness();
    let log = Log::default();
    let mut add = |name, kind| h.mount(told(name, kind, &log));
    let menu = add("menu", Popover::Auto);
    let toast = add("toast", Popover::Manual);
    let tip = add("tip", Popover::Hint);
    let other_tip = add("other tip", Popover::Hint);
    h.frame();
    for id in [menu, toast, tip] {
        h.ui_mut().show_popover(id);
    }
    assert_eq!(
        log.take(),
        ["menu opened", "toast opened", "tip opened"]
    );
    h.ui_mut().show_popover(other_tip);
    assert_eq!(log.take(), ["tip closed", "other tip opened"]);
    h.frame();
    click_at(&mut h, 5.0, 95.0);
    assert_eq!(log.take(), ["other tip closed", "menu closed"]);
    h.key(escape());
    assert_eq!(log.take(), Vec::<String>::new());
    assert!(is_open(&h, toast));
}

// What closes them by itself.

#[test]
fn a_press_outside_closes_once_it_is_released() {
    let mut h = harness();
    let menu = h.mount(sized(40.0, 20.0).popover(Popover::Auto));
    h.frame();
    h.ui_mut().show_popover(menu);
    h.frame();
    click_at(&mut h, 100.0, 50.0);
    assert!(is_open(&h, menu), "that was in it");
    // Dragged out of it, or into it, it stays.
    for (from, to) in
        [((100.0, 50.0), (5.0, 5.0)), ((5.0, 5.0), (100.0, 50.0))]
    {
        h.move_to(from);
        h.press();
        h.move_to(to);
        h.release();
        assert!(is_open(&h, menu));
    }
    h.move_to((5.0, 5.0));
    h.press();
    assert!(is_open(&h, menu));
    h.release();
    assert!(!is_open(&h, menu));
}

#[test]
fn escape_closes_the_last_opened_and_only_that() {
    let mut h = harness();
    let (menu, sub) = (NodeRef::new(), NodeRef::new());
    h.mount(
        div()
            .popover(Popover::Auto)
            .node_ref(menu)
            .child(div().popover(Popover::Auto).node_ref(sub)),
    );
    h.frame();
    for of in [menu, sub] {
        h.ui_mut().show_popover(node(of));
    }
    h.key(escape());
    assert!(!is_open(&h, node(sub)));
    assert!(is_open(&h, node(menu)));
    h.hold(Modifiers::SHIFT | Modifiers::CONTROL);
    h.key(escape());
    assert!(is_open(&h, node(menu)), "that is a shortcut");
    h.hold(Modifiers::empty());
    h.key(escape());
    assert!(!is_open(&h, node(menu)));
}

#[test]
fn a_dialog_can_refuse_to_close_but_not_the_program() {
    let mut h = harness();
    let log = Log::default();
    let asks = log.clone();
    let ask = h.mount(
        dialog()
            .open(true)
            .on_cancel(move |cx| {
                asks.add("cancel");
                cx.prevent_default();
            })
            .child(sized(20.0, 20.0)),
    );
    h.frame();
    assert!(is_open(&h, ask));
    h.key(escape());
    assert_eq!(log.take(), ["cancel"]);
    assert!(is_open(&h, ask));
    h.ui_mut().hide_popover(ask);
    assert_eq!(log.take(), Vec::<String>::new());
    assert!(!is_open(&h, ask));
}

#[test]
fn what_closes_a_dialog_is_up_to_it() {
    let closes = |closed_by: Option<ClosedBy>| {
        let ask = || {
            let ask = dialog().open(true).child(sized(20.0, 20.0));
            match closed_by {
                Some(by) => ask.closed_by(by),
                None => ask,
            }
        };
        let after = |act: fn(&mut Harness)| {
            let mut h = harness();
            let id = h.mount(ask());
            h.frame();
            act(&mut h);
            !is_open(&h, id)
        };
        (
            after(|h| click_at(h, 5.0, 5.0)),
            after(|h| {
                h.key(escape());
            }),
        )
    };
    assert_eq!(closes(None), (false, true));
    assert_eq!(closes(Some(ClosedBy::Any)), (true, true));
    assert_eq!(closes(Some(ClosedBy::CloseRequest)), (false, true));
    assert_eq!(closes(Some(ClosedBy::None)), (false, false));
}

// Focus, and what is behind a dialog.

#[test]
fn a_dialog_takes_focus_and_gives_it_back() {
    let mut h = harness();
    let (first, second) = (NodeRef::new(), NodeRef::new());
    let before = h.mount(button());
    let ask = |autofocus: bool| {
        dialog()
            .child(button().node_ref(first))
            .child(button().autofocus(autofocus).node_ref(second))
    };
    for (autofocus, expected) in [(false, first), (true, second)] {
        let id = h.mount(ask(autofocus));
        h.frame();
        h.ui_mut().focus(before);
        h.ui_mut().show_popover(id);
        assert_eq!(focused(&h), None, "it is out of reach now");
        h.frame();
        assert_eq!(focused(&h), Some(node(expected)));
        h.key(escape());
        assert_eq!(focused(&h), Some(before));
        h.ui_mut().show_popover(id);
        h.frame();
        h.ui_mut().remove(id).unwrap();
        assert_eq!(focused(&h), Some(before), "as if closed");
    }
}

#[test]
fn a_popover_takes_focus_only_if_asked() {
    let mut h = harness();
    let field = NodeRef::new();
    let before = h.mount(button());
    let menu = h.mount(div().popover(Popover::Auto).child(button()));
    let find = h.mount(
        div()
            .popover(Popover::Auto)
            .child(button())
            .child(button().autofocus(true).node_ref(field)),
    );
    h.frame();
    h.ui_mut().focus(before);
    h.ui_mut().show_popover(menu);
    h.frame();
    assert_eq!(focused(&h), Some(before));
    h.ui_mut().show_popover(find);
    h.frame();
    assert_eq!(focused(&h), Some(node(field)));
    h.key(escape());
    assert_eq!(focused(&h), Some(before));
}

#[test]
fn a_press_elsewhere_keeps_the_focus_it_gives() {
    let mut h = harness();
    let field = NodeRef::new();
    let before = h.mount(button());
    let other = h.mount(button());
    let menu = h.mount(
        div()
            .popover(Popover::Auto)
            .child(button().autofocus(true).node_ref(field)),
    );
    h.frame();
    h.ui_mut().focus(before);
    h.ui_mut().show_popover(menu);
    h.frame();
    h.click(other);
    assert!(!is_open(&h, menu));
    assert_eq!(focused(&h), Some(other));
}

#[test]
fn tab_goes_round_in_a_dialog_and_through_a_popover() {
    let mut h = harness();
    let menu = NodeRef::new();
    let (opens, next, item) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    h.mount(
        div()
            .child(button().popover_target(menu).node_ref(opens))
            .child(button().node_ref(next))
            .child(
                div()
                    .popover(Popover::Auto)
                    .node_ref(menu)
                    .child(button().node_ref(item)),
            ),
    );
    let (a, b) = (NodeRef::new(), NodeRef::new());
    let ask = h.mount(
        dialog()
            .child(button().node_ref(a))
            .child(button().node_ref(b)),
    );
    h.frame();
    h.ui_mut().focus(node(opens));
    h.key(Key::Named(NamedKey::Enter));
    h.frame();
    for expected in [item, next, opens] {
        h.key(tab());
        assert_eq!(focused(&h), Some(node(expected)));
    }
    h.hold(Modifiers::SHIFT);
    h.key(tab());
    h.key(tab());
    assert_eq!(focused(&h), Some(node(item)));
    h.hold(Modifiers::empty());

    h.ui_mut().show_popover(ask);
    h.frame();
    for expected in [a, b, a, b] {
        assert_eq!(focused(&h), Some(node(expected)));
        h.key(tab());
    }
}

#[test]
fn what_is_behind_a_dialog_is_out_of_reach() {
    let mut h = harness();
    let log = Log::default();
    let clicks = |name: &'static str| {
        let log = log.clone();
        button().on_click(move |_| log.add(name))
    };
    let behind = h.mount(clicks("behind"));
    let inside = NodeRef::new();
    let ask =
        h.mount(dialog().child(clicks("inside").node_ref(inside)));
    h.frame();
    h.click(behind);
    assert_eq!(log.take(), ["behind"]);
    h.ui_mut().show_popover(ask);
    h.frame();
    assert_eq!(
        h.ui().hit_test(h.window(), kurbo::Point::new(5.0, 5.0)),
        Some(ask)
    );
    h.click(behind);
    assert_eq!(log.take(), Vec::<String>::new());
    assert!(!h.ui_mut().focus(behind));
    h.click(node(inside));
    assert_eq!(log.take(), ["inside"]);
    h.ui_mut().hide_popover(ask);
    h.frame();
    h.click(behind);
    assert_eq!(log.take(), ["behind"]);
}

#[test]
fn keys_go_to_an_open_dialog_with_nothing_focused() {
    let mut h = harness();
    let log = Log::default();
    let keys = log.clone();
    h.mount(
        dialog()
            .open(true)
            .on_key(move |_, e| keys.add(format!("{:?}", e.key))),
    );
    h.frame();
    h.key_down(Key::Character("k".into()));
    assert_eq!(log.take(), [r#"Character("k")"#]);
}

#[test]
fn what_opens_over_a_dialog_can_be_reached() {
    let mut h = harness();
    let (menu, outside) = (NodeRef::new(), NodeRef::new());
    let ask = dialog().open(true).child(sized(40.0, 20.0)).child(
        div().class(css::menu).popover(Popover::Auto).node_ref(menu),
    );
    let ask = h.mount(ask);
    h.mount(
        div()
            .class(css::menu)
            .popover(Popover::Manual)
            .node_ref(outside),
    );
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.frame();
    let at = |h: &Harness| {
        h.ui().hit_test(h.window(), kurbo::Point::new(150.0, 80.0))
    };
    assert_eq!(at(&h), Some(node(menu)));
    assert!(is_open(&h, ask), "it isn't one that closes");
    h.ui_mut().show_popover(node(outside));
    h.frame();
    assert_eq!(at(&h), Some(node(menu)), "that one isn't in it");
}

// What they are over.

#[test]
fn nothing_around_it_clips_scrolls_or_covers_it() {
    let mut h = harness();
    let menu = NodeRef::new();
    let list = h.mount(
        div()
            .class(css::clip)
            .overflow(Overflow::Scroll)
            .child(
                div()
                    .class(css::menu)
                    .popover(Popover::Manual)
                    .node_ref(menu),
            )
            .child(sized(10.0, 400.0)),
    );
    h.mount(sized(200.0, 100.0).class(css::red));
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.frame();
    let expected = Rect::new(100.0, 50.0, 160.0, 90.0);
    assert_eq!(h.rect(node(menu)), expected);
    assert_eq!(draw(&h).at(130, 70), BLUE);
    assert_eq!(
        h.ui().hit_test(h.window(), kurbo::Point::new(130.0, 70.0)),
        menu.get()
    );
    h.move_to((10.0, 10.0));
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.settle();
    assert!(h.ui().scroll_offset(list).unwrap().y > 0.0);
    assert_eq!(h.rect(node(menu)), expected);
    assert_eq!(draw(&h).at(130, 70), BLUE);
    // Nor does a wheel over it scroll what it is in.
    let before = h.ui().scroll_offset(list);
    h.move_to((130.0, 70.0));
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.settle();
    assert_eq!(h.ui().scroll_offset(list), before);
    h.ui_mut().hide_popover(node(menu));
    h.frame();
    assert_ne!(draw(&h).at(130, 70), BLUE);
}

#[test]
fn the_last_opened_is_over_the_others() {
    let mut h = harness();
    let mut add = |class| {
        h.mount(
            div()
                .class(css::menu)
                .class(class)
                .popover(Popover::Manual),
        )
    };
    let (a, b) = (add(css::red), add(css::blue));
    h.frame();
    for (first, last, color) in [(a, b, BLUE), (b, a, RED)] {
        for id in [first, last] {
            h.ui_mut().show_popover(id);
        }
        h.frame();
        assert_eq!(top_layer(&h), [first, last]);
        assert_eq!(
            h.ui()
                .hit_test(h.window(), kurbo::Point::new(130.0, 70.0)),
            Some(last)
        );
        assert_eq!(draw(&h).at(130, 70), color);
        for id in [first, last] {
            h.ui_mut().hide_popover(id);
        }
        h.frame();
    }
}

#[test]
fn it_is_not_there_in_what_is_not() {
    let mut h = harness();
    let menu = NodeRef::new();
    let hidden = h.mount(
        div().child(
            div()
                .class(css::menu)
                .popover(Popover::Manual)
                .node_ref(menu),
        ),
    );
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.ui_mut().set_style(hidden, |s| s.display(Display::None));
    h.frame();
    assert_eq!(draw(&h).at(130, 70), WHITE);
    assert_eq!(
        h.ui().hit_test(h.window(), kurbo::Point::new(130.0, 70.0)),
        Some(h.root())
    );
    h.ui_mut().set_style(hidden, |s| s.display(Display::Block));
    h.frame();
    assert_eq!(draw(&h).at(130, 70), BLUE);
}

// Style.

#[test]
fn its_states_and_backdrop_can_be_styled() {
    let mut h = harness();
    let menu = h.mount(
        div()
            .class([css::menu, css::flex, css::dimmed])
            .popover(Popover::Manual),
    );
    h.frame();
    assert_eq!(h.ui().style(menu).unwrap().display, Display::None);
    h.ui_mut().show_popover(menu);
    h.frame();
    assert_eq!(h.ui().style(menu).unwrap().display, Display::Flex);
    let image = draw(&h);
    assert_eq!((image.at(5, 5), image.at(130, 70)), (RED, BLUE));
    h.ui_mut().hide_popover(menu);
    h.frame();
    let whole = Rect::new(0.0, 0.0, 200.0, 100.0);
    assert_eq!(h.ui().damage(h.window()).rects(), [whole]);
    assert_eq!(draw(&h).at(5, 5), WHITE);

    let ask = h.mount(
        dialog()
            .class([css::modal, css::open])
            .child(sized(10.0, 10.0)),
    );
    h.ui_mut().show_popover(ask);
    h.frame();
    assert_eq!(h.rect(ask).width(), 50.0);
    assert_eq!(draw(&h).at(100, 50), BLUE);
}

#[test]
fn it_fades_in_and_out_over_everything() {
    let mut h = harness();
    let menu = NodeRef::new();
    h.mount(
        div().class(css::clip).child(sized(10.0, 30.0)).child(
            div()
                .class(css::fades)
                .popover(Popover::Manual)
                .node_ref(menu),
        ),
    );
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.frame();
    assert_eq!(draw(&h).at(50, 20), WHITE, "it starts clear");
    assert_eq!(draw(&h).at(150, 50), WHITE);
    h.wait(ms(50));
    let half = |c: [u8; 4]| c.iter().any(|v| (120..136).contains(v));
    assert!(half(draw(&h).at(150, 50)), "the backdrop too");
    h.wait(ms(50));
    assert_eq!(draw(&h).at(50, 20), BLUE);
    assert_eq!(draw(&h).at(150, 50), RED);

    h.ui_mut().hide_popover(node(menu));
    assert!(!is_open(&h, node(menu)));
    h.frame();
    h.wait(ms(50));
    assert_eq!(top_layer(&h), [node(menu)], "still on its way out");
    assert!(half(draw(&h).at(150, 50)));
    let shown = h.ui().style(node(menu)).unwrap();
    assert!((shown.opacity - 0.5).abs() < 0.01);
    assert_eq!(h.rect(node(menu)), Rect::new(0.0, 0.0, 60.0, 40.0));

    // Opened again, it goes on from there.
    h.ui_mut().show_popover(node(menu));
    h.frame();
    assert_eq!(top_layer(&h), [node(menu)]);
    let shown = h.ui().style(node(menu)).unwrap();
    assert!((shown.opacity - 0.5).abs() < 0.01);
    h.settle();
    assert_eq!(draw(&h).at(50, 20), BLUE);

    h.ui_mut().hide_popover(node(menu));
    h.settle();
    assert_eq!(top_layer(&h), []);
    assert_eq!(draw(&h).at(50, 20), WHITE);
    assert_eq!(draw(&h).at(150, 50), WHITE);
}

// Following signals.

#[test]
fn a_binding_goes_both_ways() {
    let mut h = harness();
    let asking = RwSignal::new(false);
    let ask = h.mount(dialog().open(bind(asking)));
    h.frame();
    assert!(!is_open(&h, ask));
    asking.set(true);
    h.frame();
    assert!(is_open(&h, ask));
    h.key(escape());
    assert!(!asking.get_untracked());
    h.frame();
    assert!(!is_open(&h, ask));
    h.ui_mut().show_popover(ask);
    assert!(asking.get_untracked());
}

#[test]
fn a_binding_that_keeps_its_value_has_the_popover_follow() {
    let mut h = harness();
    let log = Log::default();
    let menu = h.mount(
        told("menu", Popover::Auto, &log)
            .open(bind_with(|| true, |_| {})),
    );
    h.frame();
    assert_eq!(log.take(), ["menu opened"]);
    h.key(escape());
    assert_eq!(log.take(), ["menu closed"]);
    h.frame();
    assert!(is_open(&h, menu));
    assert_eq!(log.take(), Vec::<String>::new(), "it never closed");
}

#[test]
fn a_closure_goes_one_way() {
    let mut h = harness();
    let shown = RwSignal::new(true);
    let log = Log::default();
    let menu = h.mount(
        told("menu", Popover::Auto, &log).open(move || shown.get()),
    );
    h.frame();
    assert!(is_open(&h, menu));
    h.key(escape());
    h.frame();
    assert!(!is_open(&h, menu));
    assert!(shown.get_untracked());
    shown.set(false);
    h.frame();
    shown.set(true);
    h.frame();
    assert!(is_open(&h, menu));
    assert_eq!(
        log.take(),
        ["menu opened", "menu closed", "menu opened"]
    );
}

#[test]
fn a_handler_can_open_and_remove() {
    let mut h = harness();
    let there = RwSignal::new(true);
    let second = NodeRef::new();
    let first: Dialog =
        dialog().open(true).on_toggle(move |cx, open| {
            if !open {
                let next = second.get_untracked();
                cx.defer(move |ui| {
                    ui.show_popover(next.unwrap());
                });
                there.set(false);
            }
        });
    let first = RefCell::new(Some(first));
    h.mount(div().child(show(
        move || there.get(),
        move || first.take().expect("shown once"),
    )));
    h.mount(dialog().node_ref(second));
    h.frame();
    h.key(escape());
    assert!(is_open(&h, node(second)));
    h.frame();
    assert_eq!(top_layer(&h), [node(second)]);
}

// Trees that change.

#[test]
fn removing_and_moving_keep_the_list_right() {
    let mut h = harness();
    let menu = NodeRef::new();
    let holder = h.mount(
        div().child(
            div()
                .class([css::menu, css::dimmed])
                .popover(Popover::Manual)
                .node_ref(menu),
        ),
    );
    h.frame();
    h.ui_mut().show_popover(node(menu));
    h.frame();
    let other = h.ui_mut().add_window();
    let root = h.ui().content(other);
    h.ui_mut().append(root, holder).unwrap();
    assert_eq!(top_layer(&h), []);
    assert_eq!(
        h.ui().top_layer(other).collect::<Vec<_>>(),
        [node(menu)]
    );
    h.frame();
    assert!(!h.ui().damage(h.window()).rects().is_empty());
    assert_eq!(draw(&h).at(5, 5), WHITE);
    assert_eq!(
        h.ui().hit_test(other, kurbo::Point::new(130.0, 70.0)),
        menu.get()
    );
    h.ui_mut().remove(holder).unwrap();
    assert_eq!(h.ui().top_layer(other).count(), 0);
    h.frame();
    assert_eq!(
        h.ui().hit_test(other, kurbo::Point::new(130.0, 70.0)),
        Some(root)
    );
}

#[test]
fn an_idle_window_stays_idle_with_one_open() {
    let mut h = harness();
    let menu = h.mount(
        div().class([css::menu, css::dimmed]).popover(Popover::Auto),
    );
    h.frame();
    h.ui_mut().show_popover(menu);
    h.frame();
    assert_eq!(h.ui().next_frame(), None);
    h.frame();
    assert!(h.ui().damage(h.window()).rects().is_empty());
}

/// Runs a frame `after` the last. Every pixel it changes must be in what
/// it says it damaged, or the window would keep showing the old one.
fn frame_damages_what_changes(h: &mut Harness, after: Duration) {
    let before = draw(h);
    h.wait(after);
    let now = draw(h);
    let damage = h.ui().damage(h.window());
    for y in 0..now.height {
        for x in 0..now.width {
            let point = (x as f64 + 0.5, y as f64 + 0.5);
            assert!(
                before.at(x, y) == now.at(x, y)
                    || damage
                        .rects()
                        .iter()
                        .any(|r| r.contains(point)),
                "{point:?} changed outside {damage:?}"
            );
        }
    }
}

#[test]
fn all_that_changes_is_damaged() {
    let mut h = harness();
    let shadow =
        |div: Div| div.box_shadow(Shadow::new(px(4.0), px(4.0)));
    let mut add = |classes: &[_]| {
        let menu = shadow(div())
            .class(classes.iter().copied())
            .focusable(true)
            .outline_width(px(2.0))
            .popover(Popover::Manual);
        let inside = NodeRef::new();
        h.mount(
            div()
                .class(css::clip)
                .child(menu.node_ref(inside))
                .child(sized(10.0, 60.0).class(css::red)),
        );
        node(inside)
    };
    let menus = [
        add(&[css::menu, css::blue]),
        add(&[css::menu, css::red]),
        add(&[css::fades]),
        add(&[css::menu, css::dimmed]),
    ];
    h.frame();
    let mut state = 7_u64;
    let mut next = move |n: u64| {
        state = state.wrapping_mul(6_364_136_223_846_793_005) + 1;
        ((state >> 33) % n) as usize
    };
    for _ in 0..300 {
        let id = menus[next(4)];
        let ui = h.ui_mut();
        match next(5) {
            0 | 1 => drop(ui.show_popover(id)),
            2 => drop(ui.hide_popover(id)),
            3 => {
                let left = px(next(150) as f64);
                ui.set_style(id, |s| s.left(left));
            }
            _ => {
                let parent = ui.parent(id).unwrap();
                let there = next(3) > 0;
                ui.set_style(parent, |s| {
                    s.display(if there {
                        Display::Block
                    } else {
                        Display::None
                    })
                });
            }
        }
        frame_damages_what_changes(&mut h, ms(next(4) as u64 * 20));
    }
}
