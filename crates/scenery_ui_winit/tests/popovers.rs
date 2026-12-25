//! The popovers example, used without a window.

use std::time::Duration;

use kurbo::{Rect, Size};
use scenery_ui::harness::Harness;
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{NodeId, Ui};

#[path = "../examples/popovers/app.rs"]
mod app;

struct App {
    h: Harness,
    app: NodeId,
}

impl App {
    fn new() -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(760.0, 520.0));
        let root = h.root();
        let app =
            h.ui_mut().mount_view(root, app::popovers_app).unwrap();
        h.frame();
        Self { h, app }
    }

    fn ui(&self) -> &Ui {
        self.h.ui()
    }

    /// What is said below the bar.
    fn said(&self) -> &str {
        let last = self.ui().children(self.app).last().unwrap();
        self.ui().text(last).unwrap()
    }

    /// The text that reads `label`, as it was last made.
    fn text(&self, label: &str) -> NodeId {
        let ui = self.ui();
        ui.descendants(self.app)
            .find(|&id| ui.text(id) == Some(label))
            .unwrap_or_else(|| panic!("nothing says {label}"))
    }

    fn click(&mut self, label: &str) {
        let id = self.text(label);
        self.h.click(id);
        self.h.settle();
    }

    /// Rests the mouse on `label` until what that shows is there.
    fn point_at(&mut self, label: &str) {
        let at = self.h.rect(self.text(label)).center();
        self.h.move_to(at);
        self.h.settle();
    }

    fn escape(&mut self) {
        self.h.key(Key::Named(NamedKey::Escape));
        self.h.settle();
    }

    /// Where what is open is, the last opened last.
    fn open(&self) -> Vec<Rect> {
        self.ui()
            .top_layer(self.h.window())
            .map(|id| self.h.rect(id))
            .collect()
    }
}

#[test]
fn the_second_menu_opens_when_pointed_at_and_stays_once_clicked() {
    let mut app = App::new();
    app.click("File");
    let menu = app.open();
    app.point_at("Open recent  ›");
    assert_eq!(app.open().len(), 2);
    app.point_at("Save");
    assert_eq!(app.open(), menu);
    app.click("Open recent  ›");
    app.point_at("Save");
    assert_eq!(app.open().len(), 2);
}

#[test]
fn a_menu_and_the_one_in_it_open_and_close_together() {
    let mut app = App::new();
    app.click("File");
    app.click("Open recent  ›");
    let [file, recent] = app.open()[..] else {
        panic!("two are open");
    };
    let bar = app.ui().children(app.app).nth(1).unwrap();
    assert!(file.y1 > app.h.rect(bar).y1, "past what clips it");
    assert!(recent.x0 >= file.x1 && recent.y0 < file.y1);
    app.escape();
    assert_eq!(app.open(), [file]);
    app.click("Open recent  ›");
    app.click("titles.scenery");
    assert_eq!(app.open(), []);
    assert_eq!(app.said(), "Chose “titles.scenery”");
}

#[test]
fn a_menu_opens_beside_a_toast_and_a_hint() {
    let mut app = App::new();
    app.click("Show toast");
    app.click("File");
    assert_eq!(app.open().len(), 2);
    let hint = app.h.rect(app.text("Hover me")).center();
    app.h.move_to(hint);
    app.h.settle();
    assert_eq!(app.open().len(), 3);
    app.h.move_to((400.0, 400.0));
    app.h.settle();
    assert_eq!(app.open().len(), 2);
    app.escape();
    app.click("Hide toast");
    assert_eq!(app.open(), []);
    app.click("Show toast");
    app.click("Dismiss");
    assert_eq!(app.open(), []);
}

#[test]
fn dialogs_answer_and_can_refuse_to_close() {
    let mut app = App::new();
    let window = Rect::new(0.0, 0.0, 760.0, 520.0);
    app.click("Delete…");
    let [dialog] = app.open()[..] else {
        panic!("one is open");
    };
    assert!((dialog.center() - window.center()).hypot() <= 1.0);
    app.click("File");
    assert_eq!(app.open(), [dialog], "it is behind the dialog");
    app.escape();
    assert_eq!(app.open(), [dialog]);
    app.escape();
    assert_eq!(app.open(), []);
    app.click("Delete…");
    app.click("Delete");
    assert_eq!(app.said(), "Deleted the project");

    app.click("Share…");
    app.h.move_to((5.0, 5.0));
    app.h.press();
    app.h.release();
    app.h.settle();
    assert_eq!(app.open(), []);
    assert_eq!(app.said(), "Closed the share dialog");
}

#[test]
fn what_closes_is_there_until_it_has_faded() {
    let mut app = App::new();
    app.click("File");
    app.h.key(Key::Named(NamedKey::Escape));
    app.h.frame();
    app.h.wait(Duration::from_millis(80));
    assert_eq!(app.open().len(), 1);
    app.h.wait(Duration::from_millis(80));
    assert_eq!(app.open(), []);
}

#[test]
fn what_closes_keeps_its_layout_as_it_fades() {
    let mut app = App::new();
    app.click("Show toast");
    let places = |app: &App| {
        ["Exported titles.mp4", "Dismiss"]
            .map(|label| app.h.rect(app.text(label)))
    };
    let shown = places(&app);
    let dismiss = app.text("Dismiss");
    app.h.click(dismiss);
    app.h.frame();
    app.h.wait(Duration::from_millis(80));
    assert_eq!(app.open().len(), 1, "still fading");
    assert_eq!(places(&app), shown);
}
