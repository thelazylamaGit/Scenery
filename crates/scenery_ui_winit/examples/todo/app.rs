//! The list's state and nodes, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::Class;
use scenery_ui::{
    ArcRwSignal, Content, Div, IntoNode, Memo, Role, RwSignal, div,
    each, show, text,
};

mod styles {
    scenery_ui::include_css!("todo.css");
}

/// What "Add" adds, one after another, until there is text input.
const IDEAS: [&str; 5] = [
    "Water the plants",
    "Reply to the landlord",
    "Book the train",
    "Return the library books",
    "Plan Saturday's walk",
];

#[derive(Clone)]
struct Todo {
    id: usize,
    title: &'static str,
    /// Made by a click and kept with the list, so it belongs to no row.
    done: ArcRwSignal<bool>,
}

impl Todo {
    fn new(id: usize, title: &'static str, done: bool) -> Self {
        let done = ArcRwSignal::new(done);
        Self { id, title, done }
    }
}

/// Which items are shown.
#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Active,
    Done,
}

impl Filter {
    fn shows(self, todo: &Todo) -> bool {
        match self {
            Self::All => true,
            Self::Active => !todo.done.get(),
            Self::Done => todo.done.get(),
        }
    }
}

/// The whole window.
pub fn todo_app() -> impl IntoNode {
    let todos = RwSignal::new(vec![
        Todo::new(0, "Open a window on scenery_ui", true),
        Todo::new(1, "Tick, delete and filter items", false),
        Todo::new(2, "Type new ones", false),
    ]);
    let filter = RwSignal::new(Filter::All);
    let light = RwSignal::new(false);

    let left = Memo::new(move |_| {
        todos.with(|all| all.iter().filter(|t| !t.done.get()).count())
    });
    let any_done = Memo::new(move |_| {
        todos.with(|all| all.iter().any(|t| t.done.get()))
    });
    let shown = move || {
        let filter = filter.get();
        todos.with(|all| {
            let shown = all.iter().filter(|t| filter.shows(t));
            shown.cloned().collect::<Vec<_>>()
        })
    };
    let next = RwSignal::new(3);
    let add = move || {
        let id = next.get();
        next.set(id + 1);
        let title = IDEAS[id % IDEAS.len()];
        todos.update(|all| all.push(Todo::new(id, title, false)));
    };
    let tab = move |label: &'static str, to| {
        button(label, styles::TAB)
            .class_if(move || filter.get() == to, styles::SELECTED)
            .toggled(move || filter.get() == to)
            .on_click(move |_| filter.set(to))
    };

    div()
        .class(styles::APP)
        .class_if(move || light.get(), styles::LIGHT)
        .child(
            div()
                .class(styles::BAR)
                .child(
                    text("To do")
                        .class(styles::HEADING)
                        .role(Role::Heading),
                )
                .child(
                    button(
                        move || {
                            if light.get() { "Dark" } else { "Light" }
                        },
                        styles::QUIET,
                    )
                    .on_click(move |_| light.update(|on| *on = !*on)),
                )
                .child(
                    button("Add", styles::PRIMARY)
                        .on_click(move |_| add()),
                ),
        )
        .child(
            div()
                .class(styles::LIST)
                .role(Role::List)
                .label("To do")
                .child(each(
                    shown,
                    |todo| todo.id,
                    move |todo| row(todo, todos),
                ))
                .child(show(
                    move || shown().is_empty(),
                    || text("Nothing here").class(styles::EMPTY),
                )),
        )
        .child(
            div()
                .class(styles::BAR)
                .child(
                    text(move || match left.get() {
                        1 => "1 item left".to_owned(),
                        left => format!("{left} items left"),
                    })
                    .class(styles::COUNT)
                    // Read out as it changes.
                    .role(Role::Status),
                )
                .child(tab("All", Filter::All))
                .child(tab("Active", Filter::Active))
                .child(tab("Done", Filter::Done))
                .child(show(
                    move || any_done.get(),
                    move || {
                        button("Clear done", styles::QUIET).on_click(
                            move |_| {
                                todos.update(|all| {
                                    all.retain(|t| !t.done.get());
                                });
                            },
                        )
                    },
                )),
        )
}

fn row(todo: Todo, todos: RwSignal<Vec<Todo>>) -> impl IntoNode {
    let Todo { id, title, done } = todo;
    let done = RwSignal::from(done);
    div()
        .class(styles::ROW)
        .role(Role::ListItem)
        .class_if(move || done.get(), styles::DONE)
        .child(
            div()
                .class(styles::TICK)
                .focusable(true)
                .role(Role::CheckBox)
                .label(title)
                .toggled(move || done.get())
                .child(div().class(styles::MARK))
                .on_click(move |_| {
                    done.update(|done| *done = !*done)
                }),
        )
        .child(text(title).class(styles::TITLE))
        .child(
            button("Delete", styles::DELETE)
                .label(format!("Delete {title}"))
                .on_click(move |_| {
                    todos.update(|all| all.retain(|t| t.id != id));
                }),
        )
}

fn button(label: impl Into<Content>, look: Class) -> Div {
    div()
        .class([styles::BUTTON, look])
        .focusable(true)
        .child(text(label))
}
