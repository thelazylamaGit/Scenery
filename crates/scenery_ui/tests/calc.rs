//! `calc()`, `min()`, `max()` and `clamp()` through the public API:
//! where layout, variables and transitions take them.

use std::time::Duration;

use kurbo::{Rect, Size};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Calc, Dimension, Display, Easing, Property, Styled, Tailwind,
    Transition, clamp, em, max, min, ms, pct, px, var,
};
use scenery_ui::{Div, NodeBuilder, NodeId, ParentBuilder, div};

mod sheet {
    scenery_ui::css!(
        "
        .panel { --gap: 10px; --rest: calc(100% - var(--gap)); }
        .rest { width: var(--rest); height: calc(var(--gap) * 2); }
        .capped { width: min(100%, 50px); height: 1em; }
        .shadow {
            box-shadow: 0 calc(var(--gap) / 2) 1px red;
            background: radial-gradient(
                at right 10px top calc(50% - 1px),
                red calc(100% - 1px), blue);
            transition: width calc(var(--time, 1s) / 2),
                height calc(1s / 4);
            width: var(--missing, calc(1px + 2%));
        }
        "
    );
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

fn only(h: &Harness, id: NodeId) -> NodeId {
    h.ui().children(id).next().expect("it has a child")
}

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

/// How wide a box is that asks for `width` in one 200 pixels wide.
fn width(width: impl Into<Calc>) -> f64 {
    let mut h = harness();
    let id = h.mount(
        sized(200.0, 100.0)
            .child(div().height(px(1.0)).width(width.into())),
    );
    h.frame();
    h.rect(only(&h, id)).width()
}

#[test]
fn a_width_is_worked_out_from_what_it_is_in() {
    let all = pct(100.0);
    assert_eq!(width(all - px(20.0)), 180.0);
    assert_eq!(width((all - px(20.0)) / 3.0), 60.0);
    assert_eq!(width(all - em(1.0)), 186.0);
    assert_eq!(width(min(all, px(150.0))), 150.0);
    assert_eq!(width(max(pct(10.0), px(5.0))), 20.0);
    assert_eq!(width(clamp(px(10.0), pct(1.0), px(50.0))), 10.0);
    // As near as a width comes to what is less than nothing.
    assert_eq!(width(pct(10.0) - px(50.0)), 0.0);
    assert_eq!(width(px(10.0) - px(50.0)), 0.0);
}

#[test]
fn it_follows_what_it_is_in() {
    let mut h = harness();
    let id = h.mount(
        sized(200.0, 100.0)
            .relative()
            .child(
                sized(10.0, 10.0)
                    .absolute()
                    .left(pct(50.0) - px(5.0))
                    .top(pct(100.0) - px(10.0)),
            )
            .child(
                sized(10.0, 10.0).margin_left(pct(10.0) - px(30.0)),
            ),
    );
    h.frame();
    let children: Vec<_> = h.ui().children(id).collect();
    let rect = |h: &Harness, at: usize| h.rect(children[at]);
    assert_eq!(rect(&h, 0), Rect::new(95.0, 90.0, 105.0, 100.0));
    // A margin may be negative.
    assert_eq!(rect(&h, 1).x0, -10.0);
    h.ui_mut().set_style(id, |s| s.width(px(100.0)));
    h.frame();
    assert_eq!(rect(&h, 0).x0, 45.0);
    assert_eq!(rect(&h, 1).x0, -20.0);
}

#[test]
fn flex_items_share_by_it() {
    let mut h = harness();
    let id =
        h.mount(sized(200.0, 100.0).display(Display::Flex).children(
            [0, 1].map(|_| {
                div()
                    .height(px(5.0))
                    .flex_shrink(0.0)
                    .flex_basis(pct(50.0) - px(4.0))
            }),
        ));
    h.frame();
    let second = h.ui().children(id).nth(1).expect("two");
    assert_eq!(h.rect(second), Rect::new(96.0, 0.0, 192.0, 5.0));
}

#[test]
fn many_styles_keep_their_calculations_apart() {
    let mut h = harness();
    let id =
        h.mount(sized(200.0, 100.0).children((0..40).map(|at| {
            div()
                .height(px(1.0))
                .width(pct(50.0) + px(f64::from(at)))
                .max_width(pct(100.0) - px(f64::from(at)))
        })));
    h.frame();
    let children: Vec<_> = h.ui().children(id).collect();
    for (at, &child) in children.iter().enumerate() {
        assert_eq!(h.rect(child).width(), 100.0 + at as f64);
    }
    // Entries that are let go of are filled again.
    for &child in &children {
        h.ui_mut().set_style(child, |s| s.width(px(7.0)));
    }
    h.frame();
    for (at, &child) in children.iter().enumerate() {
        let wide = pct(25.0) + px(at as f64);
        h.ui_mut().set_style(child, |s| s.width(wide));
    }
    h.frame();
    for (at, &child) in children.iter().enumerate() {
        assert_eq!(h.rect(child).width(), 50.0 + at as f64);
    }
}

#[test]
fn a_stylesheet_calculates_with_variables() {
    let mut h = harness();
    let id = h.mount(
        sized(200.0, 100.0)
            .class(sheet::panel)
            .child(div().class(sheet::rest))
            .child(div().class(sheet::capped))
            .child(div().class(sheet::shadow).height(px(1.0))),
    );
    h.frame();
    let sizes = |h: &Harness| -> Vec<_> {
        let children = h.ui().children(id);
        children.map(|id| h.rect(id).size()).collect()
    };
    assert_eq!(
        sizes(&h),
        [(190.0, 20.0), (50.0, 14.0), (5.0, 1.0)].map(Size::from)
    );
    h.ui_mut()
        .set_style(id, |s| s.set_var(var("gap"), px(30.0)));
    h.frame();
    assert_eq!(sizes(&h)[0], Size::new(170.0, 60.0));
    let shaded = h.ui().children(id).nth(2).expect("three");
    let style = h.ui().style(shaded).expect("a live node");
    let shadow = &style.box_shadow.as_ref().expect("one")[0];
    assert_eq!(shadow.y, 15.0);
    let times: Vec<_> = style
        .transition
        .iter()
        .flat_map(|all| all.iter().map(|t| t.duration))
        .collect();
    assert_eq!(times, [0.5, 0.25]);
}

#[test]
fn a_calculation_that_makes_no_sense_is_unset() {
    let mut h = harness();
    let id = h.mount(
        sized(200.0, 100.0).set_var(var("n"), 2.0).children([
            div().height(px(1.0)).width(var("n") + px(1.0)),
            div().height(px(1.0)).width(var("none") * 2.0),
            div().height(px(1.0)).width(var("n") * px(4.0)),
        ]),
    );
    h.frame();
    let widths: Vec<_> =
        h.ui().children(id).map(|id| h.rect(id).width()).collect();
    assert_eq!(widths, [200.0, 200.0, 8.0]);
}

#[test]
fn pixels_and_a_percentage_have_a_way_between() {
    let mut h = harness();
    let id = h.mount(
        sized(200.0, 100.0).child(
            sized(20.0, 10.0)
                .transition([Transition::new(
                    Property::Width,
                    ms(100.0),
                )
                .easing(Easing::LINEAR)])
                .hover(|s| s.width(pct(100.0))),
        ),
    );
    h.frame();
    let child = only(&h, id);
    h.move_to((5.0, 5.0));
    h.frame();
    h.wait(Duration::from_millis(50));
    assert!((h.rect(child).width() - 110.0).abs() < 1.0);
    // What it is in counts all the way.
    h.ui_mut().set_style(id, |s| s.width(px(100.0)));
    h.frame();
    assert!((h.rect(child).width() - 60.0).abs() < 1.0);
    h.wait(Duration::from_millis(100));
    assert_eq!(h.rect(child).width(), 100.0);
    let style = h.ui().style(child).expect("a live node");
    assert_eq!(style.width, Dimension::Percent(1.0));
}
