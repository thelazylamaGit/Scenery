//! Frames: how long each took, pass by pass, and which nodes it did
//! again, one at a time or over a range. And what each changed, flashed
//! over the window.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::devtools::{FrameReport, Pass};
use scenery_ui::style::Styled;
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, Memo, NodeBuilder, NodeId, ParentBuilder, RwSignal, Ui,
    WindowId, custom, div, each, show, text,
};

use crate::graph::{Graph, color};
use crate::highlight::Flash;
use crate::panel::{Section, button, css, toggle};
use crate::shared::{Shared, dotted, name};

/// How many frames are kept: twenty seconds of a display's.
const KEPT: usize = 1200;

/// How many of the last are shown while none are looked into.
const LIVE: f64 = 120.0;

/// The fewest zoomed in to.
const CLOSEST: f64 = 8.0;

/// The most rows of nodes listed.
const LISTED: usize = 30;

/// The kinds of work a node is listed for.
const WORK: [&str; 3] = [
    Pass::Style.name(),
    Pass::Layout.name(),
    Pass::DrawList.name(),
];

/// A part of what a frame takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    /// One of the `Ui`'s.
    Pass(Pass),
    /// The host's: drawing what the `Ui` had it draw.
    Render,
}

impl Part {
    /// Its place among them, as they run.
    fn place(self) -> u8 {
        match self {
            Self::Pass(pass) => pass as u8,
            Self::Render => u8::MAX,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Pass(pass) => pass.name(),
            Self::Render => "Render (CPU)",
        }
    }

    /// What is done in it.
    fn says(self) -> &'static str {
        match self {
            Self::Pass(pass) => match pass {
                Pass::Update => "scrolling, typing, signals",
                Pass::Style => "which CSS applies",
                Pass::Animate => "values on their way",
                Pass::Layout => "sizes and places",
                Pass::Position => "where that is in the window",
                Pass::DrawList => "what to draw, not yet drawn",
                _ => "pointers, scrollbars, clean-up",
            },
            Self::Render => "drawing it, or readying the GPU",
        }
    }
}

/// Frames by their numbers, the first and the last.
type Range = (u64, u64);

/// What was last shown: the frames kept, those in view and those looked
/// into.
type Drawn = (Option<Range>, Option<View>, Option<Range>);

/// The part of the frames the graph shows. Not in whole frames, or each
/// step of a zoom would round, and what is under the pointer would move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    /// The place of the left edge: a frame is from its number to the next.
    pub(crate) start: f64,
    /// How many fit across.
    pub(crate) count: f64,
}

impl View {
    /// The frames any of which is in it.
    pub(crate) fn frames(self) -> Range {
        let end = (self.start + self.count).ceil() as u64;
        (self.start.floor() as u64, end.saturating_sub(1))
    }
}

/// A frame that did something.
pub(crate) struct Frame {
    /// Which it was since the panel opened.
    pub(crate) number: u64,
    at: Duration,
    /// How long all of it took, and each part.
    pub(crate) took: Duration,
    pub(crate) passes: Vec<(Part, Duration)>,
    /// The nodes of each of [`WORK`], by what they are: named then, as
    /// they may be gone by the time they are looked at.
    work: [BTreeMap<Rc<str>, Vec<NodeId>>; 3],
}

impl Frame {
    fn new(number: u64, report: &FrameReport, app: &Ui) -> Self {
        let mut passes = Vec::new();
        for &(pass, took) in &report.passes {
            add_part(&mut passes, Part::Pass(pass), took);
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

/// Adds to what `part` took, keeping them in the order they run.
fn add_part(
    all: &mut Vec<(Part, Duration)>,
    part: Part,
    took: Duration,
) {
    match all.binary_search_by_key(&part.place(), |p| p.0.place()) {
        Ok(at) => all[at].1 += took,
        Err(at) => all.insert(at, (part, took)),
    }
}

/// What is told of a frame, or several together.
#[derive(Clone, Default, PartialEq)]
struct Detail {
    title: String,
    note: String,
    /// What each part took in a frame, those that took anything.
    passes: Vec<(Part, Duration)>,
    rows: Vec<Row>,
    /// How many rows there would be besides.
    more: usize,
}

/// The nodes that are the same to read, and what was done for them. One
/// row for each would come and go with every frame.
#[derive(Clone, PartialEq)]
struct Row {
    words: Rc<str>,
    /// Each of them once.
    nodes: Vec<NodeId>,
    /// How often each of [`WORK`] was done, for all of them together.
    done: [usize; WORK.len()],
}

impl Detail {
    fn of(frames: &[&Rc<Frame>], live: bool) -> Option<Self> {
        let (first, last) = (frames.first()?, frames.last()?);
        let count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
        let mut passes = Vec::new();
        for &(part, took) in frames.iter().flat_map(|f| &f.passes) {
            add_part(&mut passes, part, took);
        }
        passes.retain_mut(|(_, took)| {
            *took /= count;
            // Less is shown as nothing.
            *took >= Duration::from_nanos(500)
        });
        let took: Duration = frames.iter().map(|f| f.took).sum();
        let most = frames.iter().map(|f| f.took).max();
        let several = format!(
            "{} a frame, {} at most",
            ms(took / count),
            ms(most.unwrap_or_default())
        );
        let (title, note) = if live {
            (format!("The last {count} frames"), several)
        } else if count == 1 {
            let at = first.at.as_secs_f64();
            (format!("Frame {} at {at:.3} s", first.number), ms(took))
        } else {
            let over = last.at.saturating_sub(first.at);
            let title = format!(
                "Frames {}–{} over {:.3} s",
                first.number,
                last.number,
                over.as_secs_f64()
            );
            (title, several)
        };
        let (rows, more) = Row::all(frames);
        Some(Self {
            title,
            note,
            passes,
            rows,
            more,
        })
    }
}

impl Row {
    /// Those of `frames` by name, and how many more there are.
    fn all(frames: &[&Rc<Frame>]) -> (Vec<Self>, usize) {
        type Met = (HashSet<NodeId>, [usize; WORK.len()]);
        let mut all = BTreeMap::<&Rc<str>, Met>::new();
        for frame in frames {
            for (kind, work) in frame.work.iter().enumerate() {
                for (words, nodes) in work {
                    let (met, done) = all.entry(words).or_default();
                    met.extend(nodes);
                    done[kind] += nodes.len();
                }
            }
        }
        let more = all.len().saturating_sub(LISTED);
        if more > 0 {
            // Those done most, but where their names put them, so that
            // they don't change places as they are counted.
            let mut most: Vec<_> = all
                .iter()
                .map(|(words, (_, done))| {
                    let done: usize = done.iter().sum();
                    (Reverse(done), Rc::clone(words))
                })
                .collect();
            most.sort_unstable();
            for (_, words) in &most[LISTED..] {
                all.remove(words);
            }
        }
        let rows = all.into_iter().map(|(words, (met, done))| Self {
            words: Rc::clone(words),
            nodes: met.into_iter().collect(),
            done,
        });
        (rows.collect(), more)
    }
}

/// The frames of the window.
#[derive(Clone, Copy)]
pub(crate) struct FramesSection {
    shared: Shared,
    frames: RwSignal<VecDeque<Rc<Frame>>>,
    /// How many there were.
    count: RwSignal<u64>,
    /// One whose drawing is yet to be told of, if the host tells of it: it
    /// would first be shown without.
    undrawn: RwSignal<Option<Frame>>,
    is_told: RwSignal<bool>,
    /// Whether no more are taken in. Looking into some holds them, or
    /// they would move away.
    held: RwSignal<bool>,
    /// Those looked into.
    range: RwSignal<Option<Range>>,
    /// What the graph shows, if not the last.
    view: RwSignal<Option<View>>,
    /// How many bars fit in the graph at their widest.
    room: RwSignal<f64>,
    detail: RwSignal<Option<Detail>>,
    /// The frames `detail` is of, and whether they are the last as they
    /// come.
    told_of: RwSignal<Option<(Range, bool)>>,
    /// What the graph's height stands for.
    top: RwSignal<Duration>,
    /// What the graph shows, as last asked to.
    drawn: RwSignal<Option<Drawn>>,
    /// Whether what changes is flashed.
    flash: RwSignal<bool>,
}

impl FramesSection {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            shared,
            frames: RwSignal::new(VecDeque::new()),
            count: RwSignal::new(0),
            undrawn: RwSignal::new(None),
            is_told: RwSignal::new(false),
            held: RwSignal::new(false),
            range: RwSignal::new(None),
            view: RwSignal::new(None),
            room: RwSignal::new(CLOSEST),
            detail: RwSignal::new(None),
            told_of: RwSignal::new(None),
            top: RwSignal::new(Duration::ZERO),
            drawn: RwSignal::new(None),
            flash: RwSignal::new(false),
        }
    }

    fn keep(self, frame: Frame) {
        self.count.set(frame.number);
        self.frames.update(|frames| {
            if frames.len() == KEPT {
                frames.pop_front();
            }
            frames.push_back(Rc::new(frame));
        });
    }

    /// Keeps the frame that waits to be drawn, which took `took` if it was.
    fn keep_undrawn(self, took: Option<Duration>) {
        if self.undrawn.with_untracked(Option::is_none) {
            return;
        }
        let mut frame = None;
        self.undrawn.update(|undrawn| frame = undrawn.take());
        // Held since, they are to stay as they are.
        let Some(mut frame) = frame.filter(|_| !self.is_held())
        else {
            return;
        };
        if let Some(took) = took {
            frame.took += took;
            add_part(&mut frame.passes, Part::Render, took);
        }
        self.keep(frame);
    }

    /// The first and last frame kept.
    pub(crate) fn kept(self) -> Option<Range> {
        self.frames.with_untracked(|frames| {
            Some((frames.front()?.number, frames.back()?.number))
        })
    }

    /// What the graph shows.
    pub(crate) fn viewed(self) -> Option<View> {
        let (first, last) = self.kept()?;
        let live = || {
            let count = ((last - first + 1) as f64).min(LIVE);
            View {
                start: (last + 1) as f64 - count,
                count: count.max(self.room.get_untracked()),
            }
        };
        Some(self.view.get_untracked().unwrap_or_else(live))
    }

    /// Notes how many bars fit in the graph at their widest.
    pub(crate) fn fits(self, room: f64) {
        self.shared.set(self.room, room.max(CLOSEST));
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
            // Their numbers follow each other, so where they are is known.
            let start = frames.front().map_or(0, |f| f.number);
            let place = |number: u64| {
                (number.saturating_sub(start) as usize)
                    .min(frames.len())
            };
            let among = place(first)..place(last + 1);
            f(&frames.range(among).collect::<Vec<_>>())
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
        if let Some(view) = self.viewed() {
            if (b as f64) < view.start {
                self.look_at(b as f64, view.count);
            } else if (b + 1) as f64 > view.start + view.count {
                self.look_at((b + 1) as f64 - view.count, view.count);
            }
        }
    }

    /// Shows `view`, and no more frames as they come.
    fn show(self, view: View) {
        self.shared.set(self.held, true);
        self.shared.set(self.view, Some(view));
    }

    /// Shows `count` frames from `start`, or as near as there are.
    fn look_at(self, start: f64, count: f64) {
        let Some((first, last)) = self.kept() else {
            return;
        };
        let (first, end) = (first as f64, (last + 1) as f64);
        let most = (end - first).max(self.room.get_untracked());
        let count = count.clamp(CLOSEST, most);
        let start = start.min(end - count).max(first);
        self.show(View { start, count });
    }

    /// Shows `times` as many frames, with what is `part` of the way
    /// across staying there.
    pub(crate) fn zoom(self, times: f64, part: f64) {
        let (Some(view), Some((_, last))) =
            (self.viewed(), self.kept())
        else {
            return;
        };
        // No closer than it goes, or it would move instead.
        let count = (view.count * times).max(CLOSEST);
        // Not into the room after the last.
        let filled = ((last + 1) as f64 - view.start) / view.count;
        let part = part.min(filled);
        let start = view.start + (view.count - count) * part;
        if count > view.count {
            self.look_at(start, count);
        } else {
            // It is all in what was in view. Kept to the frames there are,
            // it would move if there is room after the last.
            self.show(View { start, count });
        }
    }

    /// Shows the frames `by` views further on.
    pub(crate) fn pan(self, by: f64) {
        let (Some(view), Some((first, last))) =
            (self.viewed(), self.kept())
        else {
            return;
        };
        // On to the last, but not back if there is room after it.
        let end = (last + 1) as f64 - view.count;
        let start = view.start + view.count * by;
        let start = start.min(end.max(view.start)).max(first as f64);
        self.show(View { start, ..view });
    }

    /// Whether it shows other than the last frames as they come.
    pub(crate) fn is_held(self) -> bool {
        self.held.get_untracked()
    }

    /// Goes back to taking frames in, and to the last of them.
    pub(crate) fn follow(self) {
        self.shared.set(self.held, false);
        self.shared.set(self.range, None);
        self.shared.set(self.view, None);
    }

    fn controls(self) -> Div {
        let zoom_in = move || match self.chosen() {
            Some((a, b)) if a != b => {
                let count = (b - a + 1) as f64;
                // A short one goes in the middle.
                let around = (CLOSEST - count).max(0.0) / 2.0;
                self.look_at(a as f64 - around, count);
            }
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
                self.undrawn.set(None);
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
                    .aria_label("Frames"),
            )
            .child(
                text(move || {
                    // Another frame, which may come between the panel's,
                    // is for it to show.
                    self.count.get();
                    format!(
                        "{} at the top. CPU time, without event handlers",
                        ms(self.top.get())
                    )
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
                all.map(|(part, _)| *part).collect::<Vec<_>>()
            })
        });
        let took = move |part: Part| {
            self.detail.with(|detail| {
                let mut all = detail.iter().flat_map(|d| &d.passes);
                let found = all.find(|(p, _)| *p == part);
                found.map(|(_, took)| ms(*took)).unwrap_or_default()
            })
        };
        div()
            .class(css::told)
            .child(text(move || title.get()).class(css::heading))
            .child(text(move || note.get()).class(css::source))
            .child(each(
                move || passes.get(),
                |part| part.place(),
                move |part| {
                    div()
                        .class(css::fact)
                        .child(
                            div()
                                .class(css::key)
                                .background(color(part)),
                        )
                        .child(text(part.name()).class(css::part))
                        .child(
                            text(move || took(part)).class(css::took),
                        )
                        .child(text(part.says()).class(css::source))
                },
            ))
            .child(self.nodes())
    }

    /// The nodes something was done for, a row for those that are alike.
    fn nodes(self) -> Div {
        let more = Memo::new(move |_| {
            self.detail.with(|d| d.as_ref().map_or(0, |d| d.more))
        });
        let rows = Memo::new(move |_| {
            self.detail.with(|detail| {
                let rows = detail.iter().flat_map(|d| &d.rows);
                rows.map(|r| Rc::clone(&r.words)).collect::<Vec<_>>()
            })
        });
        let titles = ["Nodes"].into_iter().chain(WORK);
        div()
            .class(css::styles)
            .child(
                div()
                    .class([css::row, css::titles])
                    .child(div().class(css::what))
                    .children(
                        titles.map(|title| {
                            text(title).class(css::number)
                        }),
                    ),
            )
            .child(each(
                move || rows.get(),
                Rc::clone,
                move |words| self.row(words),
            ))
            .child(show(
                move || more.get() > 0,
                move || {
                    text(move || format!("and {} more", more.get()))
                        .class(css::source)
                },
            ))
    }

    /// The nodes that `words` are said of: how many there are, and how
    /// often each kind of work was done for them. All are pointed out
    /// while it is pointed at, and a click selects one after another.
    fn row(self, words: Rc<str>) -> Div {
        let Shared {
            hovered,
            alike,
            selected,
            ..
        } = self.shared;
        let found = {
            let words = Rc::clone(&words);
            Memo::new(move |_| {
                self.detail.with(|detail| {
                    let mut rows =
                        detail.iter().flat_map(|d| &d.rows);
                    rows.find(|row| row.words == words).cloned()
                })
            })
        };
        let of = move |f: fn(&Row) -> usize| {
            found.with(|row| row.as_ref().map_or(0, f))
        };
        let number = move |f: fn(&Row) -> usize| {
            text(move || match of(f) {
                0 => "–".to_owned(),
                count => count.to_string(),
            })
            .class(css::number)
        };
        let nodes = move || {
            found
                .with_untracked(|row| {
                    row.as_ref().map(|r| r.nodes.clone())
                })
                .unwrap_or_default()
        };
        div()
            .class(css::row)
            .class_if(
                move || {
                    let id = selected.get();
                    found.with(|row| {
                        let mut all =
                            row.iter().flat_map(|r| &r.nodes);
                        all.any(|node| Some(*node) == id)
                    })
                },
                css::selected,
            )
            .child(text(&*words).class([css::classes, css::what]))
            .child(number(|row| row.nodes.len()))
            .child(number(|row| row.done[0]))
            .child(number(|row| row.done[1]))
            .child(number(|row| row.done[2]))
            .on_click(move |_| {
                let nodes = nodes();
                let at = selected.get_untracked().and_then(|id| {
                    nodes.iter().position(|node| *node == id)
                });
                let next = at.map_or(0, |at| (at + 1) % nodes.len());
                selected.set(nodes.get(next).copied());
            })
            .on_pointer(move |_, event| match event {
                PointerEvent::Enter(_) => match &nodes()[..] {
                    // One can be told more of.
                    &[node] => hovered.set(Some(node)),
                    several => alike.set(several.to_vec()),
                },
                PointerEvent::Leave(_) => {
                    self.shared.set(hovered, None);
                    self.shared.set(alike, Vec::new());
                }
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
        let shows = Some((self.kept(), viewed, chosen));
        if self.drawn.get_untracked() == shows {
            return;
        }
        self.drawn.set(shows);
        // There may be room after the last.
        let viewed = viewed
            .map(View::frames)
            .zip(self.kept())
            .map(|((first, end), (_, last))| (first, end.min(last)));
        let top =
            viewed.map(|viewed| self.with_frames(viewed, Graph::top));
        self.shared.set(self.top, top.unwrap_or_default());
        // A frame doesn't change, so zooming and panning past those chosen
        // has nothing new to tell.
        let told_of =
            chosen.or(viewed).map(|range| (range, !self.is_held()));
        if self.told_of.get_untracked() != told_of {
            self.told_of.set(told_of);
            let detail = told_of.and_then(|(range, live)| {
                self.with_frames(range, |frames| {
                    Detail::of(frames, live)
                })
            });
            self.shared.set(self.detail, detail);
        }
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
        // The one before, if it never reached the window.
        self.keep_undrawn(None);
        let number = self.count.get_untracked() + 1;
        let frame = Frame::new(number, report, app);
        if self.is_told.get_untracked() {
            self.undrawn.set(Some(frame));
        } else {
            self.keep(frame);
        }
    }

    fn drew(&self, took: Duration) {
        self.shared.set(self.is_told, true);
        self.keep_undrawn(Some(took));
    }
}

fn ms(time: Duration) -> String {
    format!("{:.3} ms", time.as_secs_f64() * 1000.0)
}
