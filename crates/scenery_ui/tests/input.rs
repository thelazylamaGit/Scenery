//! Input through the public API: which node is hit, the way events take,
//! capture, hover, focus and the keyboard.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::{Affine, Point, Rect, Size};
use peniko::Color;
use scenery_render::{DisplayList, Paint, RoundedBox, Sink};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Cursor, CursorIcon, Display, Overflow, PointerEvents, Styled,
    Visibility, px,
};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{
    Key, KeyboardEvent, Modifiers, NamedKey,
};
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerState, PointerType,
};
use scenery_ui::{
    Div, DragData, DragEvent, DragKind, EventCx, Flags, FocusEvent,
    Handlers, Input, NodeBuilder, NodeId, PaintCx, ParentBuilder,
    Phase, TextEvent, Widget, custom, div, surface,
};

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

/// What handlers saw, in order.
#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn add(&self, entry: impl Into<String>) {
        self.0.borrow_mut().push(entry.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

fn name(event: &PointerEvent) -> &'static str {
    match event {
        PointerEvent::Down(_) => "down",
        PointerEvent::Up(_) => "up",
        PointerEvent::Move(_) => "move",
        PointerEvent::Cancel(_) => "cancel",
        PointerEvent::Enter(_) => "enter",
        PointerEvent::Leave(_) => "leave",
        PointerEvent::Scroll(_) => "scroll",
        PointerEvent::Gesture(_) => "gesture",
    }
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn row() -> Div {
    div().display(Display::Flex)
}

/// `node`, logging its pointer events and clicks as `label`.
fn logged(node: Div, label: &'static str, log: &Log) -> Div {
    let (pointer, click) = (log.clone(), log.clone());
    node.on_pointer(move |_, e| {
        pointer.add(format!("{label} {}", name(e)));
    })
    .on_click(move |_| click.add(format!("{label} click")))
}

fn child(h: &Harness, id: NodeId, at: usize) -> NodeId {
    h.ui().children(id).nth(at).expect("it has that many")
}

fn hit(h: &Harness, x: f64, y: f64) -> Option<NodeId> {
    h.ui().hit_test(h.window(), Point::new(x, y))
}

fn has(h: &Harness, id: NodeId, flags: Flags) -> bool {
    h.ui().flags(id).expect("live").contains(flags)
}

fn space() -> Key {
    Key::Character(" ".into())
}

// Hit testing.

#[test]
fn the_last_painted_is_hit_first() {
    let mut h = Harness::new();
    let pair = h.mount(
        row()
            .child(sized(20.0, 20.0))
            .child(sized(20.0, 20.0).margin_left(px(-10.0))),
    );
    h.frame();
    let (a, b) = (child(&h, pair, 0), child(&h, pair, 1));
    assert_eq!(hit(&h, 5.0, 5.0), Some(a));
    assert_eq!(hit(&h, 15.0, 5.0), Some(b), "they overlap here");
    assert_eq!(hit(&h, 100.0, 5.0), Some(pair));
    assert_eq!(hit(&h, 100.0, 500.0), Some(h.root()));
    assert_eq!(hit(&h, 800.0, 5.0), None, "outside the window");
}

#[test]
fn a_child_outside_its_parent_is_hit_unless_clipped() {
    let mut h = Harness::new();
    let parent = h.mount(sized(10.0, 10.0).child(sized(50.0, 50.0)));
    h.frame();
    let inner = child(&h, parent, 0);
    assert_eq!(hit(&h, 40.0, 40.0), Some(inner));
    h.ui_mut()
        .set_style(parent, |s| s.overflow(Overflow::Hidden));
    h.frame();
    assert_eq!(hit(&h, 5.0, 5.0), Some(inner));
    assert_eq!(hit(&h, 40.0, 40.0), Some(h.root()));
}

#[test]
fn rounded_corners_are_not_hit() {
    let mut h = Harness::new();
    let disc = h.mount(
        sized(40.0, 40.0)
            .border_radius(px(1e3))
            .overflow(Overflow::Hidden)
            .child(sized(40.0, 40.0)),
    );
    h.frame();
    assert_eq!(hit(&h, 20.0, 20.0), Some(child(&h, disc, 0)));
    assert_eq!(hit(&h, 2.0, 2.0), Some(h.root()), "clips its child");
}

#[test]
fn pointer_events_none_is_inherited_until_turned_on_again() {
    let mut h = Harness::new();
    let glass = h.mount(
        sized(40.0, 40.0)
            .pointer_events(PointerEvents::None)
            .child(sized(40.0, 10.0))
            .child(
                sized(40.0, 10.0).pointer_events(PointerEvents::Auto),
            ),
    );
    h.frame();
    assert_eq!(hit(&h, 5.0, 5.0), Some(h.root()));
    assert_eq!(hit(&h, 5.0, 15.0), Some(child(&h, glass, 1)));
    assert_eq!(hit(&h, 5.0, 35.0), Some(h.root()));
}

#[test]
fn hidden_nodes_are_not_hit() {
    let mut h = Harness::new();
    let outer = h.mount(sized(40.0, 40.0).child(sized(10.0, 10.0)));
    h.frame();
    h.ui_mut().set_style(outer, |s| s.display(Display::None));
    h.frame();
    assert_eq!(hit(&h, 5.0, 5.0), Some(h.root()));
    h.ui_mut().set_style(outer, |s| s.display(Display::Block));
    h.frame();
    assert_eq!(hit(&h, 5.0, 5.0), Some(child(&h, outer, 0)));
}

#[test]
fn invisible_nodes_keep_their_place_but_nothing_finds_them() {
    let mut h = Harness::new();
    let outer = h.mount(
        sized(40.0, 40.0)
            .background(Color::BLACK)
            .focusable(true)
            .child(sized(40.0, 10.0).background(Color::BLACK))
            .child(
                sized(40.0, 10.0)
                    .background(Color::WHITE)
                    .visibility(Visibility::Visible),
            )
            .child(surface().width(px(5.0)).height(px(5.0))),
    );
    h.frame();
    h.move_to((5.0, 5.0));
    h.ui_mut().focus(outer);
    let before = h.rect(outer);

    h.ui_mut()
        .set_style(outer, |s| s.visibility(Visibility::Hidden));
    h.frame();
    assert_eq!(h.rect(outer), before);
    assert!(!h.ui().damage(h.window()).is_empty());
    let mut surfaces = 0;
    let mut list = DisplayList::new();
    h.ui().paint(h.window(), &mut list, |_, _| surfaces += 1);
    assert_eq!(list.items().count(), 1, "only the child that shows");
    assert_eq!(surfaces, 0);
    assert!(!has(&h, outer, Flags::FOCUS));
    assert!(!has(&h, outer, Flags::HOVER), "the pointer is still");
    assert_eq!(hit(&h, 5.0, 5.0), Some(h.root()));
    assert_eq!(hit(&h, 5.0, 15.0), Some(child(&h, outer, 1)));
    h.ui_mut().focus(outer);
    assert!(!has(&h, outer, Flags::FOCUS));

    h.ui_mut()
        .set_style(outer, |s| s.visibility(Visibility::Visible));
    h.frame();
    assert!(has(&h, outer, Flags::HOVER));
}

#[test]
fn the_cursor_is_that_of_the_node_under_the_pointer() {
    let mut h = Harness::new();
    let bar = h.mount(
        sized(40.0, 40.0)
            .cursor(CursorIcon::EwResize)
            .child(sized(40.0, 10.0))
            .child(sized(40.0, 10.0).cursor(Cursor::None)),
    );
    h.frame();
    let cursor = |h: &mut Harness| {
        let window = h.window();
        h.ui_mut().cursor(window)
    };
    assert_eq!(cursor(&mut h), Some(CursorIcon::Default));
    h.move_to((5.0, 5.0));
    assert_eq!(
        cursor(&mut h),
        Some(CursorIcon::EwResize),
        "inherited"
    );
    h.move_to((5.0, 15.0));
    assert_eq!(cursor(&mut h), None);
    h.move_to((5.0, 35.0));
    assert_eq!(cursor(&mut h), Some(CursorIcon::EwResize));
    h.ui_mut().set_style(bar, |s| s.cursor(CursorIcon::Grab));
    h.frame();
    assert_eq!(cursor(&mut h), Some(CursorIcon::Grab));
    h.move_to((90.0, 90.0));
    assert_eq!(cursor(&mut h), Some(CursorIcon::Default));
}

// The way events take.

#[test]
fn events_go_down_to_the_target_and_back_up() {
    let mut h = Harness::new();
    let log = Log::default();
    let listen = |node: Div, label: &'static str| {
        let (down, up) = (log.clone(), log.clone());
        node.on_pointer(move |cx, e| {
            if let PointerEvent::Down(_) = e {
                up.add(format!("{label} {:?}", cx.phase()));
            }
        })
        .on_pointer_capture(move |cx, e| {
            if let PointerEvent::Down(_) = e {
                down.add(format!("{label} {:?} first", cx.phase()));
            }
        })
    };
    let outer = h.mount(
        listen(div(), "outer")
            .child(listen(sized(10.0, 10.0), "inner")),
    );
    h.frame();
    h.move_to((5.0, 5.0));
    let outcome = h.press();
    assert_eq!(outcome.target, Some(child(&h, outer, 0)));
    assert_eq!(
        log.take(),
        [
            "outer Capture first",
            "inner Target first",
            "inner Target",
            "outer Bubble",
        ]
    );
}

#[test]
fn stopping_keeps_an_event_from_nodes_further_on() {
    let mut h = Harness::new();
    let log = Log::default();
    let inner = logged(sized(10.0, 10.0), "inner", &log)
        .on_pointer(|cx, _| cx.stop_propagation());
    h.mount(logged(div(), "outer", &log).child(inner));
    h.frame();
    h.move_to((5.0, 5.0));
    log.take();
    h.press();
    assert_eq!(log.take(), ["inner down"]);

    let root = h.root();
    h.ui_mut().add_handlers(
        root,
        Handlers::new()
            .on_pointer_capture(|cx, _| cx.stop_propagation()),
    );
    h.move_to((6.0, 5.0));
    assert!(log.take().is_empty(), "stopped on the way down");
}

#[test]
fn points_are_in_the_nodes_own_space_at_any_scale() {
    let mut h = Harness::new();
    let seen = Rc::new(RefCell::new(None));
    let window = h.window();
    h.ui_mut()
        .set_viewport(window, Size::new(200.0, 100.0), 2.0);
    let see = Rc::clone(&seen);
    h.mount(
        sized(50.0, 50.0).margin((px(10.0), px(20.0))).on_pointer(
            move |cx, _| {
                *see.borrow_mut() = Some((cx.point(), cx.size()));
            },
        ),
    );
    h.frame();
    h.move_to((25.0, 13.0));
    assert_eq!(
        seen.take(),
        Some((Some(Point::new(5.0, 3.0)), Size::new(50.0, 50.0)))
    );
}

#[test]
fn a_content_box_is_what_padding_leaves() {
    let mut h = Harness::new();
    let seen = Rc::new(RefCell::new(None));
    let see = Rc::clone(&seen);
    h.mount(
        sized(50.0, 40.0).padding((px(5.0), px(10.0))).on_pointer(
            move |cx, _| {
                *see.borrow_mut() = cx.content_box_size(cx.node());
            },
        ),
    );
    h.frame();
    h.move_to((25.0, 13.0));
    assert_eq!(seen.take(), Some(Size::new(30.0, 30.0)));
}

#[test]
fn deferred_changes_wait_until_the_event_has_passed() {
    let mut h = Harness::new();
    let log = Log::default();
    let inner = sized(10.0, 10.0).on_click(|cx| {
        let id = cx.node();
        cx.defer(move |ui| ui.remove(id).unwrap());
    });
    let seen = log.clone();
    let outer = h.mount(div().child(inner).on_click(move |cx| {
        seen.add(format!("still {:?}", cx.target()));
    }));
    h.frame();
    let inner = child(&h, outer, 0);
    h.click(inner);
    assert_eq!(log.take(), [format!("still {inner:?}")]);
    assert!(!h.ui().contains(inner));
    assert!(h.ui().next_frame().is_some());
    h.frame();
    assert!(!h.ui().next_frame().is_some());
    // Its hover went with it, to what is there now.
    assert!(has(&h, h.root(), Flags::HOVER));
}

#[test]
fn a_click_needs_the_press_and_release_in_one_node() {
    let mut h = Harness::new();
    let log = Log::default();
    h.mount(
        logged(row(), "row", &log)
            .child(logged(sized(10.0, 10.0), "a", &log))
            .child(logged(sized(10.0, 10.0), "b", &log)),
    );
    h.frame();
    let clicks = |log: &Log| -> Vec<String> {
        log.take()
            .into_iter()
            .filter(|e| e.ends_with("click"))
            .collect()
    };
    h.move_to((5.0, 5.0));
    h.press();
    h.release();
    assert_eq!(clicks(&log), ["a click", "row click"]);
    h.press();
    h.move_to((15.0, 5.0));
    h.release();
    assert_eq!(clicks(&log), ["row click"], "both were in the row");
    h.press();
    h.move_to((15.0, 500.0));
    h.release();
    assert!(clicks(&log).is_empty());
}

#[test]
fn disabled_nodes_cover_but_get_nothing() {
    let mut h = Harness::new();
    let log = Log::default();
    let outer = h.mount(logged(div(), "outer", &log).child(
        logged(sized(10.0, 10.0), "inner", &log).focusable(true),
    ));
    h.frame();
    let inner = child(&h, outer, 0);
    assert!(h.ui_mut().focus(inner));
    h.ui_mut().set_disabled(inner, true);
    assert_eq!(h.ui().focused(h.window()), None);
    assert!(!h.ui_mut().focus(inner));
    assert_eq!(hit(&h, 5.0, 5.0), Some(inner));
    h.click(inner);
    assert_eq!(
        log.take(),
        [
            "outer enter",
            "outer move",
            "outer down",
            "outer up",
            "outer click"
        ]
    );
    assert!(has(&h, inner, Flags::HOVER), "a tooltip can say why");
}

// Hover and pressing.

#[test]
fn hover_moves_between_nodes_touching_only_those_that_differ() {
    let mut h = Harness::new();
    let log = Log::default();
    let bar = h.mount(
        logged(row(), "row", &log)
            .child(logged(sized(10.0, 10.0), "a", &log))
            .child(logged(sized(10.0, 10.0), "b", &log)),
    );
    h.frame();
    let (a, b) = (child(&h, bar, 0), child(&h, bar, 1));
    h.move_to((5.0, 5.0));
    assert_eq!(
        log.take(),
        ["row enter", "a enter", "a move", "row move"]
    );
    assert!(has(&h, a, Flags::HOVER) && has(&h, bar, Flags::HOVER));
    h.move_to((15.0, 5.0));
    assert_eq!(
        log.take(),
        ["a leave", "b enter", "b move", "row move"]
    );
    assert!(!has(&h, a, Flags::HOVER) && has(&h, b, Flags::HOVER));
    assert!(has(&h, h.root(), Flags::HOVER));

    h.input(PointerEvent::Leave(MOUSE));
    assert_eq!(log.take(), ["b leave", "row leave"]);
    assert!(!has(&h, h.root(), Flags::HOVER));
    assert!(
        !h.ui().next_frame().is_some(),
        "hover alone draws nothing"
    );
}

#[test]
fn hover_follows_content_moving_under_a_still_pointer() {
    let mut h = Harness::new();
    let column = h.mount(
        div().child(sized(10.0, 10.0)).child(sized(10.0, 50.0)),
    );
    h.frame();
    let (a, b) = (child(&h, column, 0), child(&h, column, 1));
    h.move_to((5.0, 5.0));
    h.ui_mut().set_style(a, |s| s.height(px(2.0)));
    h.frame();
    assert!(!has(&h, a, Flags::HOVER) && has(&h, b, Flags::HOVER));
}

#[test]
fn a_hover_that_moves_what_it_hovers_settles() {
    let mut h = Harness::new();
    // Jumps out from under the pointer, and back once it has left.
    let shy = h.mount(sized(10.0, 10.0).on_pointer(|cx, e| {
        let (id, left) = (
            cx.node(),
            match e {
                PointerEvent::Enter(_) => 100.0,
                PointerEvent::Leave(_) => 0.0,
                _ => return,
            },
        );
        cx.defer(move |ui| {
            ui.set_style(id, |s| s.margin_left(px(left)));
        });
    }));
    h.frame();
    h.move_to((5.0, 5.0));
    h.frame();
    // Moved away and left, which moved it back: one round, then rest.
    assert!(!h.ui().next_frame().is_some());
    assert!(h.rect(shy).x0 == 0.0 && !has(&h, shy, Flags::HOVER));
}

#[test]
fn pressing_is_active_until_released_wherever_that_is() {
    let mut h = Harness::new();
    let button = h.mount(sized(10.0, 10.0));
    h.frame();
    h.move_to((5.0, 5.0));
    h.press();
    h.move_to((300.0, 300.0));
    assert!(has(&h, button, Flags::ACTIVE));
    assert!(!has(&h, button, Flags::HOVER));
    h.release();
    assert!(!has(&h, button, Flags::ACTIVE));
    assert!(!has(&h, h.root(), Flags::ACTIVE));

    // Out of the window, too.
    h.move_to((5.0, 5.0));
    h.press();
    h.input(PointerEvent::Leave(MOUSE));
    assert!(has(&h, button, Flags::ACTIVE));
    assert!(!has(&h, h.root(), Flags::HOVER));
    h.release();
    assert!(!has(&h, button, Flags::ACTIVE));
}

// Capture.

/// A widget that drags while its button is down, and says what it saw.
struct Scrubber {
    log: Log,
    at: f64,
}

impl Widget for Scrubber {
    fn pointer(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        let x = cx.point().map_or(0.0, |p| p.x);
        self.log.add(format!("{} {x}", name(event)));
        if let PointerEvent::Down(_) = event {
            cx.capture_pointer();
        }
        if cx.flags().contains(Flags::ACTIVE) {
            let area =
                |x: f64| Rect::new(x - 1.0, 0.0, x + 1.0, 20.0);
            cx.request_paint_rect(area(self.at));
            cx.request_paint_rect(area(x));
            self.at = x;
        }
    }

    fn focus(&mut self, _: &mut EventCx<'_>, event: &FocusEvent) {
        self.log.add(format!("{event:?}"));
    }

    fn text(&mut self, _: &mut EventCx<'_>, event: &TextEvent) {
        self.log.add(format!("{event:?}"));
    }

    fn caret(&self) -> Option<Rect> {
        Some(Rect::new(self.at, 0.0, self.at + 1.0, 20.0))
    }

    fn paint(&mut self, _: &mut PaintCx<'_>, list: &mut DisplayList) {
        let playhead =
            Rect::new(self.at - 1.0, 0.0, self.at + 1.0, 20.0);
        list.rect(
            Affine::IDENTITY,
            RoundedBox::sharp(playhead),
            Paint {
                fill: Some(Color::WHITE.into()),
                stroke: None,
            },
        );
    }
}

fn scrubber(log: &Log) -> scenery_ui::Custom {
    custom(Scrubber {
        log: log.clone(),
        at: 0.0,
    })
    .focusable(true)
    .width(px(100.0))
    .height(px(20.0))
    .margin(px(10.0))
}

#[test]
fn a_captured_pointer_stays_with_its_widget_until_released() {
    let mut h = Harness::new();
    let log = Log::default();
    let track = h.mount(scrubber(&log));
    h.frame();
    h.move_to((15.0, 15.0));
    h.press();
    h.move_to((300.0, 300.0));
    h.move_to((-40.0, 15.0));
    assert!(has(&h, track, Flags::HOVER), "still its pointer");
    h.scroll(ScrollDelta::LineDelta(0.0, 1.0));
    h.release();
    h.move_to((300.0, 300.0));
    assert_eq!(
        log.take(),
        [
            "enter 5",
            "move 5",
            "down 5",
            "Gained { visible: false }",
            "move 290",
            "move -50",
            "up -50",
            "leave -50",
        ]
    );
}

#[test]
fn a_widget_can_damage_only_a_part_of_itself() {
    let mut h = Harness::new();
    let track = h.mount(scrubber(&Log::default()));
    h.frame();
    h.move_to((30.0, 15.0));
    h.press();
    h.frame();
    let damage =
        |h: &Harness| h.ui().damage(h.window()).rects().to_vec();
    let origin = h.rect(track).origin().to_vec2();
    assert_eq!(
        damage(&h),
        [
            Rect::new(0.0, 0.0, 1.0, 20.0) + origin,
            Rect::new(19.0, 0.0, 21.0, 20.0) + origin,
        ]
    );
    h.ui().mark_dirty(track, Flags::PAINT);
    h.move_to((31.0, 15.0));
    h.frame();
    assert_eq!(damage(&h), [h.rect(track)], "asked for whole too");
}

#[test]
fn losing_a_captured_pointer_says_so() {
    let mut h = Harness::new();
    let log = Log::default();
    let track = h.mount(scrubber(&log));
    h.frame();
    let lose = |h: &mut Harness, how: &dyn Fn(&mut Harness)| {
        h.move_to((15.0, 15.0));
        h.press();
        log.take();
        how(h);
        let seen = log.take();
        assert!(
            seen.iter().any(|e| e.starts_with("cancel")),
            "{seen:?}"
        );
        assert!(!has(h, track, Flags::ACTIVE));
        h.release();
        log.take();
    };
    lose(&mut h, &|h| {
        h.input(Input::WindowFocus(false));
    });
    lose(&mut h, &|h| {
        h.ui_mut().set_disabled(track, true);
    });
    h.ui_mut().set_disabled(track, false);
    lose(&mut h, &|h| {
        h.ui_mut().set_style(track, |s| s.display(Display::None));
        h.frame();
    });
}

#[test]
fn another_node_can_take_the_pointer() {
    let mut h = Harness::new();
    let log = Log::default();
    h.mount(div().child(scrubber(&log)).on_pointer(|cx, e| {
        if let PointerEvent::Move(_) = e {
            cx.capture_pointer();
        }
    }));
    h.frame();
    h.move_to((15.0, 15.0));
    h.press();
    log.take();
    h.move_to((20.0, 15.0));
    assert_eq!(log.take(), ["move 10", "cancel 10", "leave 10"]);
    h.move_to((25.0, 15.0));
    assert!(log.take().is_empty());
}

#[test]
fn removing_what_has_the_pointer_lets_it_go() {
    let mut h = Harness::new();
    let log = Log::default();
    let panel = h.mount(div().child(scrubber(&log)));
    h.frame();
    h.move_to((15.0, 15.0));
    h.press();
    h.ui_mut().remove(panel).unwrap();
    log.take();
    for pressed in [Flags::ACTIVE, Flags::FOCUS] {
        assert!(!has(&h, h.root(), pressed));
    }
    assert_eq!(h.move_to((16.0, 15.0)).target, Some(h.root()));
    h.release();
    h.frame();
    assert!(log.take().is_empty());
    assert_eq!(h.ui().focused(h.window()), None);
}

// Touch.

fn touch(kind: &str, id: u64, x: f64, y: f64) -> PointerEvent {
    // As `ui-events-winit` 0.3 sends them: no button, and no scale
    // factor.
    let pointer = PointerInfo {
        pointer_id: PointerId::new(id),
        persistent_device_id: None,
        pointer_type: PointerType::Touch,
    };
    let mut state = PointerState::default();
    state.position.x = x;
    state.position.y = y;
    let event = PointerButtonEvent {
        button: None,
        pointer,
        state,
    };
    match kind {
        "down" => PointerEvent::Down(event),
        _ => PointerEvent::Up(event),
    }
}

#[test]
fn a_finger_has_the_primary_button() {
    let mut h = Harness::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let see = Rc::clone(&seen);
    h.mount(sized(10.0, 10.0).on_pointer(move |cx, event| {
        if let PointerEvent::Down(e) | PointerEvent::Up(e) = event {
            // And what it touches has it, unasked.
            see.borrow_mut()
                .push((e.button, cx.has_pointer_capture()));
        }
    }));
    h.frame();
    h.input(touch("down", 1, 5.0, 5.0));
    h.input(touch("up", 1, 50.0, 5.0));
    assert_eq!(
        seen.take(),
        [(Some(PointerButton::Primary), true); 2]
    );
}

#[test]
fn a_node_knows_whether_it_has_the_pointer() {
    let mut h = Harness::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let see = Rc::clone(&seen);
    let inside = Rc::clone(&seen);
    h.mount(
        sized(20.0, 20.0)
            .on_pointer(move |cx, event| {
                if let PointerEvent::Down(_) = event {
                    cx.capture_pointer();
                }
                see.borrow_mut().push(cx.has_pointer_capture());
            })
            .child(sized(10.0, 10.0).on_pointer(move |cx, _| {
                assert!(!cx.has_pointer_capture(), "its parent does");
                inside.borrow_mut().push(false);
            })),
    );
    h.frame();
    h.move_to((15.0, 15.0));
    seen.take();
    h.move_to((16.0, 15.0));
    assert_eq!(seen.take(), [false], "not pressed");
    h.press();
    assert_eq!(seen.take(), [true], "at once");
    h.move_to((5.0, 5.0));
    assert_eq!(seen.take(), [true], "over what is in it");
    h.release();
    assert!(seen.take()[0], "until it is up");
    h.move_to((16.0, 16.0));
    assert!(!seen.take().contains(&true));
}

#[test]
fn a_tap_clicks_where_it_started_unless_it_slid_off() {
    let mut h = Harness::new();
    let log = Log::default();
    let window = h.window();
    h.ui_mut()
        .set_viewport(window, Size::new(200.0, 100.0), 2.0);
    let button = h.mount(logged(sized(10.0, 10.0), "b", &log));
    h.frame();
    // The mouse has the same ID, and stays where it is.
    h.move_to((100.0, 50.0));
    h.input(touch("down", 1, 10.0, 10.0));
    assert!(has(&h, button, Flags::ACTIVE));
    assert!(!has(&h, button, Flags::HOVER), "a touch hovers nothing");
    h.input(touch("up", 1, 12.0, 10.0));
    assert_eq!(log.take(), ["b down", "b up", "b click"]);
    h.input(touch("down", 1, 10.0, 10.0));
    h.input(touch("up", 1, 90.0, 90.0));
    assert_eq!(log.take(), ["b down", "b up"]);
    assert!(has(&h, h.root(), Flags::HOVER), "the mouse still does");
}

#[test]
fn two_touches_hold_their_own_nodes() {
    let mut h = Harness::new();
    let bar = h.mount(
        row().child(sized(10.0, 10.0)).child(sized(10.0, 10.0)),
    );
    h.frame();
    let (a, b) = (child(&h, bar, 0), child(&h, bar, 1));
    h.input(touch("down", 1, 5.0, 5.0));
    h.input(touch("down", 2, 15.0, 5.0));
    h.input(touch("up", 1, 5.0, 5.0));
    assert!(!has(&h, a, Flags::ACTIVE) && has(&h, b, Flags::ACTIVE));
    assert!(has(&h, bar, Flags::ACTIVE), "the second is still in it");
    h.input(touch("up", 2, 15.0, 5.0));
    assert!(!has(&h, bar, Flags::ACTIVE));
}

// Focus and the keyboard.

fn button(label: &'static str, log: &Log) -> Div {
    let (click, focus) = (log.clone(), log.clone());
    sized(10.0, 10.0)
        .focusable(true)
        .on_click(move |_| click.add(format!("{label} click")))
        .on_focus(move |_, e| focus.add(format!("{label} {e:?}")))
}

fn tab() -> Key {
    Key::Named(NamedKey::Tab)
}

#[test]
fn tab_goes_round_the_tree_in_order_skipping_what_cant_focus() {
    let mut h = Harness::new();
    let log = Log::default();
    let panel = h.mount(
        div()
            .child(button("a", &log))
            .child(sized(10.0, 10.0))
            .child(button("off", &log).set_disabled(true))
            .child(div().child(button("b", &log)))
            .child(
                div()
                    .display(Display::None)
                    .child(button("hidden", &log)),
            ),
    );
    h.frame();
    let a = child(&h, panel, 0);
    let b = child(&h, child(&h, panel, 3), 0);
    let focused = |h: &Harness| h.ui().focused(h.window());
    h.key(tab());
    assert_eq!(focused(&h), Some(a));
    assert!(has(&h, a, Flags::FOCUS | Flags::FOCUS_VISIBLE));
    h.key(tab());
    assert_eq!(focused(&h), Some(b));
    assert!(!h.ui().flags(a).unwrap().intersects(Flags::FOCUS));
    h.key(tab());
    assert_eq!(focused(&h), Some(a), "round to the first");
    h.hold(Modifiers::SHIFT);
    h.key(tab());
    assert_eq!(focused(&h), Some(b));
    h.hold(Modifiers::empty());

    // From where the pointer last pressed, though nothing has focus.
    h.move_to((5.0, 15.0));
    h.press();
    h.release();
    assert_eq!(focused(&h), None);
    h.key(tab());
    assert_eq!(focused(&h), Some(b), "the next after the press");
}

#[test]
fn a_focus_scope_keeps_tab_in_it() {
    let mut h = Harness::new();
    let log = Log::default();
    h.mount(button("behind", &log));
    let popover = h.mount(
        div()
            .focus_scope(true)
            .child(button("a", &log))
            .child(button("b", &log)),
    );
    h.frame();
    let (a, b) = (child(&h, popover, 0), child(&h, popover, 1));
    h.ui_mut().focus(a);
    for expected in [b, a, b] {
        h.key(tab());
        assert_eq!(h.ui().focused(h.window()), Some(expected));
    }
}

#[test]
fn pressing_focuses_without_showing_it() {
    let mut h = Harness::new();
    let log = Log::default();
    let a = h.mount(button("a", &log).child(sized(5.0, 5.0)));
    h.frame();
    h.move_to((2.0, 2.0));
    h.press();
    assert_eq!(log.take(), ["a Gained { visible: false }"]);
    assert!(has(&h, a, Flags::FOCUS));
    assert!(!has(&h, a, Flags::FOCUS_VISIBLE));
    h.release();
    log.take();
    h.move_to((300.0, 300.0));
    h.press();
    assert_eq!(log.take(), ["a Lost"], "pressing elsewhere blurs");
}

#[test]
fn enter_clicks_on_press_and_space_on_release() {
    let mut h = Harness::new();
    let log = Log::default();
    let a = h.mount(button("a", &log));
    h.frame();
    h.ui_mut().focus(a);
    log.take();
    h.key_down(Key::Named(NamedKey::Enter));
    assert_eq!(log.take(), ["a click"]);
    h.key_down(space());
    assert!(log.take().is_empty() && has(&h, a, Flags::ACTIVE));
    h.key_up(space());
    assert_eq!(log.take(), ["a click"]);
    assert!(!has(&h, a, Flags::ACTIVE));

    // Focus moved away while Space was held: no click.
    h.key_down(space());
    let window = h.window();
    h.ui_mut().blur(window);
    h.key_up(space());
    assert_eq!(log.take(), ["a Lost"]);
}

#[test]
fn the_root_can_take_space_before_a_focused_button() {
    let mut h = Harness::new();
    let log = Log::default();
    let a = h.mount(button("a", &log));
    let root = h.root();
    let shortcut = log.clone();
    h.ui_mut().add_handlers(
        root,
        Handlers::new().on_key_capture(move |cx, e| {
            if e.key == space() && e.state.is_down() {
                shortcut.add("play");
                cx.prevent_default();
                cx.stop_propagation();
            }
        }),
    );
    h.frame();
    h.ui_mut().focus(a);
    log.take();
    assert!(h.key(space()).default_prevented);
    assert_eq!(log.take(), ["play"], "nor clicked on release");
    h.key(Key::Named(NamedKey::Enter));
    assert_eq!(log.take(), ["a click"]);
}

#[test]
fn keys_reach_the_root_from_what_has_focus_and_without() {
    let mut h = Harness::new();
    let log = Log::default();
    let root = h.root();
    let keys = log.clone();
    h.ui_mut().add_handlers(
        root,
        Handlers::new().on_key(move |cx, e: &KeyboardEvent| {
            if e.state.is_down() {
                keys.add(format!("{:?}", cx.phase()));
            }
        }),
    );
    let item = h.mount(sized(5.0, 5.0).focusable(true));
    h.frame();
    h.key(Key::Character("k".into()));
    h.ui_mut().focus(item);
    h.key(Key::Character("k".into()));
    assert_eq!(
        log.take(),
        [
            format!("{:?}", Phase::Target),
            format!("{:?}", Phase::Bubble),
        ]
    );
}

#[test]
fn text_goes_to_the_focused_widget_which_says_where_its_caret_is() {
    let mut h = Harness::new();
    let log = Log::default();
    let field = h.mount(scrubber(&log));
    h.frame();
    let insert = || TextEvent::Insert("é".into());
    assert_eq!(h.input(insert()).target, None);
    h.ui_mut().focus(field);
    log.take();
    h.input(insert());
    assert_eq!(log.take(), [r#"Insert("é")"#]);
    assert_eq!(
        h.ui().caret(h.window()),
        Some(Rect::new(10.0, 10.0, 11.0, 30.0))
    );
}

#[test]
fn focus_goes_with_a_subtree_moved_to_another_window() {
    let mut h = Harness::new();
    let log = Log::default();
    let panel = h.mount(div().child(button("a", &log)));
    h.frame();
    let a = child(&h, panel, 0);
    h.ui_mut().focus(a);
    let other = h.ui_mut().add_window();
    let root = h.ui().content(other);
    h.ui_mut().append(root, panel).unwrap();
    assert_eq!(h.ui().focused(h.window()), None);
    assert_eq!(h.ui().focused(other), Some(a));
    assert!(has(&h, a, Flags::FOCUS));
}

// Drags.

#[test]
fn a_drop_goes_only_to_a_node_that_accepts_it() {
    let mut h = Harness::new();
    let log = Log::default();
    let zone = |label: &'static str, accepts: bool| {
        let log = log.clone();
        sized(10.0, 10.0).on_drag(move |cx, e| {
            log.add(format!("{label} {:?}", e.kind));
            if accepts {
                cx.accept_drop();
            }
        })
    };
    h.mount(row().child(zone("no", false)).child(zone("yes", true)));
    h.frame();
    let drag = |kind, x: f64| DragEvent {
        kind,
        position: Point::new(x, 5.0),
        data: DragData::Value(Rc::new(7)),
    };
    assert!(!h.input(drag(DragKind::Over, 5.0)).drop_accepted);
    assert!(h.input(drag(DragKind::Over, 15.0)).drop_accepted);
    h.input(drag(DragKind::Drop, 15.0));
    assert_eq!(
        log.take(),
        [
            "no Enter",
            "no Over",
            "no Leave",
            "yes Enter",
            "yes Over",
            "yes Over",
            "yes Drop",
        ]
    );
    h.input(drag(DragKind::Drop, 5.0));
    assert_eq!(log.take(), ["no Enter", "no Over", "no Leave"]);
}
