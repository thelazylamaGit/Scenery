//! What shows while the pointer rests on a node or the keyboard has it:
//! when it comes and goes, and how that goes with clicks.
#![cfg(feature = "reactive")]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::Size;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, auto, ms, px};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::ui_events::pointer::{
    PointerButtonEvent, PointerEvent, PointerId, PointerInfo,
    PointerState, PointerType, PointerUpdate,
};
use scenery_ui::{
    Div, Flags, InterestEvent, NodeBuilder, NodeId, NodeRef,
    ParentBuilder, Popover, PopoverTargetAction, div,
};

mod css {
    scenery_ui::css!(
        "
        .quick { interest-delay: 100ms 50ms; }
        .lit:interest-source { margin-left: 3px; }
        .told:interest-target { padding-left: 5px; }
        .bar:has(:interest-source) [interestfor] {
            interest-delay-start: 0s;
        }
        .bar:not([interestfor]) { width: 40px; }
        "
    );
}

const fn t(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn button() -> Div {
    sized(10.0, 10.0).focusable(true)
}

/// A popover of 30 by 20 pixels, at a place in the window.
fn popover(kind: Popover, x: f64, y: f64) -> Div {
    sized(30.0, 20.0)
        .popover(kind)
        .inset(auto())
        .margin(px(0.0))
        .left(px(x))
        .top(px(y))
}

fn node(of: NodeRef) -> NodeId {
    of.get_untracked().expect("it is there")
}

/// A window with nodes in it, and the mouse away from them.
struct Test {
    h: Harness,
}

impl Test {
    fn new(content: Div) -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(400.0, 400.0));
        h.mount(content);
        h.move_to((390.0, 390.0));
        h.settle();
        Self { h }
    }

    fn is_open(&self, id: NodeRef) -> bool {
        self.flags(id).contains(Flags::OPEN)
    }

    fn flags(&self, id: NodeRef) -> Flags {
        self.h.ui().flags(node(id)).unwrap()
    }

    /// Moves the mouse to a point, and runs a frame.
    fn point(&mut self, x: f64, y: f64) {
        self.h.move_to((x, y));
        self.h.frame();
    }

    /// Moves it where nothing is.
    fn leave(&mut self) {
        self.point(390.0, 390.0);
    }

    /// Clicks where the mouse is, and runs a frame.
    fn click(&mut self) {
        self.h.press();
        self.h.release();
        self.h.frame();
    }

    fn key(&mut self, key: NamedKey) {
        self.h.key(Key::Named(key));
        self.h.frame();
    }

    fn focused(&self) -> Option<NodeId> {
        self.h.ui().focused(self.h.window())
    }

    fn touch(&mut self, down: bool, x: f64, y: f64) {
        let event = PointerButtonEvent {
            button: None,
            pointer: finger(),
            state: at(x, y),
        };
        self.h.input(if down {
            PointerEvent::Down(event)
        } else {
            PointerEvent::Up(event)
        });
        self.h.frame();
    }
}

fn finger() -> PointerInfo {
    PointerInfo {
        pointer_id: PointerId::new(7),
        persistent_device_id: None,
        pointer_type: PointerType::Touch,
    }
}

fn at(x: f64, y: f64) -> PointerState {
    let mut state = PointerState::default();
    (state.position.x, state.position.y) = (x, y);
    state
}

/// A button at the window's corner, and its tooltip.
fn tooltip() -> (Div, NodeRef, NodeRef) {
    let (source, tip) = (NodeRef::new(), NodeRef::new());
    let content = div()
        .child(button().node_ref(source).interest_for(tip))
        .child(popover(Popover::Hint, 100.0, 50.0).node_ref(tip));
    (content, source, tip)
}

#[test]
fn a_tooltip_opens_after_a_delay_and_closes_after_another() {
    let (content, source, tip) = tooltip();
    let mut test = Test::new(content);
    assert_eq!(test.h.ui().next_frame(), None, "nothing to wait for");
    let start = test.h.now();
    test.point(5.0, 5.0);
    assert_eq!(test.h.ui().next_frame(), Some(start + t(250)));
    test.h.wait(t(249));
    assert!(!test.is_open(tip));
    test.h.wait(t(1));
    assert!(test.is_open(tip));
    assert!(test.flags(source).contains(Flags::INTEREST_SOURCE));
    assert!(test.flags(tip).contains(Flags::INTEREST_TARGET));

    test.h.settle();
    test.leave();
    test.h.wait(t(149));
    assert!(test.is_open(tip));
    test.h.wait(t(1));
    assert!(!test.is_open(tip));
    assert!(!test.flags(source).contains(Flags::INTEREST_SOURCE));
    assert!(!test.flags(tip).contains(Flags::INTEREST_TARGET));
    test.h.settle();
    assert_eq!(test.h.ui().next_frame(), None);
}

#[test]
fn passing_over_shows_nothing_and_coming_back_keeps_it() {
    let (content, _, tip) = tooltip();
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.h.wait(t(200));
    test.leave();
    test.h.wait(t(300));
    assert!(!test.is_open(tip), "it was left before its time");

    test.point(5.0, 5.0);
    test.h.wait(t(250));
    test.leave();
    test.h.wait(t(100));
    // To what it shows, over the gap between them.
    test.point(110.0, 60.0);
    test.h.wait(t(1000));
    assert!(test.is_open(tip), "it is as good as its source");
    test.leave();
    test.h.wait(t(150));
    assert!(!test.is_open(tip));
}

#[test]
fn styles_say_how_long_the_delays_are_and_how_it_looks() {
    let (source, tip, word) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(
                button()
                    .class([css::quick, css::lit])
                    .node_ref(source)
                    .interest_for(tip),
            )
            .child(
                popover(Popover::Hint, 100.0, 50.0)
                    .class(css::told)
                    .node_ref(tip)
                    .child(sized(5.0, 5.0).node_ref(word)),
            ),
    );
    test.point(5.0, 5.0);
    test.h.wait(t(99));
    assert!(!test.is_open(tip));
    test.h.wait(t(1));
    assert!(test.is_open(tip));
    assert_eq!(test.h.rect(node(source)).x0, 3.0);
    assert_eq!(test.h.rect(node(word)).x0, 105.0);
    test.leave();
    test.h.wait(t(50));
    assert!(!test.is_open(tip));
}

#[test]
fn an_endless_delay_never_comes() {
    let (source, tip) = (NodeRef::new(), NodeRef::new());
    let never = ms(f64::INFINITY);
    let mut test = Test::new(
        div()
            .child(
                button()
                    .interest_delay_start(never)
                    .node_ref(source)
                    .interest_for(tip),
            )
            .child(popover(Popover::Hint, 100.0, 50.0).node_ref(tip)),
    );
    test.point(5.0, 5.0);
    assert_eq!(test.h.ui().next_frame(), None);
    test.h.wait(t(100_000));
    assert!(!test.is_open(tip));
}

#[test]
fn the_keyboard_shows_it_and_escape_hides_it() {
    let (content, source, tip) = tooltip();
    let mut test = Test::new(div().child(content).child(button()));
    test.key(NamedKey::Tab);
    assert_eq!(test.focused(), Some(node(source)));
    test.h.wait(t(250));
    assert!(test.is_open(tip));
    test.key(NamedKey::Escape);
    assert!(!test.is_open(tip), "at once");
    test.h.wait(t(1000));
    assert!(!test.is_open(tip), "until focus comes again");
    test.key(NamedKey::Tab);
    test.key(NamedKey::Tab);
    assert_eq!(test.focused(), Some(node(source)));
    test.h.wait(t(250));
    assert!(test.is_open(tip));
    test.key(NamedKey::Tab);
    test.h.wait(t(150));
    assert!(!test.is_open(tip), "focus went on");
}

#[test]
fn a_press_that_leaves_focus_on_it_isnt_interest() {
    let (content, source, tip) = tooltip();
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.click();
    assert_eq!(test.focused(), Some(node(source)));
    test.h.wait(t(250));
    assert!(test.is_open(tip), "the pointer is on it still");
    test.leave();
    test.h.wait(t(150));
    assert!(!test.is_open(tip));
}

#[test]
fn focus_in_what_it_shows_keeps_it_and_going_back_doesnt_show_it() {
    let (source, card, link) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(button().node_ref(source).interest_for(card))
            .child(
                popover(Popover::Auto, 100.0, 50.0)
                    .node_ref(card)
                    .child(button().node_ref(link)),
            ),
    );
    test.key(NamedKey::Tab);
    test.h.wait(t(250));
    test.key(NamedKey::Tab);
    assert_eq!(test.focused(), Some(node(link)));
    test.h.wait(t(1000));
    assert!(test.is_open(card));
    test.key(NamedKey::Escape);
    assert!(!test.is_open(card));
    assert_eq!(test.focused(), Some(node(source)));
    test.h.wait(t(1000));
    assert!(!test.is_open(card), "focus only came back");
}

#[test]
fn escape_closes_a_tooltip_before_what_is_under_it() {
    let (menu, tip) = (NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(button().popover_target(menu))
            .child(
                popover(Popover::Auto, 100.0, 50.0)
                    .node_ref(menu)
                    .child(button().interest_for(tip)),
            )
            .child(popover(Popover::Hint, 200.0, 50.0).node_ref(tip)),
    );
    test.point(5.0, 5.0);
    test.click();
    test.point(105.0, 55.0);
    test.h.wait(t(250));
    assert!(test.is_open(menu) && test.is_open(tip));
    test.key(NamedKey::Escape);
    assert!(test.is_open(menu) && !test.is_open(tip));
    test.key(NamedKey::Escape);
    assert!(!test.is_open(menu));
}

/// A menu with a submenu that opens as it is pointed at, elsewhere in the
/// tree than its item.
fn menus(action: PopoverTargetAction) -> (Div, NodeRef, NodeRef) {
    let (menu, sub) = (NodeRef::new(), NodeRef::new());
    let content = div()
        .child(button().popover_target(menu))
        .child(
            popover(Popover::Auto, 100.0, 50.0)
                .node_ref(menu)
                .child(
                    button()
                        .interest_for(sub)
                        .popover_target(sub)
                        .popover_target_action(action),
                )
                .child(button()),
        )
        .child(popover(Popover::Auto, 200.0, 50.0).node_ref(sub));
    (content, menu, sub)
}

#[test]
fn a_submenu_opens_when_pointed_at_and_is_part_of_its_menu() {
    let (content, menu, sub) = menus(PopoverTargetAction::Show);
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.click();
    test.point(105.0, 55.0);
    test.h.wait(t(250));
    assert!(test.is_open(menu) && test.is_open(sub));
    // On to another item: only the submenu goes.
    test.point(105.0, 65.0);
    test.h.wait(t(150));
    assert!(test.is_open(menu) && !test.is_open(sub));
}

#[test]
fn a_click_that_shows_keeps_open_what_interest_opened() {
    let (content, menu, sub) = menus(PopoverTargetAction::Show);
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.click();
    test.point(105.0, 55.0);
    test.h.wait(t(250));
    test.click();
    assert!(test.is_open(sub), "a click doesn't close it");
    test.point(105.0, 65.0);
    test.h.wait(t(1000));
    assert!(test.is_open(menu) && test.is_open(sub));
}

#[test]
fn a_click_that_toggles_closes_what_interest_opened() {
    let (content, menu, sub) = menus(PopoverTargetAction::Toggle);
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.click();
    test.point(105.0, 55.0);
    test.h.wait(t(250));
    test.click();
    assert!(test.is_open(menu) && !test.is_open(sub));
    assert!(!test.flags(sub).contains(Flags::INTEREST_TARGET));
    test.h.wait(t(1000));
    assert!(!test.is_open(sub), "the pointer has to come again");
    // And opened by a click, it stays as the pointer goes.
    test.click();
    test.leave();
    test.h.wait(t(1000));
    assert!(test.is_open(sub));
}

#[test]
fn a_click_that_hides_closes_only() {
    let (toast, close) = (NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(
                button()
                    .popover_target(toast)
                    .popover_target_action(PopoverTargetAction::Hide),
            )
            .child(
                popover(Popover::Manual, 100.0, 50.0)
                    .node_ref(toast)
                    .child(
                        button()
                            .node_ref(close)
                            .popover_target(toast)
                            .popover_target_action(
                                PopoverTargetAction::Hide,
                            ),
                    ),
            ),
    );
    test.point(5.0, 5.0);
    test.click();
    assert!(!test.is_open(toast));
    test.h.ui_mut().show_popover(node(toast));
    test.h.frame();
    test.h.click(node(close));
    test.h.frame();
    assert!(!test.is_open(toast));
}

#[test]
fn what_is_shown_from_what_is_shown_keeps_both() {
    let (card, inner) = (NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(button().interest_for(card))
            .child(
                popover(Popover::Auto, 100.0, 50.0)
                    .node_ref(card)
                    .child(button().interest_for(inner)),
            )
            .child(
                popover(Popover::Auto, 200.0, 50.0).node_ref(inner),
            ),
    );
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    test.point(105.0, 55.0);
    test.h.wait(t(250));
    assert!(test.is_open(card) && test.is_open(inner));
    test.point(205.0, 55.0);
    test.h.wait(t(1000));
    assert!(test.is_open(card) && test.is_open(inner));
    test.leave();
    test.h.wait(t(150));
    assert!(!test.is_open(card) && !test.is_open(inner));
}

#[test]
fn a_menu_in_a_button_doesnt_show_the_buttons_tooltip() {
    let (menu, tip) = (NodeRef::new(), NodeRef::new());
    let mut test = Test::new(
        div()
            .child(
                button()
                    .popover_target(menu)
                    .interest_for(tip)
                    .child(
                        popover(Popover::Auto, 100.0, 50.0)
                            .node_ref(menu),
                    ),
            )
            .child(popover(Popover::Hint, 200.0, 50.0).node_ref(tip)),
    );
    test.h.ui_mut().show_popover(node(menu));
    test.h.frame();
    test.point(105.0, 55.0);
    test.h.wait(t(1000));
    assert!(!test.is_open(tip));
}

/// A tooltip that writes down what it is told, and refuses what `refuses`
/// picks.
fn told(
    refuses: impl Fn(&InterestEvent) -> bool + 'static,
) -> (Div, NodeRef, Rc<RefCell<Vec<&'static str>>>) {
    let (first, second, tip) =
        (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let log = Rc::<RefCell<Vec<_>>>::default();
    let content = div()
        .child(button().node_ref(first).interest_for(tip))
        .child(button().node_ref(second).interest_for(tip))
        .child(
            popover(Popover::Hint, 100.0, 50.0)
                .node_ref(tip)
                .on_interest({
                    let log = Rc::clone(&log);
                    move |cx, event| {
                        let first = first.get_untracked();
                        let what = match *event {
                            InterestEvent::Shown { source }
                                if Some(source) == first =>
                            {
                                "first shown"
                            }
                            InterestEvent::Shown { .. } => {
                                "second shown"
                            }
                            InterestEvent::Lost { source }
                                if Some(source) == first =>
                            {
                                "first lost"
                            }
                            InterestEvent::Lost { .. } => {
                                "second lost"
                            }
                        };
                        log.borrow_mut().push(what);
                        if refuses(event) {
                            cx.prevent_default();
                        }
                    }
                }),
        );
    (content, tip, log)
}

#[test]
fn one_source_at_a_time_shows_a_target() {
    let (content, tip, log) = told(|_| false);
    let mut test = Test::new(content);
    test.key(NamedKey::Tab);
    test.h.wait(t(250));
    assert_eq!(log.take(), ["first shown"]);
    test.point(5.0, 15.0);
    test.h.wait(t(250));
    assert_eq!(log.take(), ["first lost", "second shown"]);
    assert!(test.is_open(tip));
}

#[test]
fn a_handler_can_refuse_to_show_it() {
    let (content, tip, log) =
        told(|event| matches!(event, InterestEvent::Shown { .. }));
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    assert_eq!(log.take(), ["first shown"]);
    assert!(!test.is_open(tip));
    test.leave();
    test.h.wait(t(1000));
    assert_eq!(log.take(), [""; 0], "it never had it to lose");
}

#[test]
fn a_handler_can_refuse_to_lose_it_but_not_to_escape() {
    let (content, tip, log) =
        told(|event| matches!(event, InterestEvent::Lost { .. }));
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    test.leave();
    test.h.wait(t(1000));
    test.h.wait(t(1000));
    assert!(test.is_open(tip));
    assert_eq!(log.take(), ["first shown", "first lost"], "once");
    test.key(NamedKey::Escape);
    assert_eq!(log.take(), ["first lost"]);
    assert!(!test.is_open(tip));
}

#[test]
fn what_isnt_a_popover_is_only_told() {
    let panel = NodeRef::new();
    let mut test = Test::new(
        div()
            .child(button().interest_for(panel))
            .child(sized(20.0, 20.0).node_ref(panel)),
    );
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    let flags = test.flags(panel);
    assert!(flags.contains(Flags::INTEREST_TARGET));
    assert!(!flags.contains(Flags::OPEN));
}

#[test]
fn a_disabled_button_says_why() {
    let tip = NodeRef::new();
    let mut test = Test::new(
        div()
            .child(button().set_disabled(true).interest_for(tip))
            .child(popover(Popover::Hint, 100.0, 50.0).node_ref(tip)),
    );
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    assert!(test.is_open(tip));
}

#[test]
fn it_goes_with_its_source() {
    let (content, source, tip) = tooltip();
    let mut test = Test::new(content);
    test.point(5.0, 5.0);
    test.h.wait(t(250));
    assert!(test.is_open(tip));
    test.h.ui_mut().remove(node(source)).unwrap();
    test.h.settle();
    assert!(!test.is_open(tip));
    assert!(!test.flags(tip).contains(Flags::INTEREST_TARGET));
}

/// A button that counts its clicks, and its tooltip.
fn counted() -> (Div, NodeRef, Rc<RefCell<u32>>) {
    let tip = NodeRef::new();
    let clicks = Rc::<RefCell<u32>>::default();
    let count = Rc::clone(&clicks);
    let content = div()
        .child(
            button()
                .interest_for(tip)
                .on_click(move |_| *count.borrow_mut() += 1),
        )
        .child(popover(Popover::Hint, 100.0, 50.0).node_ref(tip));
    (content, tip, clicks)
}

#[test]
fn a_long_press_shows_it_until_a_tap_elsewhere() {
    let (content, tip, clicks) = counted();
    let mut test = Test::new(content);
    test.touch(true, 5.0, 5.0);
    test.h.wait(t(499));
    assert!(!test.is_open(tip));
    test.h.wait(t(1));
    assert!(test.is_open(tip));
    test.touch(false, 5.0, 5.0);
    test.h.wait(t(1000));
    assert!(test.is_open(tip), "a finger has to leave to read it");
    assert_eq!(*clicks.borrow(), 0, "it wasn't a tap");
    test.touch(true, 300.0, 300.0);
    test.touch(false, 300.0, 300.0);
    assert!(!test.is_open(tip));
}

#[test]
fn a_tap_or_a_slide_is_no_long_press() {
    let (content, tip, clicks) = counted();
    let mut test = Test::new(content);
    test.touch(true, 5.0, 5.0);
    test.h.wait(t(100));
    test.touch(false, 5.0, 5.0);
    test.h.wait(t(1000));
    assert!(!test.is_open(tip));
    assert_eq!(*clicks.borrow(), 1);

    test.touch(true, 5.0, 5.0);
    test.h.input(PointerEvent::Move(PointerUpdate {
        pointer: finger(),
        current: at(5.0, 30.0),
        coalesced: Vec::new(),
        predicted: Vec::new(),
    }));
    test.h.wait(t(1000));
    assert!(!test.is_open(tip));
}

/// A stylesheet can have the next show at once while another does.
#[test]
fn the_next_of_a_bar_doesnt_wait() {
    let tips = [NodeRef::new(), NodeRef::new()];
    let [first, second] = tips;
    let mut test = Test::new(
        div()
            .child(div().class(css::bar).child([
                button().interest_for(first),
                button().interest_for(second),
            ]))
            .child(tips.map(|tip| {
                popover(Popover::Hint, 100.0, 100.0).node_ref(tip)
            })),
    );
    let open = |test: &Test| tips.map(|tip| test.is_open(tip));
    test.point(5.0, 5.0);
    test.h.wait(t(200));
    assert_eq!(open(&test), [false, false]);
    test.h.wait(t(60));
    assert_eq!(open(&test), [true, false]);
    test.point(5.0, 15.0);
    assert_eq!(open(&test), [false, true]);
    // Once nothing shows, it waits as at first.
    test.leave();
    test.h.wait(t(200));
    assert_eq!(open(&test), [false, false]);
    test.point(5.0, 5.0);
    assert_eq!(open(&test), [false, false]);
}
