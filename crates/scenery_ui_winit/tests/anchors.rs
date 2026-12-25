//! The anchors example, used without a window.

use std::time::Duration;

use kurbo::{Rect, Size};
use scenery_ui::NodeId;
use scenery_ui::harness::Harness;

#[path = "../examples/anchors/app.rs"]
mod app;

struct App {
    h: Harness,
    app: NodeId,
}

impl App {
    fn new(width: f64) -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(width, 560.0));
        let root = h.root();
        let app =
            h.ui_mut().mount_view(root, app::anchors_app).unwrap();
        h.settle();
        Self { h, app }
    }

    /// The text that reads `label`.
    fn text(&self, label: &str) -> NodeId {
        let ui = self.h.ui();
        ui.descendants(self.app)
            .find(|&id| ui.text(id) == Some(label))
            .unwrap_or_else(|| panic!("nothing says {label}"))
    }

    /// Where the box that `label` is in is.
    fn around(&self, label: &str) -> Rect {
        let parent = self.h.ui().parent(self.text(label)).unwrap();
        self.h.rect(parent)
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

    fn open(&self) -> Vec<Rect> {
        self.h
            .ui()
            .top_layer(self.h.window())
            .map(|id| self.h.rect(id))
            .collect()
    }
}

#[test]
fn the_highlight_slides_to_the_chosen_tab() {
    let mut app = App::new(840.0);
    let tabs = app.h.ui().children(app.app).nth(1).unwrap();
    let highlight = app.h.ui().children(tabs).next().unwrap();
    let (from, to) = (app.around("Layout"), app.around("Motion"));
    assert_eq!(app.h.rect(highlight), from);
    let id = app.text("Motion");
    app.h.click(id);
    app.h.frame();
    app.h.wait(Duration::from_millis(80));
    let between = app.h.rect(highlight);
    assert!(from.x0 < between.x0 && between.x0 < to.x0);
    app.h.settle();
    assert_eq!(app.h.rect(highlight), to);
}

#[test]
fn a_tooltip_shows_on_its_side_even_if_disabled() {
    let mut app = App::new(840.0);
    for (label, above) in
        [("Top", true), ("Bottom", false), ("Disabled", true)]
    {
        app.point_at(label);
        let of = app.around(label);
        let [tip] = app.open()[..] else {
            panic!("one tooltip is open");
        };
        // The first would be over the window's edge if it were.
        let centred = (tip.center().x - of.center().x).abs() < 1.0;
        assert_eq!(centred, label != "Top", "{label}");
        assert!(tip.x0 >= 0.0);
        assert_eq!(tip.y1 < of.y0, above, "{label}");
    }
}

#[test]
fn submenus_open_as_they_are_pointed_at() {
    let mut app = App::new(840.0);
    app.click("Insert");
    app.point_at("Shape");
    app.point_at("Polygon");
    let [insert, shape, polygon] = app.open()[..] else {
        panic!("three menus are open");
    };
    assert!(insert.x1 <= shape.x0 && shape.x1 <= polygon.x0);
    app.point_at("Camera");
    assert_eq!(app.open(), [insert]);
}

#[test]
fn a_submenu_without_room_opens_on_the_other_side() {
    let mut app = App::new(560.0);
    app.click("Insert");
    app.point_at("Shape");
    let [insert, shape] = app.open()[..] else {
        panic!("two menus are open");
    };
    assert!(shape.x1 <= insert.x0);
}

#[test]
fn a_list_is_as_wide_as_its_button_and_closes_as_one_is_chosen() {
    let mut app = App::new(900.0);
    let button = app.around("24 frames a second, as in films");
    app.click("24 frames a second, as in films");
    let [list] = app.open()[..] else {
        panic!("the list is open");
    };
    assert_eq!((list.x0, list.x1), (button.x0, button.x1));
    app.click("30 frames a second");
    assert_eq!(app.open(), []);
}

#[test]
fn the_label_keeps_to_a_side_with_room() {
    let mut app = App::new(840.0);
    let label = app
        .h
        .ui()
        .parent(app.text("Press or drag anywhere here"))
        .unwrap();
    let pad = app.h.ui().parent(label).unwrap();
    let pad = app.h.rect(pad);
    let middle = pad.center();
    let mut press = |x: f64, y: f64| {
        app.h.move_to((x, y));
        app.h.press();
        app.h.release();
        app.h.settle();
        app.h.rect(label)
    };
    assert!(press(middle.x, middle.y).y1 < middle.y, "above");
    assert!(press(middle.x, pad.y0 + 5.0).y0 > pad.y0, "below");
    let y = pad.y1 - 5.0;
    assert!(press(pad.x0 + 5.0, y).y1 < y, "above, or beside");
}
