//! CSS anchor positioning: boxes placed by where others are.
#![cfg(feature = "reactive")]

#[path = "support/pixels.rs"]
mod pixels;

use std::time::Duration;

use kurbo::{Point, Rect, Size, Vec2};
use peniko::Color;
use pixels::draw;
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, AnchorScope, AnchorSide, AnchorSize, Area, Display,
    Easing, Overflow, Position, PositionAnchor, PositionTryOrder,
    PositionVisibility, Property, Styled, Transition, Visibility,
    anchor, anchor_size, auto, flip_block, flip_inline, flip_start,
    ms, pct, position_try, px,
};
use scenery_ui::{
    Div, IntoNode, NodeBuilder, NodeId, NodeRef, ParentBuilder,
    Popover, RwSignal, div,
};

mod css {
    scenery_ui::css!(
        "
        .anchor { anchor-name: --a; }
        .menu {
            position: fixed;
            position-anchor: --a;
            position-area: bottom span-right;
            width: 40px;
            height: 30px;
            position-try-fallbacks: --beside, flip-block;
        }
        @position-try --beside {
            position-area: right span-bottom;
            width: 20px;
        }
        "
    );
}

/// A window of 200 by 100.
fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

/// A box of 20 by 10 at a point, called `a`.
fn anchor_at(x: f64, y: f64) -> Div {
    sized(20.0, 10.0)
        .position(Position::Absolute)
        .left(px(x))
        .top(px(y))
        .anchor_name("a")
}

/// A box over the window, placed by `a`.
fn placed(width: f64, height: f64) -> Div {
    sized(width, height)
        .position(Position::Fixed)
        .position_anchor("a")
}

fn node(of: NodeRef) -> NodeId {
    of.get_untracked().expect("it is there")
}

/// Where `element` is put by an anchor at `(x, y)`.
fn put(x: f64, y: f64, element: impl IntoNode) -> Rect {
    let mut h = harness();
    h.mount(anchor_at(x, y));
    let id = h.mount(element);
    h.frame();
    h.rect(id)
}

fn is_hidden(h: &Harness, id: NodeId) -> bool {
    let point = h.rect(id).center();
    h.ui().hit_test(h.window(), point) != Some(id)
}

// Areas.

#[test]
fn an_area_is_towards_its_anchor() {
    let at = |area: (Area, Area)| {
        put(80.0, 40.0, placed(30.0, 20.0).position_area(area))
            .origin()
            .to_vec2()
    };
    use Area as A;
    for (area, x, y) in [
        ((A::Bottom, A::SpanRight), 80.0, 50.0),
        ((A::Bottom, A::SpanLeft), 70.0, 50.0),
        ((A::Bottom, A::Center), 75.0, 50.0),
        ((A::Bottom, A::SpanAll), 75.0, 50.0),
        ((A::Top, A::Right), 100.0, 20.0),
        ((A::Top, A::Left), 50.0, 20.0),
        ((A::Right, A::SpanBottom), 100.0, 40.0),
        ((A::Left, A::SpanTop), 50.0, 30.0),
        ((A::Right, A::SpanAll), 100.0, 35.0),
        ((A::Center, A::Center), 75.0, 35.0),
    ] {
        assert_eq!(at(area), Vec2::new(x, y), "{area:?}");
    }
}

#[test]
fn one_centred_over_its_anchor_stays_in_the_window() {
    let tip = || placed(60.0, 20.0).position_area(Area::Top);
    assert_eq!(put(80.0, 40.0, tip()).x0, 60.0);
    assert_eq!(put(0.0, 40.0, tip()).x0, 0.0);
    assert_eq!(put(180.0, 40.0, tip()).x0, 140.0);
}

#[test]
fn an_areas_insets_and_percentages_are_of_it() {
    let below = placed(0.0, 0.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .width(pct(50.0))
        .height(pct(100.0))
        .top(px(4.0));
    // From 80 to the window's 200, and from 50 to its 100, moved by 4.
    let rect = put(80.0, 40.0, below);
    assert_eq!(rect, Rect::new(80.0, 54.0, 140.0, 104.0));
    let fills = placed(0.0, 0.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .width(auto())
        .height(auto())
        .align_self(Align::Stretch)
        .justify_self(Align::Stretch)
        .margin(px(5.0));
    let rect = put(80.0, 40.0, fills);
    assert_eq!(rect, Rect::new(85.0, 55.0, 195.0, 95.0));
}

#[test]
fn without_an_anchor_an_area_does_nothing() {
    let alone = sized(30.0, 20.0)
        .position(Position::Fixed)
        .position_anchor("nothing")
        .position_area(Area::Bottom)
        .left(px(7.0))
        .top(px(8.0));
    let rect = put(80.0, 40.0, alone);
    assert_eq!(rect, Rect::new(7.0, 8.0, 37.0, 28.0));
}

// Functions.

#[test]
fn insets_go_by_an_anchors_sides() {
    let box_ = placed(30.0, 20.0)
        .left(anchor(AnchorSide::Right) + px(2.0))
        .top(anchor(AnchorSide::CENTER));
    let rect = put(80.0, 40.0, box_);
    assert_eq!(rect, Rect::new(102.0, 45.0, 132.0, 65.0));
    let between = placed(0.0, 0.0)
        .width(auto())
        .height(auto())
        .right(anchor(AnchorSide::Outside))
        .left(px(10.0))
        .bottom(anchor(AnchorSide::Top))
        .top(px(5.0));
    let rect = put(80.0, 40.0, between);
    assert_eq!(rect, Rect::new(10.0, 5.0, 80.0, 40.0));
}

#[test]
fn a_side_that_isnt_there_is_what_it_is_or_unset() {
    let wrong = placed(30.0, 20.0)
        // The other way, so it is as if it weren't set.
        .left(anchor(AnchorSide::Top))
        .right(px(10.0))
        .top(anchor(AnchorSide::Top).of("none").or(px(3.0)));
    let rect = put(80.0, 40.0, wrong);
    assert_eq!(rect, Rect::new(160.0, 3.0, 190.0, 23.0));
}

#[test]
fn sizes_go_by_an_anchors() {
    let menu = placed(0.0, 0.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .min_width(anchor_size(AnchorSize::Same))
        .height(anchor_size(AnchorSize::Width) + px(5.0));
    let rect = put(80.0, 40.0, menu);
    assert_eq!(rect.size(), Size::new(20.0, 25.0));
}

#[test]
fn anchor_center_goes_over_an_anchor_without_an_area() {
    let below = placed(30.0, 20.0)
        .justify_self(Align::AnchorCenter)
        .top(anchor(AnchorSide::Bottom));
    let rect = put(80.0, 40.0, below);
    assert_eq!(rect, Rect::new(75.0, 50.0, 105.0, 70.0));
}

// Which anchor.

#[test]
fn a_name_is_the_last_that_was_laid_out_before() {
    let mut h = harness();
    h.mount(anchor_at(0.0, 0.0));
    let last = h.mount(anchor_at(50.0, 0.0));
    let below =
        h.mount(placed(10.0, 10.0).position_area(Area::Bottom));
    // Out of the flow and after it, so it can't be known in time.
    h.mount(anchor_at(100.0, 0.0).position(Position::Fixed));
    h.frame();
    assert_eq!(h.rect(below).x0, 55.0);
    h.ui_mut().remove(last).unwrap();
    h.frame();
    assert_eq!(h.rect(below).x0, 5.0);
}

#[test]
fn a_scope_keeps_each_of_several_alike_its_own() {
    let mut h = harness();
    let boxes: Vec<_> = (0..3).map(|_| NodeRef::new()).collect();
    h.mount(div().children(boxes.iter().map(|&own| {
        div()
            .anchor_scope(AnchorScope::All)
            .child(sized(20.0, 20.0).anchor_name("a"))
            .child(
                placed(10.0, 10.0)
                    .position_area((Area::Right, Area::SpanBottom))
                    .node_ref(own),
            )
    })));
    h.frame();
    let tops: Vec<_> =
        boxes.iter().map(|&own| h.rect(node(own)).y0).collect();
    assert_eq!(tops, [0.0, 20.0, 40.0]);
}

#[test]
fn a_node_can_be_the_anchor_and_change() {
    let mut h = harness();
    let tabs = [NodeRef::new(), NodeRef::new()];
    let chosen = RwSignal::new(0);
    h.mount(
        div()
            .display(Display::Flex)
            .child(sized(30.0, 10.0).node_ref(tabs[0]))
            .child(sized(50.0, 10.0).node_ref(tabs[1])),
    );
    let line = h.mount(
        placed(0.0, 2.0)
            .position_anchor(move || {
                PositionAnchor::from(tabs[chosen.get()])
            })
            .left(anchor(AnchorSide::Left))
            .top(anchor(AnchorSide::Bottom))
            .width(anchor_size(AnchorSize::Width)),
    );
    let still = h.mount(
        placed(5.0, 5.0)
            .position_anchor(tabs[1])
            .position_area(Area::Bottom),
    );
    h.frame();
    assert_eq!(h.rect(line), Rect::new(0.0, 10.0, 30.0, 12.0));
    assert_eq!(h.rect(still).x0, 52.5_f64.round());
    chosen.set(1);
    h.frame();
    assert_eq!(h.rect(line), Rect::new(30.0, 10.0, 80.0, 12.0));
}

#[test]
fn a_popover_goes_by_what_opened_it() {
    let mut h = harness();
    let (menu, inner) = (NodeRef::new(), NodeRef::new());
    let file = h.mount(
        anchor_at(80.0, 10.0).focusable(true).popover_target(menu),
    );
    h.mount(
        sized(40.0, 30.0)
            .popover(Popover::Auto)
            .node_ref(menu)
            .position_area((Area::Bottom, Area::SpanRight))
            .child(
                sized(40.0, 10.0)
                    .focusable(true)
                    .popover_target(inner)
                    .child(
                        sized(30.0, 30.0)
                            .popover(Popover::Auto)
                            .node_ref(inner)
                            .position_area((
                                Area::Right,
                                Area::SpanBottom,
                            )),
                    ),
            ),
    );
    h.frame();
    h.click(file);
    h.frame();
    let menu = h.rect(node(menu));
    assert_eq!(menu, Rect::new(80.0, 20.0, 120.0, 50.0));
    h.move_to((90.0, 25.0));
    h.press();
    h.release();
    h.frame();
    // By a node in a box that is itself placed by one.
    let inner = h.rect(node(inner));
    assert_eq!(inner, Rect::new(120.0, 20.0, 150.0, 50.0));
}

#[test]
fn it_follows_its_anchor_as_that_is_laid_out_again() {
    let mut h = harness();
    let before = h.mount(sized(10.0, 10.0));
    h.mount(sized(20.0, 10.0).anchor_name("a"));
    let below = h.mount(
        placed(10.0, 10.0)
            .position_area((Area::Bottom, Area::SpanRight)),
    );
    h.frame();
    assert_eq!(h.rect(below).y0, 20.0);
    h.ui_mut().set_style(before, |s| s.height(px(25.0)));
    h.frame();
    assert_eq!(h.rect(below).y0, 35.0);
}

// Where it doesn't fit.

#[test]
fn it_flips_where_it_doesnt_fit() {
    let menu = || {
        placed(30.0, 40.0)
            .position_area((Area::Bottom, Area::SpanRight))
            .position_try_fallbacks([
                flip_block(),
                flip_inline(),
                flip_block().then(flip_inline()),
            ])
    };
    let origin = |x, y| put(x, y, menu()).origin().to_vec2();
    assert_eq!(origin(50.0, 20.0), Vec2::new(50.0, 30.0));
    assert_eq!(origin(50.0, 70.0), Vec2::new(50.0, 30.0));
    assert_eq!(origin(180.0, 20.0), Vec2::new(170.0, 30.0));
    assert_eq!(origin(180.0, 70.0), Vec2::new(170.0, 30.0));
}

#[test]
fn it_goes_beside_its_anchor_over_the_diagonal() {
    let menu = placed(30.0, 80.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .position_try_fallbacks(flip_start());
    // Sizes change places too, as CSS has them.
    let rect = put(50.0, 40.0, menu);
    assert_eq!(rect, Rect::new(70.0, 40.0, 150.0, 70.0));
}

#[test]
fn a_flip_turns_insets_margins_and_sides() {
    let menu = placed(30.0, 40.0)
        .top(anchor(AnchorSide::Bottom))
        .margin_top(px(4.0))
        .left(anchor(AnchorSide::Left))
        .position_try_fallbacks(flip_block());
    let rect = put(50.0, 70.0, menu);
    assert_eq!(rect, Rect::new(50.0, 26.0, 80.0, 66.0));
}

#[test]
fn a_try_sets_what_it_says() {
    let mut h = harness();
    h.mount(anchor_at(80.0, 80.0));
    let menu = h.mount(
        placed(30.0, 40.0)
            .position_area((Area::Bottom, Area::SpanRight))
            .position_try_fallbacks([
                position_try(|s| s.width(px(300.0))),
                position_try(|s| {
                    s.position_area((Area::Left, Area::SpanTop))
                        .width(px(50.0))
                }),
            ]),
    );
    h.frame();
    assert_eq!(h.rect(menu), Rect::new(30.0, 50.0, 80.0, 90.0));
    assert_eq!(h.ui().position_fallback(menu), Some(1));
}

#[test]
fn a_stylesheet_can_say_it_all() {
    let mut h = harness();
    let button = h.mount(anchor_at(80.0, 20.0).class(css::anchor));
    let menu = h.mount(div().class(css::menu));
    h.frame();
    assert_eq!(h.rect(menu), Rect::new(80.0, 30.0, 120.0, 60.0));
    assert_eq!(h.ui().position_fallback(menu), None);
    h.ui_mut().set_style(button, |s| s.top(px(65.0)));
    h.frame();
    assert_eq!(h.rect(menu), Rect::new(100.0, 65.0, 120.0, 95.0));
    assert_eq!(h.ui().position_fallback(menu), Some(0));
    let options = &h.ui().style(menu).unwrap().anchoring;
    let options = options.as_ref().unwrap().fallbacks.clone();
    assert_eq!(options.unwrap()[0].name(), Some("beside"));
}

#[test]
fn it_stays_as_it_is_with_nowhere_better() {
    let menu = placed(30.0, 90.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .position_try_fallbacks(flip_block());
    // It is kept in the window, over its anchor.
    let rect = put(50.0, 40.0, menu);
    assert_eq!(rect, Rect::new(50.0, 10.0, 80.0, 100.0));
}

#[test]
fn it_keeps_its_way_while_that_fits() {
    let mut h = harness();
    let button = h.mount(anchor_at(50.0, 70.0));
    let menu = h.mount(
        placed(30.0, 40.0)
            .position_area((Area::Bottom, Area::SpanRight))
            .position_try_fallbacks(flip_block()),
    );
    h.frame();
    assert_eq!(h.rect(menu).y0, 30.0);
    let mut put = |y: f64| {
        h.ui_mut().set_style(button, |s| s.top(px(y)));
        h.frame();
        h.rect(menu).y0
    };
    // It would fit below too, but it is above.
    assert_eq!(put(45.0), 5.0);
    assert_eq!(put(20.0), 30.0);
    // Nor does it go back above by itself.
    assert_eq!(put(45.0), 55.0);
    assert_eq!(put(70.0), 30.0);
    assert_eq!(put(45.0), 5.0);
    // A change of how it is placed has it start over.
    h.ui_mut().set_style(menu, |s| s.height(px(41.0)));
    h.frame();
    assert_eq!(h.rect(menu).y0, 55.0);
}

#[test]
fn the_most_room_can_go_first() {
    let menu = |order| {
        placed(30.0, 20.0)
            .position_area((Area::Bottom, Area::SpanRight))
            .position_try_fallbacks(flip_block())
            .position_try_order(order)
    };
    let y = |order| put(50.0, 60.0, menu(order)).y0;
    assert_eq!(y(PositionTryOrder::Normal), 70.0);
    assert_eq!(y(PositionTryOrder::MostHeight), 40.0);
    assert_eq!(y(PositionTryOrder::MostWidth), 70.0);
}

// Scrolling.

/// A list of 100 by 50, whose anchor is 30 down, with what is in it 200
/// high; and a box over the window under that.
fn scrolling(h: &mut Harness, menu: Div) -> (NodeId, NodeId) {
    let list = h.mount(
        sized(100.0, 50.0)
            .overflow(Overflow::Auto)
            .child(sized(10.0, 30.0))
            .child(sized(20.0, 10.0).anchor_name("a"))
            .child(sized(10.0, 160.0)),
    );
    let menu = h.mount(menu);
    h.frame();
    (list, menu)
}

fn scroll(h: &mut Harness, list: NodeId, y: f64) {
    h.ui_mut().scroll_to(list, Vec2::new(0.0, y));
    h.frame();
}

#[test]
fn it_follows_its_anchor_as_that_is_scrolled() {
    let mut h = harness();
    let menu = placed(30.0, 20.0)
        .position_area((Area::Bottom, Area::SpanRight));
    let (list, menu) = scrolling(&mut h, menu);
    assert_eq!(h.rect(menu).y0, 40.0);
    scroll(&mut h, list, 7.0);
    assert_eq!(h.rect(menu).y0, 33.0);
    assert_eq!(h.rect(menu).size(), Size::new(30.0, 20.0));
    // And goes on to where it is, whatever else is laid out.
    h.mount(sized(5.0, 5.0));
    h.frame();
    assert_eq!(h.rect(menu).y0, 33.0);
    scroll(&mut h, list, 0.0);
    assert_eq!(h.rect(menu).y0, 40.0);
}

#[test]
fn scrolling_moves_it_without_changing_its_size() {
    let mut h = harness();
    let menu = placed(30.0, 0.0)
        .height(pct(100.0))
        .position_area((Area::Bottom, Area::SpanRight));
    let (list, menu) = scrolling(&mut h, menu);
    assert_eq!(h.rect(menu), Rect::new(0.0, 40.0, 30.0, 100.0));
    scroll(&mut h, list, 10.0);
    assert_eq!(h.rect(menu), Rect::new(0.0, 30.0, 30.0, 90.0));
}

#[test]
fn one_scrolled_past_its_room_flips() {
    let mut h = harness();
    let menu = placed(30.0, 20.0)
        .position_area((Area::Top, Area::SpanRight))
        .position_try_fallbacks(flip_block());
    let (list, menu) = scrolling(&mut h, menu);
    assert_eq!(h.rect(menu).y0, 10.0);
    // A pixel isn't past it.
    scroll(&mut h, list, 1.0);
    assert_eq!(h.rect(menu).y0, 9.0);
    scroll(&mut h, list, 10.0);
    assert_eq!(h.rect(menu).y0, 0.0);
    scroll(&mut h, list, 11.0);
    assert_eq!(h.rect(menu).y0, 29.0);
    scroll(&mut h, list, 9.0);
    assert_eq!(h.rect(menu).y0, 31.0);
}

#[test]
fn it_is_hidden_with_its_anchor() {
    let mut h = harness();
    let menu = placed(30.0, 20.0)
        .position_area((Area::Bottom, Area::SpanRight));
    let (list, menu) = scrolling(&mut h, menu);
    assert!(!is_hidden(&h, menu));
    scroll(&mut h, list, 39.0);
    assert!(!is_hidden(&h, menu));
    scroll(&mut h, list, 40.0);
    assert!(is_hidden(&h, menu));
    assert!(
        h.ui()
            .damage(h.window())
            .rects()
            .iter()
            .any(|area| { area.contains((29.0, 19.0)) })
    );
    scroll(&mut h, list, 20.0);
    assert!(!is_hidden(&h, menu));
}

#[test]
fn where_it_is_hidden_is_up_to_it() {
    let hidden = |visibility, element: Div| {
        let mut h = harness();
        let a = h.mount(anchor_at(50.0, 60.0));
        let id = h.mount(element.position_visibility(visibility));
        h.ui_mut()
            .set_style(a, |s| s.visibility(Visibility::Hidden));
        h.frame();
        is_hidden(&h, id)
    };
    use PositionVisibility as V;
    let below = |height| {
        placed(30.0, height)
            .position_area((Area::Bottom, Area::SpanRight))
    };
    assert!(hidden(V::ANCHOR_VISIBLE, below(20.0)));
    assert!(!hidden(V::ALWAYS, below(20.0)));
    assert!(!hidden(V::NO_OVERFLOW, below(20.0)));
    assert!(hidden(V::NO_OVERFLOW, below(40.0)));
    assert!(!hidden(V::ANCHOR_VALID, below(20.0)));
    let lost = below(20.0).position_anchor("none");
    assert!(hidden(V::ANCHOR_VALID | V::ANCHOR_VISIBLE, lost));
}

#[test]
fn what_is_hidden_with_its_anchor_loses_focus() {
    let mut h = harness();
    let inside = NodeRef::new();
    let menu = placed(30.0, 20.0)
        .position_area((Area::Bottom, Area::SpanRight))
        .child(sized(10.0, 10.0).focusable(true).node_ref(inside));
    let (list, _) = scrolling(&mut h, menu);
    assert!(h.ui_mut().focus(node(inside)));
    scroll(&mut h, list, 60.0);
    assert_eq!(h.ui().focused(h.window()), None);
    assert!(!h.ui_mut().focus(node(inside)));
}

// Transitions.

#[test]
fn a_highlight_slides_from_anchor_to_anchor() {
    let mut h = harness();
    let tabs = [NodeRef::new(), NodeRef::new()];
    let chosen = RwSignal::new(0);
    h.mount(
        div()
            .display(Display::Flex)
            .child(sized(30.0, 10.0).node_ref(tabs[0]))
            .child(sized(50.0, 10.0).node_ref(tabs[1])),
    );
    let line = h.mount(
        placed(0.0, 2.0)
            .position_anchor(move || {
                PositionAnchor::from(tabs[chosen.get()])
            })
            .left(anchor(AnchorSide::Left))
            .top(anchor(AnchorSide::Bottom))
            .width(anchor_size(AnchorSize::Width))
            .transition([
                Transition::new(Property::Left, ms(100.0))
                    .easing(Easing::LINEAR),
                Transition::new(Property::Width, ms(100.0))
                    .easing(Easing::LINEAR),
            ]),
    );
    h.frame();
    assert_eq!(h.rect(line), Rect::new(0.0, 10.0, 30.0, 12.0));
    chosen.set(1);
    h.frame();
    assert_eq!(h.rect(line), Rect::new(0.0, 10.0, 30.0, 12.0));
    h.wait(Duration::from_millis(50));
    assert_eq!(h.rect(line), Rect::new(15.0, 10.0, 55.0, 12.0));
    // Another change of style on the way leaves it on its way.
    h.ui_mut().set_style(line, |s| s.opacity(0.5));
    h.wait(Duration::from_millis(20));
    assert_eq!(h.rect(line), Rect::new(21.0, 10.0, 65.0, 12.0));
    h.wait(Duration::from_millis(40));
    assert_eq!(h.rect(line), Rect::new(30.0, 10.0, 80.0, 12.0));
    h.frame();
    // It still goes by its anchor, not by where it ended.
    let first = node(tabs[0]);
    h.ui_mut().set_style(first, |s| s.width(px(60.0)));
    h.frame();
    h.settle();
    assert_eq!(h.rect(line), Rect::new(60.0, 10.0, 110.0, 12.0));
}

// The rest of what is laid out.

#[test]
fn many_together_are_each_where_they_would_be_alone() {
    let mut h = harness();
    let place = |x: f64, y: f64| {
        let at = NodeRef::new();
        let label = NodeRef::new();
        let anchor = anchor_at(x, y).node_ref(at);
        let own = placed(24.0, 12.0)
            .position_anchor(at)
            .position_area(Area::Top)
            .position_try_fallbacks(flip_block())
            .node_ref(label);
        (anchor, own, label)
    };
    let mut alone = Vec::new();
    let mut together = Vec::new();
    for i in 0..30 {
        let (x, y) =
            (f64::from(i * 37 % 180), f64::from(i * 13 % 90));
        let mut one = harness();
        let (anchor, own, label) = place(x, y);
        one.mount(anchor);
        one.mount(own);
        one.frame();
        alone.push(one.rect(node(label)));
        let (anchor, own, label) = place(x, y);
        h.mount(anchor);
        h.mount(own);
        together.push(label);
    }
    h.frame();
    let together: Vec<_> =
        together.into_iter().map(|l| h.rect(node(l))).collect();
    assert_eq!(together, alone);
}

#[test]
fn boxes_placed_by_each_other_still_end_up_somewhere() {
    let mut h = harness();
    let chain = |name, by| {
        sized(10.0, 10.0)
            .position(Position::Fixed)
            .anchor_name(name)
            .position_anchor(by)
            .position_area((Area::Right, Area::SpanBottom))
    };
    let first = h.mount(chain("x", "z"));
    let second = h.mount(chain("y", "x"));
    let third = h.mount(chain("z", "y"));
    h.frame();
    let xs = [first, second, third].map(|id| h.rect(id).x0);
    // The first has no anchor before it.
    assert_eq!(xs, [0.0, 10.0, 20.0]);
}

#[test]
fn one_no_longer_placed_goes_back_to_its_own_style() {
    let mut h = harness();
    h.mount(anchor_at(80.0, 40.0));
    let id = h.mount(
        placed(30.0, 20.0)
            .left(px(1.0))
            .top(px(2.0))
            .position_area(Area::Bottom),
    );
    h.frame();
    // From its part of the window, below the anchor.
    assert_eq!(h.rect(id).y0, 52.0);
    h.ui_mut().set_style(id, |s| {
        s.position_area(scenery_ui::style::PositionArea::NONE)
            .position_anchor(PositionAnchor::Normal)
    });
    h.frame();
    assert_eq!(h.rect(id), Rect::new(1.0, 2.0, 31.0, 22.0));
}

/// Numbers under what is asked for, the same in every run.
fn numbers() -> impl FnMut(usize) -> usize {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    move |under| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as usize % under
    }
}

#[test]
fn whatever_changes_only_what_is_damaged_does() {
    let mut next = numbers();
    let mut h = harness();
    let scroller = NodeRef::new();
    let anchors: Vec<_> = (0..4).map(|_| NodeRef::new()).collect();
    let color = |i: usize| {
        Color::from_rgb8(60 * i as u8, 200 - 50 * i as u8, 90)
    };
    h.mount(
        sized(120.0, 60.0)
            .overflow(Overflow::Auto)
            .node_ref(scroller)
            .child(sized(10.0, 25.0))
            .children(anchors.iter().enumerate().map(|(i, &own)| {
                sized(25.0, 12.0).background(color(i)).node_ref(own)
            }))
            .child(sized(10.0, 150.0)),
    );
    let boxes: Vec<_> = (0..4)
        .map(|i| {
            h.mount(
                sized(22.0, 14.0)
                    .position(Position::Fixed)
                    .background(color(3 - i))
                    .position_anchor(anchors[i])
                    .position_area((Area::Right, Area::SpanBottom))
                    .position_try_fallbacks([
                        flip_inline(),
                        flip_start(),
                    ]),
            )
        })
        .collect();
    h.frame();
    let mut before = draw(&h);
    for step in 0..300 {
        let at = next(4);
        let to = next(60) as f64;
        let ui = h.ui_mut();
        let (anchor, own) = (node(anchors[at]), boxes[at]);
        match next(8) {
            0 | 1 => {
                ui.scroll_to(node(scroller), Vec2::new(0.0, to));
            }
            2 => {
                ui.set_style(anchor, |s| s.width(px(to * 3.0)));
            }
            3 => {
                ui.set_style(own, |s| s.width(px(to)));
            }
            4 => {
                let area =
                    [Area::Top, Area::Bottom, Area::Left][next(3)];
                ui.set_style(own, |s| s.position_area(area));
            }
            5 => {
                ui.set_style(anchor, |s| s.translate(px(to - 30.0)));
            }
            6 => {
                ui.set_style(own, |s| {
                    s.translate((pct(to), px(30.0 - to)))
                });
            }
            _ => {
                let gone = [Display::None, Display::Block][next(2)];
                ui.set_style(anchor, |s| s.display(gone));
            }
        }
        h.frame();
        let after = draw(&h);
        let damage = h.ui().damage(h.window()).rects().to_vec();
        for (i, (was, is)) in
            before.rgba.iter().zip(&after.rgba).enumerate()
        {
            let at = Point::new(
                (i % after.width) as f64 + 0.5,
                (i / after.width) as f64 + 0.5,
            );
            assert!(
                was == is || damage.iter().any(|d| d.contains(at)),
                "{at:?} changed in step {step}, but not in {damage:?}"
            );
        }
        before = after;
        // And there is nothing left to do.
        let places: Vec<_> =
            boxes.iter().map(|&id| h.rect(id)).collect();
        h.mount(div());
        h.frame();
        let again: Vec<_> =
            boxes.iter().map(|&id| h.rect(id)).collect();
        assert_eq!(places, again, "step {step}");
    }
}
