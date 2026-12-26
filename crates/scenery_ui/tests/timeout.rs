//! Doing something after a while.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::harness::Harness;

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn they_run_in_order_of_time_and_can_be_cleared() {
    let mut h = Harness::new();
    h.frame();
    let ran = Rc::new(RefCell::new(Vec::new()));
    let mut set = |after, name| {
        let ran = ran.clone();
        h.ui_mut().set_timeout(ms(after), move |_| {
            ran.borrow_mut().push(name);
        })
    };
    set(30, "last");
    set(10, "first");
    let cleared = set(20, "cleared");
    h.frame();
    h.ui_mut().clear_timeout(cleared);
    assert_eq!(h.ui().next_frame(), Some(h.now() + ms(10)));
    h.wait(ms(9));
    assert!(ran.borrow().is_empty());
    h.wait(ms(30));
    assert_eq!(*ran.borrow(), ["first", "last"]);
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn the_time_a_window_slept_before_does_not_count() {
    let mut h = Harness::new();
    h.frame();
    let ran = Rc::new(RefCell::new(0));
    let count = ran.clone();
    h.ui_mut().set_timeout(ms(100), move |_| {
        *count.borrow_mut() += 1;
    });
    // The next frame is the first in a long while.
    h.wait(ms(5_000));
    assert_eq!(*ran.borrow(), 0);
    h.wait(ms(100));
    assert_eq!(*ran.borrow(), 1);
}

#[test]
fn one_that_sets_another_does_not_keep_the_frame_going() {
    fn again(ui: &mut scenery_ui::Ui, ran: Rc<RefCell<u32>>) {
        ui.set_timeout(Duration::ZERO, move |ui| {
            *ran.borrow_mut() += 1;
            again(ui, ran);
        });
    }
    let mut h = Harness::new();
    let ran = Rc::new(RefCell::new(0));
    again(h.ui_mut(), ran.clone());
    h.frame();
    assert_eq!(*ran.borrow(), 1);
    h.frame();
    assert_eq!(*ran.borrow(), 2);
}
