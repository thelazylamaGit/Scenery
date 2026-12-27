//! Zooming a window, by a program, the keys and the wheel.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::{Rect, Size, Vec2};
use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Display, Overflow, Styled, pct, px};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, Modifiers};
use scenery_ui::{
    Div, NodeBuilder, NodeId, ParentBuilder, ScrollPhase, div,
};

const COMMAND: Modifiers = if cfg!(target_os = "macos") {
    Modifiers::META
} else {
    Modifiers::CONTROL
};
const NOTCH: ScrollDelta = ScrollDelta::LineDelta(0.0, 1.0);
const NOTCH_BACK: ScrollDelta = ScrollDelta::LineDelta(0.0, -1.0);

/// A window 400 × 300 showing `root`, laid out.
fn showing(root: Div) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(400.0, 300.0));
    let id = h.mount(root);
    h.frame();
    (h, id)
}

fn zoom(h: &Harness) -> f64 {
    h.ui().zoom(h.window())
}

fn set_zoom(h: &mut Harness, zoom: f64) {
    let window = h.window();
    h.ui_mut().set_zoom(window, zoom);
    h.frame();
}

fn press(h: &mut Harness, key: &str) -> f64 {
    h.key(Key::Character(key.into()));
    zoom(h)
}

#[test]
fn a_zoomed_window_is_as_one_on_a_display_of_that_scale() {
    let (mut h, id) = showing(
        div()
            .width(pct(50.0))
            .height(px(33.0))
            .border_width(px(1.0))
            .border_color(Color::WHITE)
            .child("Zoomed"),
    );
    set_zoom(&mut h, 2.0);
    assert_eq!(h.rect(id), Rect::new(0.0, 0.0, 100.0, 33.0));
    let changed = h.ui().damage(h.window()).rects().to_vec();
    assert_eq!(changed, [Rect::new(0.0, 0.0, 200.0, 150.0)]);
    let zoomed = format!("{:?}", h.paint());

    set_zoom(&mut h, 1.0);
    assert_ne!(format!("{:?}", h.paint()), zoomed);
    let window = h.window();
    h.ui_mut()
        .set_viewport(window, Size::new(200.0, 150.0), 2.0);
    h.frame();
    assert_eq!(format!("{:?}", h.paint()), zoomed);
}

#[test]
fn the_zoom_is_kept_at_another_size_and_scale() {
    let (mut h, _) = showing(div());
    set_zoom(&mut h, 2.0);
    let window = h.window();
    h.ui_mut()
        .set_viewport(window, Size::new(800.0, 600.0), 1.5);
    let now = h.ui().viewport(window);
    assert_eq!(now, (Size::new(400.0, 300.0), 3.0));
    set_zoom(&mut h, 1.0);
    let now = h.ui().viewport(window);
    assert_eq!(now, (Size::new(800.0, 600.0), 1.5));
}

#[test]
fn media_widths_are_of_the_window_as_zoomed() {
    mod sheet {
        scenery_ui::css!(
            ".pane { height: 10px }
             @media (max-width: 300px) { .pane { height: 20px } }"
        );
    }
    let mut h = Harness::new();
    h.ui_mut().add_stylesheet(&sheet::STYLESHEET);
    h.resize(Size::new(400.0, 300.0));
    let id = h.mount(div().class(sheet::pane));
    h.frame();
    assert_eq!(h.rect(id).height(), 10.0);
    set_zoom(&mut h, 1.5);
    assert_eq!(h.rect(id).height(), 20.0);
}

#[test]
fn keys_step_through_the_levels_and_back_to_one() {
    let (mut h, _) = showing(div());
    // Not without the command key, nor when Alt types with it.
    assert_eq!(press(&mut h, "+"), 1.0);
    h.hold(COMMAND | Modifiers::ALT);
    assert_eq!(press(&mut h, "+"), 1.0);

    h.hold(COMMAND);
    assert_eq!(press(&mut h, "="), 1.1);
    h.hold(COMMAND | Modifiers::SHIFT);
    assert_eq!(press(&mut h, "+"), 1.25);
    h.hold(COMMAND);
    assert_eq!(press(&mut h, "-"), 1.1);
    // From between two levels, to the next.
    set_zoom(&mut h, 1.3);
    assert_eq!(press(&mut h, "-"), 1.25);
    // A level saved as a percentage is that level.
    set_zoom(&mut h, 0.33);
    assert_eq!(press(&mut h, "+"), 0.5);
    assert_eq!(press(&mut h, "0"), 1.0);

    for _ in 0..20 {
        press(&mut h, "+");
    }
    assert_eq!(zoom(&h), 5.0);
    for _ in 0..20 {
        press(&mut h, "-");
    }
    assert_eq!(zoom(&h), 0.25);
    set_zoom(&mut h, 100.0);
    assert_eq!(zoom(&h), 5.0);
}

#[test]
fn the_wheel_zooms_rather_than_scrolls() {
    let (mut h, id) = showing(
        div()
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .child(div().height(px(1000.0))),
    );
    h.move_to((50.0, 50.0));
    h.hold(COMMAND);
    h.scroll(NOTCH);
    assert_eq!(zoom(&h), 1.1);
    h.scroll(NOTCH_BACK);
    h.scroll(NOTCH_BACK);
    assert_eq!(zoom(&h), 0.9);
    h.settle();
    assert_eq!(h.ui().scroll_offset(id), Some(Vec2::ZERO));

    h.hold(Modifiers::empty());
    h.scroll(NOTCH_BACK);
    h.settle();
    assert_eq!(zoom(&h), 0.9);
    assert!(h.ui().scroll_offset(id).unwrap().y > 0.0);
}

#[test]
fn parts_of_a_notch_add_up_until_the_wheel_turns_back() {
    let (mut h, _) = showing(div());
    h.hold(COMMAND);
    let mut turn = |y| {
        h.scroll(ScrollDelta::LineDelta(0.0, y));
        zoom(&h)
    };
    assert_eq!(turn(0.5), 1.0);
    assert_eq!(turn(0.5), 1.1);
    assert_eq!(turn(0.75), 1.1);
    assert_eq!(turn(-0.5), 1.1);
    assert_eq!(turn(-0.5), 1.0);
    assert_eq!(turn(2.0), 1.25);
    // What the system scrolls on after the fingers lift isn't theirs.
    h.scroll_in(NOTCH, ScrollPhase::Momentum);
    assert_eq!(zoom(&h), 1.25);
}

#[test]
fn a_handler_can_have_the_keys_and_the_wheel_for_itself() {
    let (mut h, id) = showing(
        div()
            .height(px(300.0))
            .focusable(true)
            .on_key(|cx, _| cx.prevent_default())
            .on_pointer(|cx, _| cx.prevent_default()),
    );
    h.ui_mut().focus(id);
    h.move_to((50.0, 50.0));
    h.hold(COMMAND);
    h.scroll(NOTCH);
    assert_eq!(press(&mut h, "+"), 1.0);
}

#[test]
fn only_the_program_zooms_a_window_users_cannot() {
    let (mut h, id) = showing(
        div()
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .child(div().height(px(1000.0))),
    );
    let window = h.window();
    h.ui_mut().set_user_zoom(window, false);
    h.move_to((50.0, 50.0));
    h.hold(COMMAND);
    assert_eq!(press(&mut h, "+"), 1.0);
    h.scroll(NOTCH_BACK);
    h.settle();
    assert_eq!(zoom(&h), 1.0);
    assert!(h.ui().scroll_offset(id).unwrap().y > 0.0);

    set_zoom(&mut h, 1.5);
    assert_eq!(press(&mut h, "0"), 1.5);
    h.ui_mut().set_user_zoom(window, true);
    assert_eq!(press(&mut h, "0"), 1.0);
}

#[test]
fn a_pointer_that_stays_is_over_what_moved_under_it() {
    use scenery_ui::Flags;

    let (mut h, _) = showing(div());
    let first = h.mount(div().height(px(40.0)));
    let second = h.mount(div().height(px(40.0)));
    h.frame();
    h.move_to((10.0, 50.0));
    let hovered = |h: &Harness, id| {
        h.ui().flags(id).unwrap().contains(Flags::HOVER)
    };
    assert!(hovered(&h, second));
    set_zoom(&mut h, 2.0);
    assert!(hovered(&h, first) && !hovered(&h, second));
}

#[test]
fn every_node_that_asks_is_told_of_a_change_once() {
    let told = Rc::new(RefCell::new(Vec::new()));
    let hear = |name: &'static str| {
        let told = told.clone();
        div().on_zoom(move |cx, zoom| {
            told.borrow_mut().push((name, zoom, cx.window()));
        })
    };
    let (mut h, _) = showing(
        hear("outer").child(hear("inner").display(Display::None)),
    );
    let window = h.window();
    set_zoom(&mut h, 1.5);
    set_zoom(&mut h, 1.5);
    let once = [("outer", 1.5, window), ("inner", 1.5, window)];
    assert_eq!(*told.borrow(), once);
    // Another size isn't another zoom.
    h.resize(Size::new(300.0, 300.0));
    h.frame();
    assert_eq!(told.borrow().len(), 2);
    h.hold(COMMAND);
    press(&mut h, "0");
    assert_eq!(
        told.borrow()[2..],
        [("outer", 1.0, window), ("inner", 1.0, window)]
    );
}
