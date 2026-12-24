//! The to-do example, used without a window.

use std::time::Duration;

use kurbo::Size;
use scenery_ui::harness::Harness;
use scenery_ui::style::CursorIcon;
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{NodeId, Ui};

#[path = "../examples/todo/app.rs"]
mod app;

struct Todo {
    harness: Harness,
    app: NodeId,
}

impl Todo {
    fn new() -> Self {
        let mut harness = Harness::new();
        harness.resize(Size::new(420.0, 560.0));
        let root = harness.root();
        let app =
            harness.ui_mut().mount_view(root, app::todo_app).unwrap();
        harness.frame();
        Self { harness, app }
    }

    fn ui(&self) -> &Ui {
        self.harness.ui()
    }

    fn list(&self) -> NodeId {
        self.ui().children(self.app).nth(2).unwrap()
    }

    /// The field new items are typed in.
    fn field(&self) -> NodeId {
        let bar = self.ui().children(self.app).nth(1).unwrap();
        self.ui().children(bar).next().unwrap()
    }

    /// Types `title` in the field, in place of what is there.
    fn type_in(&mut self, title: &str) {
        let field = self.field();
        self.harness.count_presses(3);
        self.harness.click(field);
        self.harness.count_presses(1);
        self.harness.type_text(title);
        self.harness.frame();
    }

    fn rows(&self) -> impl Iterator<Item = NodeId> {
        self.ui().children(self.list())
    }

    /// The rows' titles, in order.
    fn titles(&self) -> Vec<&str> {
        self.rows()
            .filter_map(|row| {
                let title = self.ui().children(row).nth(1)?;
                self.ui().text(title)
            })
            .collect()
    }

    /// The nodes whose text is `label`, in order.
    fn labelled(&self, label: &str) -> Vec<NodeId> {
        let ui = self.ui();
        ui.descendants(self.app)
            .filter(|&id| ui.text(id) == Some(label))
            .collect()
    }

    /// Ticks the `nth` row, or takes its tick away.
    #[track_caller]
    fn tick(&mut self, nth: usize) {
        let row = self.rows().nth(nth).unwrap();
        let tick = self.ui().children(row).next().unwrap();
        self.harness.click(tick);
        self.harness.frame();
    }

    /// Clicks the `nth` node whose text is `label`.
    #[track_caller]
    fn click(&mut self, label: &str, nth: usize) {
        let id = self.labelled(label)[nth];
        self.harness.click(id);
        self.harness.frame();
    }
}

const OPEN: &str = "Open a window on scenery_ui";
const TICK: &str = "Tick, delete and filter items";
const TYPE: &str = "Type new ones";

#[test]
fn items_are_ticked_and_filtered() {
    let mut todo = Todo::new();
    assert_eq!(todo.titles(), [OPEN, TICK, TYPE]);
    assert_eq!(todo.labelled("2 items left").len(), 1);

    todo.click("Active", 0);
    assert_eq!(todo.titles(), [TICK, TYPE]);
    // Ticked, it isn't active: its row goes.
    todo.tick(0);
    assert_eq!(todo.titles(), [TYPE]);
    assert_eq!(todo.labelled("1 item left").len(), 1);
    todo.tick(0);
    assert_eq!(todo.titles(), [""; 0]);
    assert_eq!(todo.labelled("Nothing here").len(), 1);

    todo.click("Done", 0);
    assert_eq!(todo.titles(), [OPEN, TICK, TYPE]);
    assert!(todo.labelled("Nothing here").is_empty());
}

#[test]
fn items_are_added_deleted_and_cleared() {
    let mut todo = Todo::new();
    todo.click("Delete", 1);
    assert_eq!(todo.titles(), [OPEN, TYPE]);
    let added = ["Return the library books", "Plan Saturday's walk"];
    todo.type_in(added[0]);
    todo.click("Add", 0);
    todo.type_in(added[1]);
    todo.harness.key(Key::Named(NamedKey::Enter));
    todo.harness.frame();
    assert_eq!(todo.titles(), [OPEN, TYPE, added[0], added[1]]);
    // The field is ready for the next, which has to say something.
    assert_eq!(todo.ui().value(todo.field()).unwrap(), "");
    todo.type_in("  ");
    todo.harness.key(Key::Named(NamedKey::Enter));
    todo.click("Add", 0);
    assert_eq!(todo.titles().len(), 4);
    // One added is like any other.
    todo.tick(2);
    todo.click("Clear done", 0);
    assert_eq!(todo.titles(), [TYPE, added[1]]);
    assert!(todo.labelled("Clear done").is_empty());
}

#[test]
fn buttons_show_a_hand_and_answer_the_keyboard() {
    let mut todo = Todo::new();
    let window = todo.harness.window();
    let add = todo.labelled("Add")[0];
    let at = todo.harness.rect(add).center();
    todo.harness.move_to(at);
    assert_eq!(
        todo.harness.ui_mut().cursor(window),
        Some(CursorIcon::Pointer)
    );
    todo.harness.move_to((5.0, 5.0));
    assert_eq!(
        todo.harness.ui_mut().cursor(window),
        Some(CursorIcon::Default)
    );

    // The arrow in a row beside its title, and the I-beam over it.
    let title = todo.harness.rect(todo.labelled(TYPE)[0]);
    let y = title.center().y;
    for (x, icon) in [
        (title.x0 + 3.0, CursorIcon::Text),
        (title.x1 - 3.0, CursorIcon::Default),
    ] {
        todo.harness.move_to((x, y));
        assert_eq!(todo.harness.ui_mut().cursor(window), Some(icon));
    }

    // From the field, past "Light", to "Add".
    for _ in 0..2 {
        todo.harness.key(Key::Named(NamedKey::Tab));
    }
    todo.harness.type_text("Call home");
    todo.harness.key(Key::Named(NamedKey::Tab));
    todo.harness.key(Key::Named(NamedKey::Enter));
    todo.harness.frame();
    assert_eq!(todo.titles().last(), Some(&"Call home"));
    todo.harness.settle();
    assert!(todo.ui().next_frame().is_none());
}

#[test]
fn hovering_fades_unless_less_motion_is_asked_for() {
    let mut todo = Todo::new();
    let row = todo.rows().next().unwrap();
    let delete = todo.ui().children(row).last().unwrap();
    let tab = todo.ui().parent(todo.labelled("Done")[0]).unwrap();
    let on = todo.harness.rect(row).center();
    let opacity =
        |todo: &Todo| todo.ui().style(delete).unwrap().opacity;
    let background = |todo: &Todo, id| {
        todo.ui().style(id).unwrap().background_color
    };
    let rest = background(&todo, row);

    todo.harness.move_to(on);
    todo.harness.frame();
    assert_eq!((opacity(&todo), background(&todo, row)), (0.0, rest));
    todo.harness.wait(Duration::from_millis(60));
    let half = background(&todo, row);
    assert!(0.0 < opacity(&todo) && opacity(&todo) < 1.0);
    todo.harness.settle();
    assert_eq!(opacity(&todo), 1.0);
    let hovered = background(&todo, row);
    assert!(rest != half && half != hovered);

    // From no background to one, too.
    assert_eq!(background(&todo, tab), None);
    todo.harness.move_to(todo.harness.rect(tab).center());
    todo.harness.frame();
    todo.harness.wait(Duration::from_millis(60));
    let alpha = background(&todo, tab).unwrap().components[3];
    assert!(0.0 < alpha && alpha < 1.0, "{alpha}");
    todo.harness.settle();

    todo.harness.ui_mut().set_reduced_motion(true);
    todo.harness.move_to(on);
    todo.harness.frame();
    assert_eq!(opacity(&todo), 1.0);
    assert_eq!(background(&todo, row), hovered);
    assert!(todo.ui().next_frame().is_none());
}

#[test]
fn a_list_longer_than_its_window_scrolls() {
    let mut todo = Todo::new();
    for _ in 0..20 {
        todo.type_in("Another");
        todo.harness.key(Key::Named(NamedKey::Enter));
    }
    todo.harness.frame();
    let list = todo.list();
    let offset = |todo: &Todo| todo.ui().scroll_offset(list).unwrap();
    let last = todo.rows().last().unwrap();
    let port = todo.harness.rect(list);
    assert!(todo.harness.rect(last).y0 > port.y1, "out of view");

    // The wheel over the list takes it as far as it goes.
    todo.harness.move_to(port.center());
    for _ in 0..40 {
        todo.harness.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    }
    todo.harness.settle();
    assert!(offset(&todo).y > 0.0);
    let shown = todo.harness.rect(last);
    assert!(shown.y1 <= port.y1 && shown.y0 >= port.y0, "{shown:?}");

    // And back to the top from the keyboard, from a row pressed.
    let title = todo.ui().children(last).nth(1).unwrap();
    todo.harness.click(title);
    todo.harness.key(Key::Named(NamedKey::Home));
    todo.harness.settle();
    assert_eq!(offset(&todo).y, 0.0);
}

#[test]
fn the_theme_changes_all_at_once() {
    let mut todo = Todo::new();
    let row = todo.rows().next().unwrap();
    let background = |todo: &Todo, id| {
        todo.ui().style(id).unwrap().background_color.unwrap()
    };
    let dark = [todo.app, row].map(|id| background(&todo, id));
    let switch = todo.labelled("Light")[0];
    todo.harness.click(switch);
    todo.harness.frame();
    let light = [todo.app, row].map(|id| background(&todo, id));
    assert!(dark[0] != light[0] && dark[1] != light[1]);
    todo.harness.settle();
    let rest = [todo.app, row].map(|id| background(&todo, id));
    assert_eq!(light, rest);
}
