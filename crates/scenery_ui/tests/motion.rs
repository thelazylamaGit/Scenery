//! What moves on its own, looked into as it runs: at stepped times, with
//! no window.

use std::time::Duration;

use scenery_ui::harness::Harness;
use scenery_ui::style::{Overflow, Styled, px};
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
