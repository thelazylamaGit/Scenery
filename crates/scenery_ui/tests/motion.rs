//! What moves on its own, looked into as it runs: at stepped times, with
//! no window.

#[path = "support/pixels.rs"]
mod pixels;

use std::slice;
use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_ui::devtools::{FrameCost, MotionKind, Moves};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Overflow, ScrollbarWidth, Styled, px};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::{NodeId, div};

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A list 100 pixels tall of 1,000 pixels of rows, the mouse on it.
fn list(h: &mut Harness) -> NodeId {
    let list = h.mount(
        div()
            .width(px(100.0))
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .child(div().height(px(1000.0))),
    );
    h.frame();
    h.move_to((50.0, 50.0));
    list
}

#[test]
fn motions_slow_down_and_hold_where_they_are() {
    let offset = |h: &Harness, id| {
        h.ui().scroll_offset(id).expect("it scrolls").y
    };
    let run = |rate: f64, frames: u64| {
        let mut h = Harness::new();
        let list = list(&mut h);
        h.ui_mut().set_motion_rate(rate);
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        h.wait(ms(40 * frames));
        (offset(&h, list), h, list)
    };
    let (whole, ..) = run(1.0, 1);
    let (half, mut h, list) = run(0.5, 2);
    assert!(whole > 0.0);
    assert_eq!(half, whole);

    // Held, it stays, and the window can sleep.
    h.ui_mut().set_motion_rate(0.0);
    h.wait(ms(1000));
    assert_eq!(offset(&h, list), whole);
    assert_eq!(h.ui().next_frame(), None);

    // Let go on, it does, to its end.
    h.ui_mut().set_motion_rate(1.0);
    assert_eq!(h.ui().next_frame(), Some(h.now()));
    h.settle();
    assert!(offset(&h, list) > whole);
}

#[test]
fn a_running_motion_says_what_it_moves_and_where_it_is() {
    let mut h = Harness::new();
    let list = list(&mut h);
    assert_eq!(h.ui().motions().count(), 0);
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    let of = |h: &Harness| h.ui().motion(list, Moves::ScrollY);

    // Made by the notch, it starts with the next frame.
    let made = of(&h).expect("it glides");
    assert_eq!(made.kind, MotionKind::Glide);
    assert_eq!((made.start, made.end), (None, None));
    assert_eq!((made.from, made.value), (0.0, 0.0));
    h.wait(ms(10));
    let start = h.now();
    assert_eq!(of(&h).expect("it glides").start, Some(start));

    h.wait(ms(100));
    let glide = of(&h).expect("it glides");
    assert!(0.0 < glide.value && glide.value < glide.to);
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    assert_eq!(offset.y, glide.value);
    assert_eq!(
        h.ui().motions().collect::<Vec<_>>(),
        slice::from_ref(&glide)
    );

    let end = glide.end.expect("it has started");
    h.wait(end - h.now());
    assert_eq!(of(&h), None);
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    assert_eq!(offset.y, glide.to);
}

#[test]
fn a_frame_says_which_nodes_it_did_again() {
    let mut h = Harness::new();
    let list = list(&mut h);
    let cell =
        h.mount(div().child(div().width(px(10.0)).height(px(10.0))));
    h.frame();
    h.frame();
    let nothing = FrameCost::default();
    assert_eq!(h.ui().frame_cost(), &nothing, "nothing changed");

    // What scrolls moves as one: none of it is done again.
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.frame();
    h.wait(ms(100));
    assert!(h.ui().motion(list, Moves::ScrollY).is_some());
    assert_eq!(h.ui().frame_cost(), &nothing, "it only scrolled");
    h.settle();

    // A colour is styled and drawn, a width also laid out.
    let inner = h.ui().children(cell).next().expect("it has one");
    h.ui_mut().set_style(inner, |s| s.background(Color::BLACK));
    h.frame();
    let cost = h.ui().frame_cost();
    assert_eq!(cost.restyled, [inner]);
    assert_eq!(cost.recorded, [inner]);
    assert_eq!(cost.laid_out, []);
    h.ui_mut().set_style(inner, |s| s.width(px(20.0)));
    h.frame();
    let cost = h.ui().frame_cost();
    assert_eq!(cost.restyled, [inner]);
    assert_eq!(cost.recorded, [inner]);
    assert!(cost.laid_out.contains(&inner));
}

#[test]
fn a_strip_shows_a_motion_going_on() {
    let mut h = Harness::new();
    h.resize(Size::new(100.0, 100.0));
    let list = h.mount(
        div()
            .width(px(100.0))
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .scrollbar_width(ScrollbarWidth::None)
            .child(div().height(px(100.0)).background(Color::BLACK))
            .child(div().height(px(900.0))),
    );
    h.frame();
    h.move_to((50.0, 50.0));
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.frame();
    let strip = pixels::strip(&mut h, 4, ms(80));
    assert_eq!((strip.width, strip.height), (400, 100));
    // How much of the black is left in each frame.
    let left = [0, 1, 2, 3].map(|frame| {
        (0..100)
            .filter(|&y| strip.at(frame * 100 + 50, y)[0] == 0)
            .count()
    });
    assert_eq!(left[0], 100);
    assert!(left.is_sorted_by(|a, b| a > b), "{left:?}");
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    // It scrolls in whole pixels.
    assert_eq!(left[3], 100 - offset.y.round() as usize);
}
