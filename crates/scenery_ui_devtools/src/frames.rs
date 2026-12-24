//! Frames: how long each took, pass by pass, and which nodes it did
//! again. And what each draws again, flashed over the window.

use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::devtools::{FrameReport, Pass};
use scenery_ui::style::{Class, Styled, pct};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, Memo, NodeId, RwSignal, Ui, WindowId, div, each, show, text,
};

use crate::highlight::Flash;
use crate::panel::{Section, button, css, toggle};
use crate::shared::{Shared, dotted, name};

/// How many frames are kept: two seconds of a display's.
const KEPT: usize = 120;

/// The least the graph's height stands for, so that frames that hardly do
/// anything look it.
const LEAST: Duration = Duration::from_micros(500);

/// The most nodes listed for a kind of work.
const LISTED: usize = 30;

/// A frame that did something.
struct Frame {
    /// Which it was since the panel opened.
    number: u64,
    report: FrameReport,
}

impl Frame {
    /// How long each pass took, in the order they first ran.
    fn passes(&self) -> Vec<(Pass, Duration)> {
        let mut all: Vec<(Pass, Duration)> = Vec::new();
        for &(pass, took) in &self.report.passes {
            match all.iter_mut().find(|(p, _)| *p == pass) {
                Some((_, sum)) => *sum += took,
                None => all.push((pass, took)),
            }
        }
        all
    }
}

/// A frame as it is told of in full.
#[derive(Clone, Default, PartialEq)]
struct Detail {
    title: String,
    passes: Vec<(Pass, Duration)>,
    work: Vec<Work>,
}

/// The nodes one kind of work was done for.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Work {
    label: &'static str,
    count: usize,
    /// The first of them, and what they are.
    nodes: Vec<(NodeId, String)>,
}

/// The frames of the window.
#[derive(Clone, Copy)]
pub(crate) struct FramesSection {
    shared: Shared,
    frames: RwSignal<VecDeque<Rc<Frame>>>,
    /// How many there were.
    count: RwSignal<u64>,
    /// Whether more are taken in.
    held: RwSignal<bool>,
    /// The one told of, if not the last.
    chosen: RwSignal<Option<Rc<Frame>>>,
    detail: RwSignal<Option<Detail>>,
    /// Whether what is drawn again is flashed.
    flash: RwSignal<bool>,
}

impl FramesSection {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            shared,
            frames: RwSignal::new(VecDeque::new()),
            count: RwSignal::new(0),
            held: RwSignal::new(false),
            chosen: RwSignal::new(None),
            detail: RwSignal::new(None),
            flash: RwSignal::new(false),
        }
    }

    fn controls(self) -> Div {
        div()
            .class(css::add)
            .child(
                toggle("Hold", move || self.held.get()).on_click(
                    move |_| self.held.update(|h| *h = !*h),
                ),
            )
            .child(button("Clear").on_click(move |_| {
                self.frames.set(VecDeque::new());
                self.chosen.set(None);
            }))
            .child(
                toggle("Flash what is drawn", move || {
                    self.flash.get()
                })
                .on_click(move |_| self.flash.update(|f| *f = !*f)),
            )
    }

    /// A bar for each frame, as tall as it took long.
    fn graph(self) -> Div {
        let most = Memo::new(move |_| {
            self.frames.with(|frames| {
                let took = frames.iter().map(|f| f.report.took());
                took.max().unwrap_or_default().max(LEAST)
            })
        });
        let bar = move |frame: Rc<Frame>| {
            let took = frame.report.took().as_secs_f64();
            let number = frame.number;
            div()
                .class(css::bar_of_frame)
                .class_if(
                    move || {
                        self.chosen.with(|chosen| {
                            chosen
                                .as_ref()
                                .is_some_and(|c| c.number == number)
                        })
                    },
                    css::selected,
                )
                .child(
                    div()
                        .class(css::stack)
                        .height(move || {
                            pct(100.0 * took
                                / most.get().as_secs_f64())
                        })
                        .children(frame.passes().into_iter().map(
                            |(pass, took)| {
                                div()
                                    .class([css::part, color(pass)])
                                    .flex_grow(
                                        took.as_secs_f64() * 1e6,
                                    )
                            },
                        )),
                )
                .on_click(move |_| {
                    self.chosen.set(Some(Rc::clone(&frame)));
                })
        };
        div()
            .child(div().class(css::graph).child(each(
                move || self.frames.get(),
                |frame| frame.number,
                bar,
            )))
            .child(
                text(move || {
                    format!("{} at the top", ms(most.get()))
                })
                .class(css::source),
            )
    }

    fn told(self) -> Div {
        let of = move |f: fn(&Detail) -> String| {
            move || {
                self.detail
                    .with(|d| d.as_ref().map(f).unwrap_or_default())
            }
        };
        let passes = Memo::new(move |_| {
            self.detail.with(|detail| {
                detail
                    .as_ref()
                    .map(|d| d.passes.clone())
                    .unwrap_or_default()
            })
        });
        let work = Memo::new(move |_| {
            self.detail.with(|detail| {
                detail
                    .as_ref()
                    .map(|d| d.work.clone())
                    .unwrap_or_default()
            })
        });
        div()
            .class(css::told)
            .child(text(of(|d| d.title.clone())).class(css::heading))
            .child(each(
                move || passes.get(),
                |&(pass, took)| (pass as u8, took),
                |(pass, took)| {
                    div()
                        .class(css::fact)
                        .child(div().class([css::key, color(pass)]))
                        .child(
                            text(format!("{pass:?}"))
                                .class(css::label),
                        )
                        .child(text(ms(took)))
                },
            ))
            .child(each(
                move || work.get(),
                Work::clone,
                move |Work {
                          label,
                          count,
                          nodes,
                      }| {
                    div()
                        .class(css::styles)
                        .child(
                            text(format!("{label} {count}"))
                                .class(css::label),
                        )
                        .children(nodes.into_iter().map(
                            move |(id, name)| self.node(id, name),
                        ))
                },
            ))
    }

    /// A node a frame did again: highlighted while pointed at, and
    /// selected when clicked.
    fn node(self, id: NodeId, words: String) -> Div {
        let Shared {
            hovered, selected, ..
        } = self.shared;
        div()
            .class(css::row)
            .class_if(
                move || selected.get() == Some(id),
                css::selected,
            )
            .child(text(words).class(css::classes))
            .on_click(move |_| selected.set(Some(id)))
            .on_pointer(move |_, event| match event {
                PointerEvent::Enter(_) => hovered.set(Some(id)),
                PointerEvent::Leave(_) => hovered.set(None),
                _ => {}
            })
    }
}

impl Section for FramesSection {
    fn view(&self) -> Div {
        let this = *self;
        div()
            .class(css::element)
            .child(this.controls())
            .child(this.graph())
            .child(
                show(
                    move || this.detail.with(Option::is_some),
                    move || this.told(),
                )
                .fallback(|| {
                    text(
                        "No frame has done anything since the panel \
                         opened.",
                    )
                    .class(css::source)
                }),
            )
    }

    fn read(&self, app: &mut Ui, _: WindowId, _: &mut Ui) {
        let chosen = self.chosen.get_untracked();
        let frame = chosen.or_else(|| {
            self.frames.with_untracked(|f| f.back().cloned())
        });
        let detail = frame.map(|frame| {
            let report = &frame.report;
            let named = |ids: &[NodeId]| {
                let first = ids.iter().take(LISTED);
                first
                    .map(|&id| {
                        let words = app.inspect_node(id).map_or_else(
                            || "since removed".to_owned(),
                            |node| {
                                name(node.kind, node.name).to_owned()
                                    + &dotted(&node.classes)
                            },
                        );
                        (id, words)
                    })
                    .collect()
            };
            let work = [
                ("Restyled", &report.restyled),
                ("Laid out", &report.laid_out),
                ("Recorded", &report.recorded),
            ];
            Detail {
                title: format!(
                    "Frame {} at {:.3} s took {}",
                    frame.number,
                    report.at.as_secs_f64(),
                    ms(report.took())
                ),
                passes: frame.passes(),
                work: work
                    .into_iter()
                    .map(|(label, ids)| Work {
                        label,
                        count: ids.len(),
                        nodes: named(ids),
                    })
                    .collect(),
            }
        });
        self.shared.set(self.detail, detail);
    }

    fn hear(
        &self,
        report: &FrameReport,
        window: WindowId,
        now: Duration,
    ) {
        let areas = report
            .damage
            .iter()
            .filter(|(of, _)| *of == window)
            .flat_map(|(_, areas)| areas);
        let flashes = self.shared.flashes;
        if flashes
            .with_untracked(|f| f.iter().any(|f| f.is_over(now)))
        {
            flashes.update(|f| f.retain(|f| !f.is_over(now)));
        }
        if self.flash.get_untracked() && !report.damage.is_empty() {
            let count = self.count.get_untracked();
            flashes.update(|flashes| {
                flashes.extend(areas.enumerate().map(
                    |(at, area)| Flash::new((count, at), *area, now),
                ));
            });
        }
        let idle =
            report.did_nothing_again() && report.damage.is_empty();
        if idle || self.held.get_untracked() {
            return;
        }
        let number = self.count.get_untracked() + 1;
        self.count.set(number);
        self.frames.update(|frames| {
            if frames.len() == KEPT {
                frames.pop_front();
            }
            frames.push_back(Rc::new(Frame {
                number,
                report: report.clone(),
            }));
        });
    }
}

fn ms(time: Duration) -> String {
    format!("{:.3} ms", time.as_secs_f64() * 1000.0)
}

fn color(pass: Pass) -> Class {
    match pass {
        Pass::Update => css::update,
        Pass::Restyle => css::restyle,
        Pass::Show => css::show,
        Pass::Layout => css::layout,
        Pass::Compose => css::compose,
        Pass::Record => css::record,
        _ => css::settle,
    }
}
