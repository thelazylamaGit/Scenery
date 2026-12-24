//! The messages example, used without a window.

use kurbo::{Rect, Size, Vec2};
use scenery_ui::NodeId;
use scenery_ui::harness::Harness;

#[path = "../examples/messages/app.rs"]
mod app;

struct Messages {
    h: Harness,
    app: NodeId,
}

impl Messages {
    fn new() -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(520.0, 640.0));
        let root = h.root();
        let app = h
            .ui_mut()
            .mount_view(root, || app::messages(app::COUNT))
            .unwrap();
        h.frame();
        Self { h, app }
    }

    fn child(&self, of: NodeId, at: usize) -> NodeId {
        self.h.ui().children(of).nth(at).expect("a child there")
    }

    fn list(&self) -> NodeId {
        self.child(self.app, 1)
    }

    /// The messages in view, and where they are.
    fn seen(&self) -> Vec<(usize, NodeId, Rect)> {
        let ui = self.h.ui();
        let port = self.h.rect(self.list());
        let rows = ui.children(self.list()).filter_map(|row| {
            let top = ui.children(row).next()?;
            let number = ui.text(ui.children(top).next()?)?;
            let rect = self.h.rect(row);
            let shows = rect.y1 > port.y0 && rect.y0 < port.y1;
            let id = number.strip_prefix('#')?.parse().ok()?;
            shows.then_some((id, row, rect))
        });
        rows.collect()
    }

    /// Presses the button in `row`'s top that is `at`.
    fn press(&mut self, row: NodeId, at: usize) {
        let top = self.child(row, 0);
        let button = self.child(top, at);
        self.h.click(button);
        self.h.frame();
    }

    /// Presses a button below the list.
    fn press_below(&mut self, at: usize) {
        let bar = self.child(self.app, 2);
        let button = self.child(bar, at);
        self.h.click(button);
        self.h.frame();
    }

    fn status(&self) -> &str {
        let bar = self.child(self.app, 2);
        self.h.ui().text(self.child(bar, 0)).unwrap()
    }
}

#[test]
fn they_scroll_from_end_to_end() {
    let mut m = Messages::new();
    assert_eq!(m.status(), "50000 messages");
    assert_eq!(m.seen()[0].0, 0);
    // Only "Last", until it is scrolled.
    m.press_below(1);
    assert_eq!(m.seen().last().unwrap().0, 49_999);
    m.press_below(1);
    assert_eq!(m.seen()[0].0, 0);
    let bar = m.child(m.app, 2);
    assert_eq!(m.h.ui().children(bar).count(), 2);
}

#[test]
fn a_star_is_still_there_when_its_row_comes_back() {
    let mut m = Messages::new();
    let starred = |m: &Messages| {
        let row = m.seen()[1].1;
        let colour = m.h.ui().style(row).unwrap().border_color;
        colour == m.h.ui().style(m.seen()[0].1).unwrap().border_color
    };
    // The first is starred, and the second isn't.
    assert!(!starred(&m));
    let row = m.seen()[1].1;
    m.press(row, 1);
    assert!(starred(&m));
    m.press_below(1);
    assert!(!m.h.ui().contains(row));
    m.press_below(1);
    assert!(starred(&m));
}

#[test]
fn adding_and_deleting_leave_the_rest_in_place() {
    let mut m = Messages::new();
    let list = m.list();
    m.h.ui_mut().scroll_to(list, Vec2::new(0.0, 300_000.0));
    m.h.frame();
    let before = m.seen();
    let bar = m.child(m.app, 0);
    let add = m.child(bar, 1);
    m.h.click(add);
    m.h.frame();
    assert_eq!(m.seen(), before);
    assert_eq!(m.status(), "50001 messages");
    // The second one gone, the first is where it was.
    m.press(before[1].1, 2);
    let after = m.seen();
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1].0, before[2].0);
    assert_eq!(after[1].2.y0, before[1].2.y0);
}

#[test]
fn a_filter_leaves_what_has_its_words() {
    let mut m = Messages::new();
    let bar = m.child(m.app, 0);
    let field = m.child(bar, 0);
    m.h.click(field);
    m.h.type_text("monday");
    m.h.frame();
    let status = m.status().to_owned();
    let left: usize =
        status.split(' ').next().unwrap().parse().unwrap();
    assert!((1_000..40_000).contains(&left), "{left}");
    let seen = m.seen();
    assert!(seen.len() > 3);
    for (_, row, _) in seen {
        let words = m.h.ui().text(m.child(row, 1)).unwrap();
        assert!(words.contains("Monday"), "{words}");
    }
}
