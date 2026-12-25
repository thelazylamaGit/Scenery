//! `translate`: boxes moved from where they were laid out, with all in
//! them and nothing around them.

use std::time::Duration;

use kurbo::{Point, Rect, Size};
use peniko::Color;
use scenery_ui::devtools::FrameReport;
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Easing, Keyword, Overflow, Position, Property, Styled, Tailwind,
    Transition, Translate, ms, pct, px,
};
use scenery_ui::{Div, NodeBuilder, NodeId, ParentBuilder, div};

const RED: Color = Color::from_rgb8(255, 0, 0);

mod css {
    scenery_ui::css!(
        "
        .centred { translate: -50% calc(100% - 4px); }
        .slides { translate: none; transition: translate 100ms linear; }
        .slides.away { translate: 100% 20px; }
        "
    );
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height)).background(RED)
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h.ui_mut().report_frames(true);
    h
}

fn did(h: &Harness) -> &FrameReport {
    h.ui().frame_report().expect("frames are reported")
}

fn only(h: &Harness, id: NodeId) -> NodeId {
    h.ui().children(id).next().expect("it has a child")
}

#[test]
fn percentages_are_of_its_own_size() {
    let mut h = harness();
    let id = h.mount(sized(40.0, 10.0).left(pct(50.0)).absolute());
    h.ui_mut()
        .set_style(id, |s| s.translate((pct(-50.0), pct(100.0))));
    let next = h.mount(sized(10.0, 10.0).class(css::centred));
    h.frame();
    assert_eq!(h.rect(id), Rect::new(80.0, 10.0, 120.0, 20.0));
    assert_eq!(h.rect(next), Rect::new(-5.0, 6.0, 5.0, 16.0));
}

#[test]
fn one_value_moves_right_and_none_not_at_all() {
    let mut h = harness();
    let id = h.mount(sized(10.0, 10.0).translate(px(5.0)));
    h.frame();
    assert_eq!(h.rect(id).origin(), Point::new(5.0, 0.0));
    h.ui_mut().set_style(id, |s| s.translate(Translate::NONE));
    h.frame();
    assert_eq!(h.rect(id).origin(), Point::ZERO);
    h.ui_mut()
        .set_style(id, |s| s.translate((px(1.0), px(2.0))));
    h.ui_mut().set_style(id, |s| s.translate(Keyword::Initial));
    h.frame();
    assert_eq!(h.rect(id).origin(), Point::ZERO);
}

#[test]
fn what_is_in_it_goes_along_and_what_is_beside_it_stays() {
    let mut h = harness();
    let id = h.mount(sized(20.0, 10.0).child(sized(5.0, 5.0)));
    let after = h.mount(sized(20.0, 10.0));
    h.frame();
    h.ui_mut()
        .set_style(id, |s| s.translate((px(30.0), px(4.0))));
    h.frame();
    let inner = only(&h, id);
    assert_eq!(h.rect(inner), Rect::new(30.0, 4.0, 35.0, 9.0));
    assert_eq!(h.rect(after), Rect::new(0.0, 10.0, 20.0, 20.0));
    // Pointers find it where it is seen, and what is in it.
    let hit = |x, y| h.ui().hit_test(h.window(), Point::new(x, y));
    assert_eq!(hit(32.0, 6.0), Some(inner));
    assert_eq!(hit(45.0, 6.0), Some(id));
    assert_ne!(hit(10.0, 5.0), Some(id));
    // It is over what comes after it, as if it were positioned.
    assert_eq!(hit(19.0, 12.0), Some(after));
    h.ui_mut()
        .set_style(id, |s| s.translate((px(0.0), px(4.0))));
    h.frame();
    let hit = h.ui().hit_test(h.window(), Point::new(10.0, 12.0));
    assert_eq!(hit, Some(id));
}

#[test]
fn moving_lays_out_and_records_nothing() {
    let mut h = harness();
    let id =
        h.mount(sized(20.0, 10.0).translate(px(0.0)).child("words"));
    h.frame();
    for right in [10.0, 90.0] {
        h.ui_mut().set_style(id, |s| s.translate(px(right)));
        h.frame();
        assert_eq!(did(&h).laid_out, []);
        assert_eq!(did(&h).recorded, []);
    }
    let damage = h.ui().damage(h.window());
    let (was, is) = (
        Rect::new(10.0, 0.0, 30.0, 10.0),
        Rect::new(90.0, 0.0, 110.0, 10.0),
    );
    for area in [was, is] {
        assert!(damage.rects().iter().any(|d| d.contains_rect(area)));
    }
    assert!(damage.rects().iter().all(|d| d.width() < 60.0));
}

#[test]
fn a_clip_cuts_off_what_moves_out_of_it() {
    let mut h = harness();
    let port = h.mount(
        sized(40.0, 20.0)
            .overflow(Overflow::Hidden)
            .child(sized(10.0, 10.0).translate(px(35.0))),
    );
    h.frame();
    let inner = only(&h, port);
    let hit = |x| h.ui().hit_test(h.window(), Point::new(x, 5.0));
    assert_eq!(hit(38.0), Some(inner));
    assert_ne!(hit(42.0), Some(inner));
}

#[test]
fn it_moves_to_its_end_from_where_it_is() {
    let mut h = harness();
    let id = h.mount(sized(40.0, 10.0).class(css::slides));
    h.frame();
    h.ui_mut().set_class(id, css::away, true);
    h.frame();
    h.wait(Duration::from_millis(50));
    // Half of its own width, on the way from none to a percentage.
    assert_eq!(h.rect(id), Rect::new(20.0, 10.0, 60.0, 20.0));
    assert_eq!(did(&h).laid_out, []);
    assert_eq!(did(&h).recorded, []);
    h.ui_mut().set_class(id, css::away, false);
    h.frame();
    h.settle();
    assert_eq!(h.rect(id), Rect::new(0.0, 0.0, 40.0, 10.0));
    let boxed = h.ui().style(id).expect("it is there");
    assert_eq!(boxed.translate, None);
}

#[test]
fn what_it_anchors_follows_it() {
    let mut h = harness();
    let way = Transition::new(Property::Translate, ms(100.0))
        .easing(Easing::LINEAR);
    let anchor = h.mount(
        sized(20.0, 10.0)
            .left(px(50.0))
            .top(px(20.0))
            .absolute()
            .transition([way])
            .anchor_name("a"),
    );
    let label = h.mount(
        sized(10.0, 6.0)
            .position(Position::Fixed)
            .position_anchor("a")
            .position_area(scenery_ui::style::Area::Bottom),
    );
    h.frame();
    assert_eq!(h.rect(label), Rect::new(55.0, 30.0, 65.0, 36.0));
    h.ui_mut().set_style(anchor, |s| s.translate(pct(-50.0)));
    h.frame();
    h.wait(Duration::from_millis(50));
    assert_eq!(h.rect(label).x0, 50.0);
    h.settle();
    assert_eq!(h.rect(label).x0, 45.0);
}

#[test]
fn what_is_moved_with_its_anchor_is_moved_once() {
    let mut h = harness();
    let around = h.mount(
        sized(100.0, 40.0)
            .child(sized(20.0, 10.0).anchor_name("a"))
            .child(
                sized(10.0, 6.0)
                    .absolute()
                    .position_anchor("a")
                    .position_area(scenery_ui::style::Area::Bottom),
            ),
    );
    h.ui_mut().set_style(around, |s| s.translate(px(30.0)));
    h.frame();
    let label = h.ui().children(around).nth(1).expect("the label");
    assert_eq!(h.rect(label), Rect::new(35.0, 10.0, 45.0, 16.0));
    h.ui_mut()
        .set_style(around, |s| s.position(Position::Relative));
    h.frame();
    assert_eq!(h.rect(label), Rect::new(35.0, 10.0, 45.0, 16.0));
}

#[test]
fn what_is_absolute_in_it_is_placed_against_it() {
    let mut h = harness();
    let last = |h: &Harness, id| {
        let inner = only(h, only(h, id));
        h.rect(inner)
    };
    let corner = sized(5.0, 5.0).absolute().right(px(0.0));
    // Its `left` does nothing, as it isn't positioned.
    let id = h.mount(
        sized(40.0, 20.0)
            .left(px(9.0))
            .class(css::slides)
            .child(div().child(corner)),
    );
    h.frame();
    assert_eq!(last(&h, id), Rect::new(195.0, 0.0, 200.0, 5.0));
    h.ui_mut()
        .set_style(id, |s| s.translate(px(10.0)).transition([]));
    h.frame();
    assert_eq!(last(&h, id), Rect::new(45.0, 0.0, 50.0, 5.0));
    h.ui_mut().set_style(id, |s| s.translate(Translate::NONE));
    h.frame();
    assert_eq!(last(&h, id), Rect::new(195.0, 0.0, 200.0, 5.0));
}
