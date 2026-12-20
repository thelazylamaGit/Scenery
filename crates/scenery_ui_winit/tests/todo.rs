//! The to-do example, used without a window.

use kurbo::Size;
use scenery_ui::harness::Harness;
use scenery_ui::style::CursorIcon;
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

    fn rows(&self) -> impl Iterator<Item = NodeId> {
        let list = self.ui().children(self.app).nth(1).unwrap();
        self.ui().children(list)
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
    todo.click("Add", 0);
    todo.click("Add", 0);
    let added = ["Return the library books", "Plan Saturday's walk"];
    assert_eq!(todo.titles(), [OPEN, TYPE, added[0], added[1]]);
    // One added by a click is like any other.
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
    assert_eq!(todo.ui().cursor(window), Some(CursorIcon::Pointer));
    todo.harness.move_to((5.0, 5.0));
    assert_eq!(todo.ui().cursor(window), Some(CursorIcon::Default));

    // To the second, "Add".
    for _ in 0..2 {
        todo.harness.key(Key::Named(NamedKey::Tab));
    }
    todo.harness.key(Key::Named(NamedKey::Enter));
    todo.harness.frame();
    assert_eq!(todo.titles().len(), 4);
    assert!(!todo.ui().needs_frame());
}
