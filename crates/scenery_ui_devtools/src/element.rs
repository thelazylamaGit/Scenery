//! The selected node in full: what it is, its boxes, and its properties
//! with what sets each, to change there.

use std::rc::Rc;

use kurbo::{Insets, Rect};
use scenery_ui::devtools::{
    NodeReport, PropertyReport, Setting, Source,
};
use scenery_ui::style::Class;
use scenery_ui::{
    Div, Memo, NodeBuilder, NodeId, ParentBuilder, RwSignal, Ui,
    WindowId, div, each, show, text, text_input,
};

use crate::panel::{Section, css, toggle};
use crate::shared::{Shared, dotted, name, round};

/// A property to set, as asked for in the panel.
#[derive(Clone)]
struct Change {
    node: NodeId,
    source: Source,
    name: String,
    value: String,
}

/// What is in one place of a property's settings: what says the same
/// keeps its row, and the field being typed in there.
type Place = (String, usize);

/// The selected node.
#[derive(Clone, Copy)]
pub(crate) struct ElementSection {
    shared: Shared,
    report: RwSignal<Option<Rc<NodeReport>>>,
    /// Whether to list properties nothing sets.
    all: RwSignal<bool>,
    /// For the next [`Section::read`].
    changes: RwSignal<Vec<Change>>,
    /// Why the last change wasn't made.
    wrong: RwSignal<Option<String>>,
}

impl ElementSection {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            shared,
            report: RwSignal::new(None),
            all: RwSignal::new(false),
            changes: RwSignal::new(Vec::new()),
            wrong: RwSignal::new(None),
        }
    }

    /// Reads the report, or `T`'s default if nothing is selected.
    fn of<T: Default>(self, f: impl FnOnce(&NodeReport) -> T) -> T {
        self.report
            .with(|report| report.as_deref().map(f))
            .unwrap_or_default()
    }

    /// Reads the property called `name`.
    fn property<T: Default>(
        self,
        name: &str,
        f: impl FnOnce(&PropertyReport) -> T,
    ) -> T {
        self.of(|report| {
            let mut all = report.properties.iter();
            all.find(|p| p.name == name).map(f).unwrap_or_default()
        })
    }

    /// Asks for `name` to be set to `value` at `source`.
    fn change(self, source: Source, name: &str, value: &str) {
        let node = self.of(|report| {
            // Where it is inherited from is where it is set.
            let mut all = report.properties.iter();
            let from = all
                .find(|p| p.name == name)
                .and_then(|p| p.inherited_from);
            from.filter(|_| source != Source::Rust)
                .or(Some(report.node.id))
        });
        if let Some(node) = node {
            self.changes.update(|changes| {
                changes.push(Change {
                    node,
                    source,
                    name: name.to_owned(),
                    value: value.to_owned(),
                });
            });
        }
    }

    /// What it is and does, a line for each that is worth saying.
    fn facts(self) -> Div {
        let line = |label: &'static str,
                    f: fn(&NodeReport) -> String| {
            let words = Memo::new(move |_| self.of(f));
            show(
                move || words.with(|words| !words.is_empty()),
                move || {
                    div()
                        .class(css::fact)
                        .child(text(label).class(css::label))
                        .child(text(move || words.get()))
                },
            )
        };
        div()
            .child(line("States", |r| {
                r.node.states().collect::<Vec<_>>().join(", ")
            }))
            .child(line("Handles", |r| r.handlers.join(", ")))
            .child(line("Scrolled", |r| {
                r.scroll.map_or_else(String::new, |(at, most)| {
                    let [x, y, w, h] =
                        [at.x, at.y, most.x, most.y].map(round);
                    format!("{x}, {y} of {w}, {h}")
                })
            }))
            .child(line("Moving", |r| {
                let all = r.motions.iter().map(ToString::to_string);
                all.collect::<Vec<_>>().join("\n")
            }))
            .child(line("Draws", |r| r.recording.join(", ")))
            .child(line("Recorded", |r| match r.recorded {
                0 => String::new(),
                1 => "once".into(),
                times => format!("{times} times"),
            }))
    }

    /// Its boxes, each in the next, with the width of each side.
    fn boxes(self) -> Div {
        let ring = |look: Class,
                    name: &'static str,
                    sides: fn(&NodeReport) -> Insets,
                    inside: Div| {
            let side = move |f: fn(Insets) -> f64| {
                text(move || match round(self.of(|r| f(sides(r)))) {
                    0.0 => "–".to_owned(),
                    width => width.to_string(),
                })
                .class(css::side)
            };
            div()
                .class([css::ring, look])
                .child(text(name).class(css::ring_name))
                .child(side(|i| i.y0))
                .child(
                    div()
                        .class(css::across)
                        .child(side(|i| i.x0))
                        .child(inside)
                        .child(side(|i| i.x1)),
                )
                .child(side(|i| i.y1))
        };
        let content =
            div().class(css::content).child(text(move || {
                self.of(|r| size(r.box_model.content))
            }));
        let padding = ring(
            css::padding,
            "padding",
            |r| r.box_model.padding - r.box_model.content,
            content,
        );
        let border = ring(
            css::border,
            "border",
            |r| r.box_model.border - r.box_model.padding,
            padding,
        );
        ring(
            css::margin,
            "margin",
            |r| r.box_model.margin - r.box_model.border,
            border,
        )
    }

    /// Its properties, and a field to set another in.
    fn styles(self) -> Div {
        let names = Memo::new(move |_| {
            let all = self.all.get();
            self.of(|report| {
                let listed = report.properties.iter().filter(|p| {
                    let passed_down = p.inherited_from.is_some()
                        && p.name.starts_with("--");
                    all || (!p.settings.is_empty() && !passed_down)
                });
                listed.map(|p| p.name.clone()).collect::<Vec<_>>()
            })
        });
        div()
            .class(css::styles)
            .child(
                div()
                    .class(css::add)
                    .child(
                        text_input()
                            .class(css::field)
                            .placeholder("property: value")
                            .on_submit(move |cx, line| {
                                let (name, value) = line
                                    .split_once(':')
                                    .unwrap_or((line, ""));
                                let value = value
                                    .trim()
                                    .trim_end_matches(';');
                                self.change(
                                    Source::Rust,
                                    name.trim(),
                                    value,
                                );
                                let field = cx.node();
                                cx.defer(move |ui| {
                                    ui.set_value(field, "");
                                });
                            }),
                    )
                    .child(
                        toggle("All", move || self.all.get())
                            .on_click(move |_| {
                                self.all.update(|on| *on = !*on);
                            }),
                    ),
            )
            .child(show(
                move || self.wrong.with(Option::is_some),
                move || {
                    text(move || self.wrong.get().unwrap_or_default())
                        .class(css::wrong)
                },
            ))
            .child(each(
                move || names.get(),
                String::clone,
                move |name| self.row(name),
            ))
    }

    /// The property called `name`: all that sets it, and its value where
    /// that isn't what is written there.
    fn row(self, name: String) -> Div {
        let read = |f: fn(&PropertyReport) -> String| {
            let name = name.clone();
            Memo::new(move |_| self.property(&name, f))
        };
        let value = read(|p| {
            let written = p.settings.first();
            match written.is_some_and(|s| s.value == p.value) {
                true => String::new(),
                false => p.value.clone(),
            }
        });
        let from = read(|p| match p.inherited_from {
            Some(_) => "inherited".into(),
            None => String::new(),
        });
        let count = {
            let name = name.clone();
            Memo::new(move |_| {
                self.property(&name, |p| p.settings.len())
            })
        };
        let line = move |words: Memo<String>, look| {
            show(
                move || words.with(|words| !words.is_empty()),
                move || text(move || words.get()).class(look),
            )
        };
        div()
            .class(css::property)
            .child(text(name.clone()).class(css::label))
            .child(
                div()
                    .class(css::settings)
                    .child(line(value, css::value))
                    .child(line(from, css::source))
                    .child(each(
                        move || {
                            let name = name.clone();
                            (0..count.get())
                                .map(move |at| (name.clone(), at))
                        },
                        Place::clone,
                        move |place| self.setting(place),
                    )),
            )
    }

    /// One setting of a property, in a field that changes it there.
    fn setting(self, (name, at): Place) -> Div {
        let label = name.clone();
        let setting = Memo::new(move |_| {
            self.property(&name, |p| p.settings.get(at).cloned())
        });
        let of = move |f: fn(&Setting) -> String| {
            Memo::new(move |_| {
                setting.with(|setting| {
                    setting.as_ref().map(f).unwrap_or_default()
                })
            })
        };
        // Told only of its own changes, or it would undo typing.
        let value = of(|s| s.value.clone());
        let source = of(|s| written(&s.source));
        div()
            .class(css::setting)
            .class((at > 0).then_some(css::over))
            .child(
                text_input()
                    .class(css::field)
                    .value(move || value.get())
                    .aria_label(label.clone())
                    .on_submit(move |_, value| {
                        if let Some(setting) = setting.get() {
                            self.change(
                                setting.source,
                                &label,
                                value,
                            );
                        }
                    }),
            )
            .child(text(move || source.get()).class(css::source))
    }
}

/// Where a property is set, short enough for a row: its file without
/// folders, and its place first, as the end may be cut off.
fn written(source: &Source) -> String {
    match source {
        Source::Rule {
            selector,
            file,
            line,
        } => {
            let file =
                file.rsplit(['/', '\\']).next().unwrap_or(file);
            format!("{file}:{line} {selector}")
        }
        source => source.to_string(),
    }
}

fn size(rect: Rect) -> String {
    format!("{} × {}", round(rect.width()), round(rect.height()))
}

impl Section for ElementSection {
    fn view(&self) -> Div {
        let this = *self;
        let heading = move |f: fn(&NodeReport) -> String| {
            text(move || this.of(f))
        };
        div().class(css::element).child(
            show(
                move || this.report.with(Option::is_some),
                move || {
                    div()
                        .child(
                            div()
                                .class(css::heading)
                                .child(
                                    heading(|r| {
                                        name(r.node.kind, r.node.name)
                                            .into()
                                    })
                                    .class(css::name),
                                )
                                .child(
                                    heading(|r| {
                                        dotted(&r.node.classes)
                                    })
                                    .class(css::classes),
                                )
                                .child(
                                    heading(|r| size(r.node.rect))
                                        .class(css::source),
                                ),
                        )
                        .child(this.facts())
                        .child(
                            div()
                                .class(css::boxes)
                                .child(this.boxes()),
                        )
                        .child(this.styles())
                },
            )
            .fallback(|| {
                text(
                    "Select a node to see all there is to say of it.",
                )
                .class(css::source)
            }),
        )
    }

    fn read(&self, app: &mut Ui, _: WindowId, _: &mut Ui) {
        let changes =
            self.changes.with_untracked(|changes| changes.clone());
        if !changes.is_empty() {
            self.changes.set(Vec::new());
            let mut wrong = None;
            for change in changes {
                let Change {
                    node,
                    source,
                    name,
                    value,
                } = change;
                let done =
                    app.set_property(node, &source, &name, &value);
                wrong = done.err().map(|error| error.to_string());
            }
            self.shared.set(self.wrong, wrong);
        }
        let selected = self.shared.selected.get_untracked();
        let report = selected.and_then(|id| app.inspect(id));
        let before = self
            .report
            .with_untracked(|r| r.as_ref().map(|r| r.node.id));
        if before != report.as_ref().map(|r| r.node.id) {
            self.shared.set(self.wrong, None);
        }
        self.shared.set(self.report, report.map(Rc::new));
    }
}
