//! The messages and their list, apart from the window so that tests and
//! benchmarks can use them without one.

use std::sync::Arc;

use scenery_ui::style::Class;
use scenery_ui::{
    ArcRwSignal, Content, Div, IntoNode, Memo, Role, RwSignal, div,
    each, show, text, text_input,
};

mod css {
    scenery_ui::include_css!("messages.css");
}

/// How many there are to begin with.
#[allow(dead_code, reason = "benchmarks and tests may use fewer")]
pub const COUNT: usize = 50_000;

/// What messages are made of, one after another.
const PHRASES: [&str; 8] = [
    "The scroll offset is kept apart from the layout.",
    "Rows are as tall as what is in them.",
    "Agreed.",
    "Could you look at the third one again? It seems to be off by a \
     pixel at some sizes, though I haven't found which.",
    "Yes, on Monday.",
    "What is above the view is only guessed at until it is seen.",
    "It works here.",
    "Nothing that can be seen should ever jump.",
];

/// What a row shows of its message. It is made again each time it comes
/// back into view, so what changes is kept here and not in the row.
#[derive(Clone)]
struct Message {
    id: usize,
    words: Arc<str>,
    starred: ArcRwSignal<bool>,
}

impl Message {
    fn new(id: usize) -> Self {
        // From one phrase to five.
        let mixed = id.wrapping_mul(0x9E37_79B9) >> 8;
        let words: Vec<_> = (0..=mixed % 5)
            .map(|at| PHRASES[(mixed / 5 + at * 3) % PHRASES.len()])
            .collect();
        Self {
            id,
            words: words.join(" ").into(),
            starred: ArcRwSignal::new(id.is_multiple_of(9)),
        }
    }
}

/// The whole window, with `count` messages.
pub fn messages(count: usize) -> impl IntoNode {
    let all = RwSignal::new(
        (0..count).map(Message::new).collect::<Vec<_>>(),
    );
    let next = RwSignal::new(count);
    let filter = RwSignal::new(String::new());
    let scrolled = RwSignal::new(false);
    let shown = Memo::new(move |_| {
        let filter = filter.get().to_lowercase();
        all.with(|all| {
            let shown = all.iter().filter(|message| {
                message.words.to_lowercase().contains(&filter)
            });
            Shown(shown.cloned().collect())
        })
    });

    div()
        .class(css::app)
        .child(
            div()
                .class(css::bar)
                .child(
                    text_input()
                        .class(css::field)
                        .placeholder("Filter")
                        .value(move || filter.get())
                        .on_change(move |_, text| {
                            filter.set(text.to_owned());
                        }),
                )
                .child(button("Add").on_click(move |_| {
                    let id = next.get();
                    next.set(id + 1);
                    all.update(|all| all.insert(0, Message::new(id)));
                })),
        )
        .child(
            div()
                .class(css::list)
                .role(Role::List)
                .label("Messages")
                .child(
                    each(
                        move || shown.get().0,
                        |message| message.id,
                        move |message| row(message, all),
                    )
                    .virtualized(),
                )
                .on_scroll(move |_, scroll| {
                    let away = scroll.offset.y > 100.0;
                    if scrolled.get() != away {
                        scrolled.set(away);
                    }
                }),
        )
        .child(
            div()
                .class(css::bar)
                .child(
                    text(move || {
                        let count = shown.with(|s| s.0.len());
                        format!("{count} messages")
                    })
                    .class(css::count)
                    .role(Role::Status),
                )
                .child(show(
                    move || scrolled.get(),
                    || go_to("First", 0),
                ))
                .child(go_to("Last", usize::MAX)),
        )
}

/// What the filter leaves.
#[derive(Clone)]
struct Shown(Vec<Message>);

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        let ids = |of: &Self| {
            of.0.iter().map(|message| message.id).collect::<Vec<_>>()
        };
        ids(self) == ids(other)
    }
}

fn row(
    message: Message,
    all: RwSignal<Vec<Message>>,
) -> impl IntoNode {
    let Message { id, words, starred } = message;
    let starred = RwSignal::from(starred);
    div()
        .class(css::row)
        .role(Role::ListItem)
        .class_if(move || starred.get(), css::starred)
        .child(
            div()
                .class(css::top)
                .child(text(format!("#{id}")).class(css::number))
                .child(
                    small("Star")
                        .toggled(move || starred.get())
                        .on_click(move |_| {
                            starred.update(|on| *on = !*on);
                        }),
                )
                .child(small("Delete").on_click(move |_| {
                    all.update(|all| all.retain(|m| m.id != id));
                })),
        )
        .child(text(words))
}

/// A button that scrolls the list, beside its bar, to a row.
fn go_to(label: &'static str, row: usize) -> Div {
    button(label).on_click(move |cx| {
        let button = cx.node();
        cx.defer(move |ui| {
            let bar = ui.parent(button);
            let app = bar.and_then(|bar| ui.parent(bar));
            let list = app.and_then(|app| ui.children(app).nth(1));
            if let Some(list) = list {
                ui.scroll_to_row(list, row);
            }
        });
    })
}

fn button(label: impl Into<Content>) -> Div {
    pressable(label, css::button)
}

fn small(label: impl Into<Content>) -> Div {
    pressable(label, css::small)
}

fn pressable(label: impl Into<Content>, look: Class) -> Div {
    div().class(look).focusable(true).child(text(label))
}
