//! What a frame did: the passes it ran, how long each took, and the nodes
//! they did again. Collected only while something asks.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::{Duration, Instant};

use kurbo::Rect;

use super::inspect::{Area, Short};
use super::{Ui, WindowId};
use crate::node::NodeId;

/// A part of a [`Ui::frame`], in the order they run. Those from
/// [`Style`](Self::Style) to [`DrawList`](Self::DrawList) run again in the
/// same frame if the rest changes something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Pass {
    /// Moving what scrolls and types on, reading stylesheets again, and
    /// running what follows signals.
    Update,
    /// Working out the styles that changed: which rules apply, and what
    /// they come to.
    Style,
    /// Working out what nodes on their way to another style show.
    Animate,
    /// Laying out what changed size or content.
    Layout,
    /// Placing in their windows the nodes that moved.
    Position,
    /// Writing down what changed nodes draw. Nothing is drawn yet.
    DrawList,
    /// The rest: finding what is under pointers now, scrollbars,
    /// accessibility, and dropping what was removed.
    Other,
}

impl Pass {
    /// What it is called, in words.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Update => "Update",
            Self::Style => "Style",
            Self::Animate => "Animate",
            Self::Layout => "Layout",
            Self::Position => "Position",
            Self::DrawList => "Draw list",
            Self::Other => "Other",
        }
    }
}

/// What a frame did, from [`Ui::frame_report`]. Each node is listed once
/// for a kind of work, in the order it was done.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FrameReport {
    /// The moment the frame was for.
    pub at: Duration,
    /// Each pass as it ran, and how long it took: together, the whole
    /// frame.
    pub passes: Vec<(Pass, Duration)>,
    /// The nodes whose styles were worked out again.
    pub restyled: Vec<NodeId>,
    /// The nodes laid out again, whether or not they moved.
    pub laid_out: Vec<NodeId>,
    /// The nodes whose drawing was recorded again.
    pub recorded: Vec<NodeId>,
    /// The areas of each window to draw again, in logical pixels, for
    /// those with any.
    pub damage: Vec<(WindowId, Vec<Rect>)>,
}

impl FrameReport {
    /// How long the frame took, without painting.
    #[must_use]
    pub fn took(&self) -> Duration {
        self.passes.iter().map(|(_, took)| took).sum()
    }

    /// Whether no node was styled, laid out or recorded again. Something
    /// may still have moved, as what scrolls does.
    #[must_use]
    pub fn did_nothing_again(&self) -> bool {
        self.restyled.is_empty()
            && self.laid_out.is_empty()
            && self.recorded.is_empty()
    }
}

/// A line for the frame, then one for each pass and each kind of work.
impl fmt::Display for FrameReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let (took, at) = (ms(self.took()), ms(self.at));
        writeln!(f, "frame at {at:.1} ms took {took:.3} ms")?;
        for (pass, took) in &self.passes {
            let name = pass.name().to_lowercase();
            writeln!(f, "  {name:<9} {:.3} ms", ms(*took))?;
        }
        for (name, nodes) in [
            ("restyled", &self.restyled),
            ("laid out", &self.laid_out),
            ("recorded", &self.recorded),
        ] {
            write!(f, "  {name} {}", nodes.len())?;
            for (index, node) in nodes.iter().enumerate() {
                let before = if index == 0 { ": " } else { ", " };
                write!(f, "{before}{}", Short(*node))?;
            }
            writeln!(f)?;
        }
        for (window, areas) in &self.damage {
            write!(f, "  damaged in {}:", Short(window.0))?;
            for area in areas {
                write!(f, " {};", Area(*area))?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

/// Collects a [`FrameReport`] as a frame runs.
pub(super) struct Reporter {
    pub(super) report: FrameReport,
    /// How often each node was recorded since this was made.
    pub(super) recorded: HashMap<NodeId, u32>,
    /// When the pass before ended.
    lap: Instant,
}

impl Reporter {
    fn new() -> Self {
        Self {
            report: FrameReport::default(),
            recorded: HashMap::new(),

            lap: Instant::now(),
        }
    }

    /// Starts on another frame.
    pub(super) fn begin(&mut self, at: Duration) {
        let FrameReport {
            passes,
            restyled,
            laid_out,
            recorded,
            damage,
            at: moment,
        } = &mut self.report;
        *moment = at;
        passes.clear();
        for list in [restyled, laid_out, recorded] {
            list.clear();
        }
        damage.clear();
        self.lap = Instant::now();
    }

    /// Notes that `pass` ended.
    pub(super) fn passed(&mut self, pass: Pass) {
        let now = Instant::now();
        self.report.passes.push((pass, now - self.lap));
        self.lap = now;
    }

    /// Lists each node once: a frame may do one again after its input
    /// settles.
    fn finish(&mut self) {
        let mut seen = HashSet::new();
        for list in [
            &mut self.report.restyled,
            &mut self.report.laid_out,
            &mut self.report.recorded,
        ] {
            seen.clear();
            list.retain(|&id| seen.insert(id));
        }
        for &id in &self.report.recorded {
            *self.recorded.entry(id).or_default() += 1;
        }
    }
}

impl Ui {
    /// Has each [`frame`](Self::frame) from now on collect what it does,
    /// or stop, for [`frame_report`](Self::frame_report). Off until asked
    /// for, when a frame only checks that it is.
    pub fn report_frames(&mut self, on: bool) {
        if !on {
            self.reporter = None;
        } else if self.reporter.is_none() {
            self.reporter = Some(Box::new(Reporter::new()));
        }
    }

    /// What the last [`frame`](Self::frame) did; `None` unless
    /// [`report_frames`](Self::report_frames) asked for it, and empty
    /// until one has run since.
    #[must_use]
    pub fn frame_report(&self) -> Option<&FrameReport> {
        self.reporter.as_ref().map(|reporter| &reporter.report)
    }

    /// Ends the frame's report.
    pub(super) fn finish_report(&mut self) {
        let Some(reporter) = &mut self.reporter else {
            return;
        };
        reporter.passed(Pass::Other);
        for window in &self.windows {
            if !window.damage.is_empty() {
                let areas = window.damage.rects().to_vec();
                let id = WindowId(window.content);
                reporter.report.damage.push((id, areas));
            }
        }
        reporter.finish();
        // Not more than there are nodes, however many come and go.
        let nodes = &self.nodes;
        if reporter.recorded.len() > 2 * nodes.len() {
            reporter.recorded.retain(|id, _| nodes.contains(id.0));
        }
    }
}
