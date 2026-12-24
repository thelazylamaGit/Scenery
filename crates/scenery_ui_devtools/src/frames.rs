//! Frames: how long each took, pass by pass, and which nodes it did
//! again, one at a time or over a range. And what each changed, flashed
//! over the window.

use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::devtools::{FrameReport, Pass};
use scenery_ui::style::Styled;
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, Memo, NodeId, RwSignal, Ui, WindowId, custom, div, each,
    show, text,
};

use crate::graph::{Graph, color};
use crate::highlight::Flash;
use crate::panel::{Section, button, css, toggle};
use crate::shared::{Shared, dotted, name};

/// How many frames are kept: twenty seconds of a display's.
const KEPT: usize = 1200;

/// How many of the last are shown while none are looked into.
const LIVE: u64 = 120;

/// The fewest zoomed in to.
const CLOSEST: u64 = 8;

/// The most rows listed for a kind of work.
const LISTED: usize = 30;

/// The kinds of work a node is listed for.
const WORK: [&str; 3] = ["Restyled", "Laid out", "Recorded"];

/// Frames by their numbers, the first and the last.
type Range = (u64, u64);

/// A frame that did something.
pub(crate) struct Frame {
    /// Which it was since the panel opened.
    number: u64,
    at: Duration,
    /// How long all of it took, and each pass.
    pub(crate) took: Duration,
    pub(crate) passes: Vec<(Pass, Duration)>,
    /// The nodes of each of [`WORK`], by what they are: named then, as
    /// they may be gone by the time they are looked at.
    work: [BTreeMap<Rc<str>, Vec<NodeId>>; 3],
}

impl Frame {
    fn new(number: u64, report: &FrameReport, app: &Ui) -> Self {
        let mut passes = Vec::new();
        for &(pass, took) in &report.passes {
            add_pass(&mut passes, pass, took);
        }
        let ids =
            [&report.restyled, &report.laid_out, &report.recorded];
        let work = ids.map(|ids| {
            let mut all = BTreeMap::<Rc<str>, Vec<_>>::new();
            for &id in ids {
                let words = app.inspect_node(id).map_or_else(
                    || "since removed".to_owned(),
                    |node| {
                        name(node.kind, node.name).to_owned()
                            + &dotted(&node.classes)
                    },
                );
                all.entry(words.into()).or_default().push(id);
            }
            all
        });
        Self {
            number,
            at: report.at,
            took: report.took(),
            passes,
            work,
        }
    }
}

/// Adds to what `pass` took, keeping them in the order they run.
fn add_pass(
    all: &mut Vec<(Pass, Duration)>,
    pass: Pass,
    took: Duration,
) {
    match all.binary_search_by_key(&(pass as u8), |p| p.0 as u8) {
        Ok(at) => all[at].1 += took,
        Err(at) => all.insert(at, (pass, took)),
    }
}

/// What is told of a frame, or several together.
#[derive(Clone, Default, PartialEq)]
struct Detail {
    title: String,
    note: String,
    passes: Vec<(Pass, Duration)>,
    work: [Work; 3],
}

/// The nodes one kind of work was done for.
#[derive(Clone, Default, PartialEq)]
struct Work {
    /// How often it was, for any of them.
    count: usize,
    rows: Vec<Row>,
    /// How many rows there would be besides.
    more: usize,
    /// Whether each row is a node by itself.
    alone: bool,
}

/// A node, or all of several frames' that are the same to read: a row
/// for each would come and go with every frame.
#[derive(Clone, PartialEq)]
struct Row {
    words: Rc<str>,
    /// How often it was done.
    count: usize,
    /// The last it was done for, to point at.
    node: NodeId,
}

impl Detail {
    fn of(frames: &[&Rc<Frame>], live: bool) -> Option<Self> {
        let (first, last) = (frames.first()?, frames.last()?);
        let mut passes = Vec::new();
        for &(pass, took) in frames.iter().flat_map(|f| &f.passes) {
            add_pass(&mut passes, pass, took);
        }
        let took: Duration = frames.iter().map(|f| f.took).sum();
        let count = frames.len();
        let (title, note) = if count == 1 && !live {
            let at = first.at.as_secs_f64();
            (
                format!("Frame {} at {at:.3} s", first.number),
                format!("Took {}", ms(took)),
            )
        } else {
            let most = frames.iter().map(|f| f.took).max();
            let title = if live {
                format!("The last {count} frames")
            } else {
                let over = last.at.saturating_sub(first.at);
                format!(
                    "Frames {}–{} over {:.3} s",
                    first.number,
                    last.number,
                    over.as_secs_f64()
                )
            };
            let note = format!(
                "Took {}, {} each, {} at most",
                ms(took),
                ms(took / u32::try_from(count).unwrap_or(u32::MAX)),
                ms(most.unwrap_or_default())
            );
            (title, note)
        };
        let alone = count == 1 && !live;
        let work = std::array::from_fn(|kind| {
            Work::of(frames.iter().map(|f| &f.work[kind]), alone)
        });
        Some(Self {
            title,
            note,
            passes,
            work,
        })
    }
}

impl Work {
    /// Of frames that did it for these, each node by itself if `alone`.
    fn of<'a>(
        frames: impl Iterator<Item = &'a BTreeMap<Rc<str>, Vec<NodeId>>>,
        alone: bool,
    ) -> Self {
        let mut all = BTreeMap::<&Rc<str>, Row>::new();
        let mut rows = Vec::new();
        for (words, nodes) in frames.flatten() {
            let row = |node, count| Row {
                words: Rc::clone(words),
                count,
                node,
            };
            if alone {
                rows.extend(nodes.iter().map(|&node| row(node, 1)));
            } else if let Some(&node) = nodes.last() {
                all.entry(words)
                    .and_modify(|row| {
                        row.count += nodes.len();
                        row.node = node;
                    })
                    .or_insert_with(|| row(node, nodes.len()));
            }
        }
        rows.extend(all.into_values());
        let count = rows.iter().map(|row| row.count).sum();
        let more = rows.len().saturating_sub(LISTED);
        if more > 0 {
            // Those done most, but where their names put them, so that
            // they don't change places as they are counted.
            let mut most: Vec<_> =
                rows.iter().map(|row| row.count).collect();
            most.sort_unstable_by(|a, b| b.cmp(a));
            let least = most[LISTED - 1];
            let above =
                most.iter().filter(|&&count| count > least).count();
            let mut level = LISTED - above;
            rows.retain(|row| {
                let fits = row.count == least && level > 0;
                level -= usize::from(fits);
                row.count > least || fits
            });
        }
        Self {
            count,
            rows,
            more,
            alone,
        }
    }
}

/// The frames of the window.
#[derive(Clone, Copy)]
pub(crate) struct FramesSection {
    shared: Shared,
    frames: RwSignal<VecDeque<Rc<Frame>>>,
    /// How many there were.
    count: RwSignal<u64>,
    /// Whether no more are taken in. Looking into some holds them, or
    /// they would move away.
    held: RwSignal<bool>,
    /// Those looked into.
    range: RwSignal<Option<Range>>,
    /// Those the graph shows, if not the last.
    view: RwSignal<Option<Range>>,
    detail: RwSignal<Option<Detail>>,
    /// What the graph's height stands for.
    top: RwSignal<Duration>,
    /// What the graph shows, as last asked to.
    drawn: RwSignal<Option<(Option<Range>, Option<Range>)>>,
    /// Whether what changes is flashed.
    flash: RwSignal<bool>,
}

impl FramesSection {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            shared,
            frames: RwSignal::new(VecDeque::new()),
            count: RwSignal::new(0),
            held: RwSignal::new(false),
            range: RwSignal::new(None),
            view: RwSignal::new(None),
            detail: RwSignal::new(None),
            top: RwSignal::new(Duration::ZERO),
            drawn: RwSignal::new(None),
            flash: RwSignal::new(false),
        }
    }

    /// The first and last frame kept.
    fn kept(self) -> Option<Range> {
        self.frames.with_untracked(|frames| {
            Some((frames.front()?.number, frames.back()?.number))
        })
    }

    /// Those the graph shows.
    pub(crate) fn viewed(self) -> Option<Range> {
        let (first, last) = self.kept()?;
        let live = (last.saturating_sub(LIVE - 1).max(first), last);
        Some(self.view.get_untracked().unwrap_or(live))
    }

    /// Those looked into.
    pub(crate) fn chosen(self) -> Option<Range> {
        self.range.get_untracked()
    }

    /// Hands `f` the frames of `range`.
    pub(crate) fn with_frames<T>(
        self,
        (first, last): Range,
        f: impl FnOnce(&[&Rc<Frame>]) -> T,
    ) -> T {
        self.frames.with_untracked(|frames| {
            let among =
                |f: &&Rc<Frame>| (first..=last).contains(&f.number);
            f(&frames.iter().filter(among).collect::<Vec<_>>())
        })
    }

    /// Looks into the frames from `a` to `b`, either way round.
    pub(crate) fn choose(self, a: u64, b: u64) {
        let Some((first, last)) = self.kept() else {
            return;
        };
        self.shared.set(self.held, true);
        let (a, b) = (a.clamp(first, last), b.clamp(first, last));
        self.shared.set(self.range, Some((a.min(b), a.max(b))));
        // Moving on with the keys, past what is in view.
        if let Some((from, to)) = self.viewed() {
            if b < from {
                self.look_at(b, to - from + 1);
            } else if b > to {
                self.look_at(b - (to - from), to - from + 1);
            }
        }
    }

    /// Shows `count` frames from `first`, or as many as there are.
    fn look_at(self, first: u64, count: u64) {
        let Some((start, end)) = self.kept() else {
            return;
        };
        self.shared.set(self.held, true);
        let count = count.max(CLOSEST).min(end - start + 1);
        let first = first.clamp(start, end + 1 - count);
        self.shared.set(self.view, Some((first, first + count - 1)));
    }

    /// Shows `times` as many frames, with the one `part` of the way
    /// across staying there.
    pub(crate) fn zoom(self, times: f64, part: f64) {
        let Some((from, to)) = self.viewed() else {
            return;
        };
        let count = (to - from + 1) as f64;
        // One more or less at least, or a small step would do nothing.
        let shown = if times < 1.0 {
            (count * times).floor()
        } else {
            (count * times).ceil()
        }
        .max(CLOSEST as f64);
        let first = from as f64 + (count - shown) * part;
        self.look_at(first.round().max(0.0) as u64, shown as u64);
    }

    /// Shows the frames `by` views further on.
    pub(crate) fn pan(self, by: f64) {
        let Some((from, to)) = self.viewed() else {
            return;
        };
        let count = to - from + 1;
        let by = (count as f64 * by).round();
        self.look_at((from as f64 + by).max(0.0) as u64, count);
    }

    /// Goes back to taking frames in, and to the last of them.
    pub(crate) fn follow(self) {
        self.shared.set(self.held, false);
        self.shared.set(self.range, None);
        self.shared.set(self.view, None);
    }

    fn controls(self) -> Div {
        let zoom_in = move || match self.chosen() {
            Some((a, b)) if a != b => self.look_at(a, b - a + 1),
            _ => self.zoom(0.5, 0.5),
        };
        div()
            .class(css::add)
            .child(toggle("Hold", move || self.held.get()).on_click(
                move |_| {
                    if self.held.get_untracked() {
                        self.follow();
                    } else {
                        self.held.set(true);
                    }
                },
            ))
            .child(button("Clear").on_click(move |_| {
                self.frames.set(VecDeque::new());
                self.follow();
            }))
            .child(button("Zoom in").on_click(move |_| zoom_in()))
            .child(
                button("Zoom out")
                    .on_click(move |_| self.zoom(2.0, 0.5)),
            )
            .child(
                toggle("Flash what changes", move || {
                    self.flash.get()
                })
                .on_click(move |_| self.flash.update(|f| *f = !*f)),
            )
    }

    fn graph(self) -> Div {
        div()
            .child(
                custom(Graph::new(self))
                    .class(css::graph)
                    .focusable(true)
                    .label("Frames"),
            )
            .child(
                text(move || {
                    format!("{} at the top", ms(self.top.get()))
                })
                .class(css::source),
            )
    }

    fn told(self) -> Div {
        let of = move |f: fn(&Detail) -> String| {
            Memo::new(move |_| {
                self.detail
                    .with(|d| d.as_ref().map(f).unwrap_or_default())
            })
        };
        let title = of(|d| d.title.clone());
        let note = of(|d| d.note.clone());
        // Keyed by what doesn't change from one frame to the next, with
        // what does followed inside, so rows stay where they are.
        let passes = Memo::new(move |_| {
            self.detail.with(|detail| {
                let all = detail.iter().flat_map(|d| &d.passes);
                all.map(|(pass, _)| *pass).collect::<Vec<_>>()
            })
        });
        let took = move |pass: Pass| {
            self.detail.with(|detail| {
                let mut all = detail.iter().flat_map(|d| &d.passes);
                let found = all.find(|(p, _)| *p == pass);
                found.map(|(_, took)| ms(*took)).unwrap_or_default()
            })
        };
        div()
            .class(css::told)
            .child(text(move || title.get()).class(css::heading))
            .child(text(move || note.get()).class(css::source))
            .child(each(
                move || passes.get(),
                |&pass| pass as u8,
                move |pass| {
                    div()
                        .class(css::fact)
                        .child(
                            div()
                                .class(css::key)
                                .background(color(pass)),
                        )
                        .child(
                            text(format!("{pass:?}"))
                                .class(css::label),
                        )
                        .child(text(move || took(pass)))
                },
            ))
            .children((0..WORK.len()).map(|kind| self.work(kind)))
    }

    /// The nodes one of [`WORK`] was done for.
    fn work(self, kind: usize) -> Div {
        let count = Memo::new(move |_| {
            self.work_of(kind, |work| (work.count, work.more))
        });
        let rows = Memo::new(move |_| {
            self.work_of(kind, |work| {
                let key = |row: &Row| {
                    (
                        Rc::clone(&row.words),
                        work.alone.then_some(row.node),
                    )
                };
                work.rows.iter().map(key).collect::<Vec<_>>()
            })
        });
        div()
            .class(css::styles)
            .child(
                text(move || {
                    format!("{} {}", WORK[kind], count.get().0)
                })
                .class(css::label),
            )
            .child(each(
                move || rows.get(),
                Clone::clone,
                move |(words, node)| self.row(kind, words, node),
            ))
            .child(show(
                move || count.get().1 > 0,
                move || {
                    text(move || {
                        format!("and {} more", count.get().1)
                    })
                    .class(css::source)
                },
            ))
    }

    /// Reads one of [`WORK`], or `T`'s default if there is none.
    fn work_of<T: Default>(
        self,
        kind: usize,
        f: impl FnOnce(&Work) -> T,
    ) -> T {
        self.detail.with(|detail| {
            detail
                .as_ref()
                .map(|detail| f(&detail.work[kind]))
                .unwrap_or_default()
        })
    }

    /// A node worked on, or the last of several alike: highlighted while
    /// pointed at, and selected when clicked.
    fn row(
        self,
        kind: usize,
        words: Rc<str>,
        node: Option<NodeId>,
    ) -> Div {
        let Shared {
            hovered, selected, ..
        } = self.shared;
        let found = {
            let words = Rc::clone(&words);
            Memo::new(move |_| {
                self.work_of(kind, |work| {
                    let mut rows = work.rows.iter();
                    let row = rows.find(|row| {
                        row.words == words
                            && node.is_none_or(|id| id == row.node)
                    });
                    row.map(|row| (row.count, row.node))
                })
            })
        };
        let id = move || {
            node.or_else(|| found.get_untracked().map(|(_, id)| id))
        };
        div()
            .class(css::row)
            .class_if(
                move || {
                    let id = found.get().map(|(_, id)| id);
                    id.is_some() && selected.get() == id
                },
                css::selected,
            )
            .child(text(&*words).class(css::classes))
            .child(
                text(move || match found.get() {
                    Some((count, _)) if count > 1 => {
                        format!("× {count}")
                    }
                    _ => String::new(),
                })
                .class(css::times),
            )
            .on_click(move |_| selected.set(id()))
            .on_pointer(move |_, event| match event {
                PointerEvent::Enter(_) => hovered.set(id()),
                PointerEvent::Leave(_) => hovered.set(None),
                _ => {}
            })
    }

    /// Flashes what `report` says changed in `window`.
    fn flash(
        self,
        report: &FrameReport,
        window: WindowId,
        now: Duration,
    ) {
        let flashes = self.shared.flashes;
        if flashes
            .with_untracked(|f| f.iter().any(|f| f.is_over(now)))
        {
            flashes.update(|f| f.retain(|f| !f.is_over(now)));
        }
        if !self.flash.get_untracked() || report.damage.is_empty() {
            return;
        }
        let areas = report
            .damage
            .iter()
            .filter(|(of, _)| *of == window)
            .flat_map(|(_, areas)| areas);
        let count = report.at.as_nanos();
        flashes.update(|flashes| {
            for (at, area) in areas.enumerate() {
                // What changes in every frame would add up to a solid
                // colour.
                flashes.retain(|flash| !flash.is_of(*area));
                flashes.push(Flash::new((count, at), *area, now));
            }
        });
    }
}

impl Section for FramesSection {
    fn view(&self) -> Div {
        let this = *self;
        // The graph is made again with it.
        this.drawn.set(None);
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

    fn read(&self, _: &mut Ui, _: WindowId, tools: &mut Ui) {
        let (viewed, chosen) = (self.viewed(), self.chosen());
        let shows = Some((viewed, chosen));
        if self.drawn.get_untracked() == shows {
            return;
        }
        self.drawn.set(shows);
        let top =
            viewed.map(|viewed| self.with_frames(viewed, Graph::top));
        self.shared.set(self.top, top.unwrap_or_default());
        let detail = chosen.or(viewed).and_then(|range| {
            self.with_frames(range, |frames| {
                Detail::of(frames, chosen.is_none())
            })
        });
        self.shared.set(self.detail, detail);
        let mut nodes =
            tools.roots().flat_map(|root| tools.descendants(root));
        let graph =
            nodes.find(|&id| tools.widget::<Graph>(id).is_some());
        drop(nodes);
        if let Some(graph) = graph {
            tools.widget_mut::<Graph>(graph);
        }
    }

    fn hear(
        &self,
        app: &Ui,
        report: &FrameReport,
        window: WindowId,
        now: Duration,
    ) {
        self.flash(report, window, now);
        let idle =
            report.did_nothing_again() && report.damage.is_empty();
        if idle || self.held.get_untracked() {
            return;
        }
        let number = self.count.get_untracked() + 1;
        self.count.set(number);
        let frame = Rc::new(Frame::new(number, report, app));
        self.frames.update(|frames| {
            if frames.len() == KEPT {
                frames.pop_front();
            }
            frames.push_back(frame);
        });
    }
}

fn ms(time: Duration) -> String {
    format!("{:.3} ms", time.as_secs_f64() * 1000.0)
}
