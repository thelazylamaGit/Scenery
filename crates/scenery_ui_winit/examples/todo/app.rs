//! The list's state and nodes, apart from its window so that tests can
//! use them without one.

use std::sync::Arc;

use scenery_ui::style::Class;
use scenery_ui::{
    ArcRwSignal, Content, Div, IntoNode, Memo, Role, RwSignal, div,
    each, show, text, text_input,
};

mod css {
    scenery_ui::include_css!("todo.css");
}

#[derive(Clone)]
struct Todo {
    id: usize,
    title: Arc<str>,
    /// Made by a click and kept with the list, so it belongs to no row.
    done: ArcRwSignal<bool>,
}

impl Todo {
    fn new(id: usize, title: &str, done: bool) -> Self {
        Self {
            id,
            title: title.into(),
            done: ArcRwSignal::new(done),
        }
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
    // What is typed, until it is added.
    let draft = RwSignal::new(String::new());
    let add = move || {
        let typed = draft.get();
        let title = typed.trim();
        if title.is_empty() {
            return;
        }
        let id = next.get();
        next.set(id + 1);
        todos.update(|all| all.push(Todo::new(id, title, false)));
        draft.set(String::new());
    };
    let tab = move |label: &'static str, to| {
        button(label, css::tab)
            .class_if(move || filter.get() == to, css::selected)
            .toggled(move || filter.get() == to)
            .on_click(move |_| filter.set(to))
    };

    div()
        .class(css::app)
        .class_if(move || light.get(), css::light)
        .child(
            div()
                .class(css::bar)
                .child(
                    text("To do")
                        .class(css::heading)
                        .role(Role::Heading),
                )
                .child(
                    button(
                        move || {
                            if light.get() { "Dark" } else { "Light" }
                        },
                        css::quiet,
                    )
                    .on_click(move |cx| {
                        light.update(|on| *on = !*on);
                        // Else what fades would be behind the rest.
                        cx.skip_transitions();
                    }),
                ),
        )
        .child(
            div()
                .class(css::bar)
                .child(
                    text_input()
                        .class(css::field)
                        .placeholder("What needs doing?")
                        .value(move || draft.get())
                        .on_change(move |_, text| {
                            draft.set(text.to_owned());
                        })
                        .on_submit(move |_, _| add()),
                )
                .child(
                    button("Add", css::primary)
                        .on_click(move |_| add()),
                ),
        )
        .child(
            div()
                .class(css::list)
                .role(Role::List)
                .label("To do")
                .child(each(
                    shown,
                    |todo| todo.id,
                    move |todo| row(todo, todos),
                ))
                .child(show(
                    move || shown().is_empty(),
                    || text("Nothing here").class(css::empty),
                )),
        )
        .child(
            div()
                .class(css::bar)
                .child(
                    text(move || match left.get() {
                        1 => "1 item left".to_owned(),
                        left => format!("{left} items left"),
                    })
                    .class(css::count)
                    // Read out as it changes.
                    .role(Role::Status),
                )
                .child(tab("All", Filter::All))
                .child(tab("Active", Filter::Active))
                .child(tab("Done", Filter::Done))
                .child(show(
                    move || any_done.get(),
                    move || {
                        button("Clear done", css::quiet).on_click(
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
        .class(css::row)
        .role(Role::ListItem)
        .class_if(move || done.get(), css::done)
        .child(
            div()
                .class(css::tick)
                .focusable(true)
                .role(Role::CheckBox)
                .label(title.clone())
                .toggled(move || done.get())
                .child(div().class(css::mark))
                .on_click(move |_| {
                    done.update(|done| *done = !*done)
                }),
        )
        .child(text(title.clone()).class(css::title))
        .child(
            button("Delete", css::delete)
                .label(format!("Delete {title}"))
                .on_click(move |_| {
                    todos.update(|all| all.retain(|t| t.id != id));
                }),
        )
}

fn button(label: impl Into<Content>, look: Class) -> Div {
    div()
        .class([css::button, look])
        .focusable(true)
        .child(text(label))
}
