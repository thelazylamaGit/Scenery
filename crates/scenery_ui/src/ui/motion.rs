//! Values that move on their own between frames: each a track, worked out
//! from when it started rather than stepped from the frame before, so the
//! frame rate changes nothing and a missed frame costs nothing.
//!
//! Only running tracks are kept, in one list: a frame walks just them,
//! and with none running it checks one length. A track that ends takes
//! its end value and leaves.

use std::time::Duration;

use super::Ui;
#[cfg(feature = "devtools")]
use super::inspect::Motion;
use super::transition::Blend;
use crate::node::NodeId;
use crate::style::{AnimatedValue, BoxTransition, Easing, Property};

/// How long a glide takes: long enough for the eye to follow, short
/// enough not to fight a held key (zgui's).
pub(super) const GLIDE: Duration = Duration::from_millis(240);

/// How much of a coast's speed is left after a second: spent
/// exponentially, so a gentle flick and a hard one feel alike and go
/// different distances (zgui's rate).
const LEFT_AFTER_A_SECOND: f64 = 0.002;

/// Below this speed, in logical pixels a second, a coast has stopped: it
/// would move less than a pixel a frame.
const STOPPED: f64 = 1.0;

/// How fast a rubber band goes back: how many times a second the stretch
/// shrinks by a factor of e. AppKit's, measured from its own functions:
/// a stretch of `x` let go at `v` is `(x + THROWN·v·t)·e^(−BACK_RATE·t)`.
const BACK_RATE: f64 = 12.5;

/// How much of the speed an edge is let go or met at carries it on
/// past, as it springs back: AppKit's. 3,000 pixels a second from the
/// end goes about 27 past.
const THROWN: f64 = 0.31;

/// Within this many logical pixels of its end, and slower
/// than [`STILL`], an edge is back: under what the device grid shows.
const BACK: f64 = 0.25;

/// Slower than this, in logical pixels a second, an edge is still.
const STILL: f64 = 4.0;

/// What of a node a motion moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Moves {
    /// How far what is in a node is scrolled, across.
    ScrollX,
    /// How far what is in a node is scrolled, down.
    ScrollY,
    /// How far what is in a node shows past its ends, across.
    StretchX,
    /// How far what is in a node shows past its ends, down.
    StretchY,
    /// A property of its style.
    Property(Property),
    /// A property of a separately painted part of this node.
    Pseudo {
        /// Which part of the node.
        part: scenery_ui_style::PseudoElement,
        /// The property in the part's style.
        property: Property,
    },
}

/// How a motion moves what it does.
#[cfg(feature = "devtools")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MotionKind {
    /// To a new value of a property, as its CSS `transition` says.
    Transition,
    /// To an end over a time, as a wheel's notch scrolls.
    Glide,
    /// Slowing to a stop, as a flick let go does.
    Decay,
    /// As a spring to rest, as an edge pulled past its end does.
    Spring,
}

impl Moves {
    /// Whether it is a property that keeps a value until its transition
    /// ends, rather than having others in between. The style pass puts
    /// that value in place of the target, so most of what moves the
    /// others leaves these alone.
    pub(super) const fn is_held(self) -> bool {
        matches!(
            self,
            Self::Property(
                Property::Visibility
                    | Property::Display
                    | Property::Overlay
            )
        )
    }

    /// The scroll offset's axis that moves, along `x` or not.
    pub(super) const fn scroll(x: bool) -> Self {
        if x { Self::ScrollX } else { Self::ScrollY }
    }

    /// The stretch's axis that moves, along `x` or not.
    pub(super) const fn stretch(x: bool) -> Self {
        if x { Self::StretchX } else { Self::StretchY }
    }
}

/// How a track's value moves after it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Segment {
    /// From 0 to 1 over `seconds`, after `delay`, as `easing` goes: how
    /// far a [`Blend`] is.
    Tween {
        delay: f64,
        seconds: f64,
        easing: Easing,
    },
    /// From `from` to rest on `to` over `seconds`, fast at first:
    /// `1 − (1 − t)³`, zgui's ease-out.
    Glide { from: f64, to: f64, seconds: f64 },
    /// From `from` at `speed` a second, slowing exponentially, until it
    /// stops or reaches `end` after `seconds`.
    Decay {
        from: f64,
        speed: f64,
        seconds: f64,
        end: f64,
        /// Whether, meeting an end, it throws the edge on past it.
        thrown: bool,
    },
    /// An edge springing back to its end over `seconds`, from `stretch`
    /// past it, carried on by `push` a second: AppKit's rubber band.
    Spring {
        stretch: f64,
        push: f64,
        seconds: f64,
    },
}

/// How far an edge let go `stretch` past its end is after `time` seconds,
/// carried on by `push` a second, and its speed.
fn rubber_band(stretch: f64, push: f64, time: f64) -> (f64, f64) {
    let left = (-BACK_RATE * time).exp();
    let offset = (stretch + push * time) * left;
    (offset, push * left - BACK_RATE * offset)
}

/// How long it takes to be [`BACK`] and [`STILL`]; `None` if it is at the
/// start, or for what isn't finite.
fn time_to_rest(stretch: f64, push: f64) -> Option<f64> {
    /// Nothing anyone pulls takes this long, in seconds.
    const LONGEST: f64 = 3600.0;
    // This only ever falls, so it stays within its limit.
    let moves = |time: f64| {
        let (offset, speed) = rubber_band(stretch, push, time);
        offset.hypot(speed / BACK_RATE) > BACK.min(STILL / BACK_RATE)
    };
    if !moves(0.0) {
        return None;
    }
    let mut before = 0.0;
    let mut after = 1.0 / BACK_RATE;
    while moves(after) {
        before = after;
        after *= 2.0;
        if after > LONGEST {
            return None;
        }
    }
    // Closer than a nanosecond.
    while after - before > 1e-9 {
        let middle = f64::midpoint(before, after);
        if moves(middle) {
            before = middle;
        } else {
            after = middle;
        }
    }
    Some(after)
}

impl Segment {
    /// A glide from `value`, moving at `speed` a second, to `to`.
    ///
    /// It takes [`GLIDE`], unless that would slow what already moves
    /// toward `to`: then it starts at `speed` and arrives sooner, so a
    /// notch added to a glide never slows it, and nothing overshoots.
    pub(super) fn glide(value: f64, speed: f64, to: f64) -> Self {
        let distance = to - value;
        let mut seconds = GLIDE.as_secs_f64();
        // An ease-out starts at three times its mean speed.
        if speed * distance > 0.0 {
            seconds = seconds.min(3.0 * distance.abs() / speed.abs());
        }
        Self::Glide {
            from: value,
            to,
            seconds,
        }
    }

    /// A coast from `value` at `speed` a second, as far as it goes
    /// before it stops or reaches `low` or `high`, throwing the edge on
    /// past that if `thrown`; `None` if it wouldn't move.
    ///
    /// At the end it goes toward already, it is the edge's throw, if
    /// `thrown`: a [`Spring`](Self::Spring), which moves the stretch.
    pub(super) fn coast(
        value: f64,
        speed: f64,
        (low, high): (f64, f64),
        thrown: bool,
    ) -> Option<Self> {
        let rate = -LEFT_AFTER_A_SECOND.ln();
        let bound = if speed > 0.0 { high } else { low };
        if speed.abs() < STOPPED {
            return None;
        }
        if (bound - value) * speed <= 0.0 {
            // At the end it goes toward already.
            return thrown.then(|| Self::thrown(speed)).flatten();
        }
        // Until it is too slow to see: speed · e^(−rate·t) = STOPPED.
        let mut seconds = (speed.abs() / STOPPED).ln() / rate;
        let mut end =
            value + speed * (1.0 - (-rate * seconds).exp()) / rate;
        // It reaches the bound first if it would travel past it:
        // value + speed · (1 − e^(−rate·t)) / rate = bound.
        let left = 1.0 - rate * (bound - value) / speed;
        if (bound - value) / (end - value) < 1.0 && left > 0.0 {
            seconds = -left.ln() / rate;
            end = bound;
        }
        Some(Self::Decay {
            from: value,
            speed,
            seconds,
            end,
            thrown: thrown && end == bound,
        })
    }

    /// An edge let go `stretch` past its end, by fingers or a coast
    /// moving at `speed` a second, springing back to it; `None` if it is
    /// there and still.
    ///
    /// It falls back at once, rather than gathering speed, as AppKit's
    /// does. A speed back toward the end adds nothing: it would carry
    /// the content on past it, inward.
    pub(super) fn let_go(stretch: f64, speed: f64) -> Option<Self> {
        let out = if stretch * speed < 0.0 { 0.0 } else { speed };
        let push = THROWN * out;
        let seconds = time_to_rest(stretch, push)?;
        Some(Self::Spring {
            stretch,
            push,
            seconds,
        })
    }

    /// An edge's stretch thrown from its end at `speed` a second.
    pub(super) fn thrown(speed: f64) -> Option<Self> {
        Self::let_go(0.0, speed)
    }

    /// What it throws the edge into when it ends: a coast that meets an
    /// end throws the edge on past it.
    fn throws(self) -> Option<Self> {
        match self {
            Self::Decay {
                thrown: true,
                seconds,
                ..
            } => {
                let (_, speed) = self.at(seconds);
                Self::thrown(speed)
            }
            _ => None,
        }
    }

    #[cfg(feature = "devtools")]
    fn kind(self) -> MotionKind {
        match self {
            Self::Tween { .. } => MotionKind::Transition,
            Self::Glide { .. } => MotionKind::Glide,
            Self::Decay { .. } => MotionKind::Decay,
            Self::Spring { .. } => MotionKind::Spring,
        }
    }

    /// Whether it glides to where it ends.
    pub(super) const fn is_glide(self) -> bool {
        matches!(self, Self::Glide { .. })
    }

    /// The value and its speed a second, `time` seconds after the start.
    /// A tween's speed is left at none: CSS's take over from a value
    /// alone.
    fn at(self, time: f64) -> (f64, f64) {
        match self {
            Self::Tween {
                delay,
                seconds,
                easing,
            } => {
                let time = time - delay;
                // At its first value while it waits, even if its easing
                // would jump at once.
                let progress = if time < 0.0 {
                    0.0
                } else if time >= seconds {
                    1.0
                } else {
                    easing.sample(time / seconds)
                };
                (progress, 0.0)
            }
            Self::Decay { from, speed, .. } => {
                let rate = -LEFT_AFTER_A_SECOND.ln();
                let left = (-rate * time).exp();
                (from + speed * (1.0 - left) / rate, speed * left)
            }
            Self::Spring { seconds, .. } if time >= seconds => {
                (0.0, 0.0)
            }
            Self::Spring { stretch, push, .. } => {
                rubber_band(stretch, push, time.max(0.0))
            }
            Self::Glide { from, to, seconds } => {
                let left = 1.0 - (time / seconds).clamp(0.0, 1.0);
                let distance = to - from;
                (
                    from + distance * (1.0 - left * left * left),
                    3.0 * distance * left * left / seconds,
                )
            }
        }
    }

    /// How long after the start it ends, in seconds.
    fn seconds(self) -> f64 {
        match self {
            Self::Tween { delay, seconds, .. } => delay + seconds,
            Self::Glide { seconds, .. }
            | Self::Decay { seconds, .. }
            | Self::Spring { seconds, .. } => seconds,
        }
    }

    /// Where it ends.
    pub(super) fn end(self) -> f64 {
        match self {
            Self::Tween { .. } => 1.0,
            Self::Glide { to: end, .. } | Self::Decay { end, .. } => {
                end
            }
            Self::Spring { .. } => 0.0,
        }
    }
}

/// A value moving on its own.
#[derive(Clone, Debug)]
pub(super) struct Track {
    pub(super) node: NodeId,
    pub(super) what: Moves,
    pub(super) segment: Segment,
    /// When it started; `None` until the first frame that shows it.
    pub(super) start: Option<Duration>,
    /// What a tween moves between; `None` for the others, whose values
    /// are their segments' own.
    pub(super) blend: Option<Box<Blend>>,
}

impl Track {
    /// How long it has run at `now`, in seconds.
    fn time(&self, now: Duration) -> f64 {
        self.start.map_or(0.0, |start| {
            now.saturating_sub(start).as_secs_f64()
        })
    }

    /// How far a tween is at `now`.
    pub(super) fn progress(&self, now: Duration) -> f64 {
        self.segment.at(self.time(now)).0
    }

    /// The value a transition is at, at `now`; `None` for the others.
    pub(super) fn value(
        &self,
        now: Duration,
    ) -> Option<AnimatedValue> {
        let blend = self.blend.as_ref()?;
        Some(blend.at(self.progress(now)))
    }

    /// Whether it has ended at `now`.
    pub(super) fn is_over(&self, now: Duration) -> bool {
        self.time(now) >= self.segment.seconds()
    }

    /// When it first moves, if it waits for that at `now`.
    pub(super) fn waits(&self, now: Duration) -> Option<Duration> {
        match self.segment {
            Segment::Tween { delay, .. } if delay > 0.0 => {
                let begins =
                    self.start? + Duration::from_secs_f64(delay);
                (begins > now).then_some(begins)
            }
            _ => None,
        }
    }
}

/// The tracks running, and whether transitions may add to them.
#[derive(Debug, Default)]
pub(super) struct Motions {
    pub(super) running: Vec<Track>,
    /// Whether what changes in this frame changes at once.
    skips: bool,
}

impl Motions {
    /// The transitions to go by in this frame, of those a style has
    /// `listed`: none while they are skipped, as if it had
    /// `transition: none`. Whatever starts a transition asks this first.
    #[inline]
    pub(super) fn allowed<'a>(
        &self,
        listed: &'a [BoxTransition],
    ) -> &'a [BoxTransition] {
        if self.skips { &[] } else { listed }
    }

    /// Whether what changes in this frame changes at once.
    pub(super) fn skips(&self) -> bool {
        self.skips
    }

    /// Skips transitions until the [end](Self::end_skip) of the next
    /// frame.
    pub(super) fn skip(&mut self) {
        self.skips = true;
    }

    /// Allows transitions again, once a frame has shown what changed.
    #[inline]
    pub(super) fn end_skip(&mut self) {
        self.skips = false;
    }

    /// Whether nothing moves.
    pub(super) fn is_idle(&self) -> bool {
        self.running.is_empty()
    }

    /// The track moving `what` of `node`, if one runs.
    pub(super) fn find(
        &self,
        node: NodeId,
        what: Moves,
    ) -> Option<usize> {
        self.running
            .iter()
            .position(|t| t.node == node && t.what == what)
    }

    /// The segment moving `what` of `node`, if one runs.
    pub(super) fn segment(
        &self,
        node: NodeId,
        what: Moves,
    ) -> Option<Segment> {
        self.find(node, what).map(|i| self.running[i].segment)
    }

    /// The value and speed of `what` of `node` at `now`, if it moves.
    pub(super) fn sample(
        &self,
        node: NodeId,
        what: Moves,
        now: Duration,
    ) -> Option<(f64, f64)> {
        let track = &self.running[self.find(node, what)?];
        Some(track.segment.at(track.time(now)))
    }

    /// Moves `what` of `node` by `segment`, in place of what moved it,
    /// from `start`: the time it was sampled at to take over from a
    /// track, else (`None`) the next frame.
    pub(super) fn start(
        &mut self,
        node: NodeId,
        what: Moves,
        segment: Segment,
        start: Option<Duration>,
    ) {
        let track = Track {
            node,
            what,
            segment,
            start,
            blend: None,
        };
        match self.find(node, what) {
            Some(i) => self.running[i] = track,
            None => self.running.push(track),
        }
    }

    /// Every track, as it is at `now`.
    #[cfg(feature = "devtools")]
    pub(super) fn running(
        &self,
        now: Duration,
    ) -> impl Iterator<Item = Motion> + '_ {
        self.running.iter().map(move |track| {
            let segment = track.segment;
            let length = Duration::from_secs_f64(segment.seconds());
            let value = track.progress(now);
            let number = AnimatedValue::Number;
            let (from, to, value) = match &track.blend {
                Some(blend) => (
                    blend.from.clone(),
                    blend.to.clone(),
                    blend.at(value),
                ),
                None => (
                    number(segment.at(0.0).0),
                    number(segment.end()),
                    number(value),
                ),
            };
            Motion {
                node: track.node,
                moves: track.what,
                kind: segment.kind(),
                start: track.start,
                end: track.start.map(|start| start + length),
                from,
                to,
                value,
            }
        })
    }

    /// The value each transition of `node`'s own style is at in this
    /// frame, but for those [held](Moves::is_held).
    pub(super) fn moving(
        &self,
        node: NodeId,
    ) -> impl Iterator<Item = (Property, AnimatedValue)> + '_ {
        self.running.iter().filter_map(move |track| {
            let Moves::Property(property) = track.what else {
                return None;
            };
            let blend = track.blend.as_ref()?;
            (track.node == node && !track.what.is_held())
                .then(|| (property, blend.now.clone()))
        })
    }

    /// Takes along what moves `what` of `node`, an offset, as what it
    /// scrolls moved `by` in `now`'s frame. `ends` is how far it could go
    /// before and can now, if known; past that, a coast throws the edge
    /// on if `thrown`.
    ///
    /// What goes to either end still does, wherever that is now.
    #[cfg(feature = "reactive")]
    pub(super) fn hold(
        &mut self,
        node: NodeId,
        what: Moves,
        by: f64,
        ends: Option<(f64, f64)>,
        thrown: bool,
        now: Duration,
    ) {
        let Some(i) = self.find(node, what) else {
            return;
        };
        let track = &mut self.running[i];
        let (value, speed) = track.segment.at(track.time(now));
        match &mut track.segment {
            Segment::Glide { from, to, .. } => {
                *from += by;
                *to = match ends {
                    _ if *to <= 0.0 => 0.0,
                    Some((before, end)) if *to >= before - 0.01 => {
                        end
                    }
                    _ => *to + by,
                };
            }
            Segment::Decay { .. } => {
                let Some((_, end)) = ends else {
                    return;
                };
                // It goes on as fast, so from here it is the same coast.
                let ends = (0.0, end);
                match Segment::coast(value + by, speed, ends, thrown)
                {
                    Some(on @ Segment::Decay { .. }) => {
                        track.segment = on;
                        track.start = Some(now);
                    }
                    _ => {
                        self.running.swap_remove(i);
                    }
                }
            }
            Segment::Tween { .. } | Segment::Spring { .. } => {}
        }
    }

    /// Stops `what` of `node` where it is, if it moves.
    pub(super) fn stop(&mut self, node: NodeId, what: Moves) {
        if let Some(i) = self.find(node, what) {
            self.running.swap_remove(i);
        }
    }
}

impl Ui {
    /// When what moves next needs a frame; `None` if nothing does.
    pub(super) fn next_motion(&self) -> Option<Duration> {
        let now = self.clock.motion();
        let next = |track: &Track| track.waits(now).unwrap_or(now);
        let next = self.motions.running.iter().map(next).min()?;
        self.clock.due(next)
    }

    /// Moves every running track to the frame's time, writing what it
    /// moves, and lets go of those that end. Transitions wait for the
    /// style pass, which can turn them: [`show`](Self::show) moves those.
    pub(super) fn animate(&mut self) {
        let now = self.clock.motion();
        let mut i = 0;
        while i < self.motions.running.len() {
            let track = &mut self.motions.running[i];
            if track.blend.is_some() {
                i += 1;
                continue;
            }
            let start = *track.start.get_or_insert(now);
            let time = now.saturating_sub(start).as_secs_f64();
            let ended = time >= track.segment.seconds();
            if ended
                && let (Moves::ScrollX | Moves::ScrollY, Some(thrown)) =
                    (track.what, track.segment.throws())
            {
                // The edge goes on from when the coast met the end, later
                // in this walk.
                let x = track.what == Moves::ScrollX;
                let at = start
                    + Duration::from_secs_f64(
                        track.segment.seconds(),
                    );
                let edge = Track {
                    node: track.node,
                    what: Moves::stretch(x),
                    segment: thrown,
                    start: Some(at),
                    blend: None,
                };
                match self.motions.find(edge.node, edge.what) {
                    Some(j) => self.motions.running[j] = edge,
                    None => self.motions.running.push(edge),
                }
            }
            let track = &self.motions.running[i];
            let value = if ended {
                track.segment.end()
            } else {
                track.segment.at(time).0
            };
            let (node, what) = (track.node, track.what);
            if ended || !self.contains(node) {
                self.motions.running.swap_remove(i);
            } else {
                i += 1;
            }
            if self.contains(node) {
                self.write(node, what, value);
            }
        }
    }

    /// Sets `what` of `node` to `value`.
    fn write(&mut self, node: NodeId, what: Moves, value: f64) {
        let (x, scroll) = match what {
            Moves::ScrollX => (true, true),
            Moves::ScrollY => (false, true),
            Moves::StretchX => (true, false),
            Moves::StretchY => (false, false),
            // In what the node shows, by `show`.
            Moves::Property(_) | Moves::Pseudo { .. } => return,
        };
        let mut to = if scroll {
            self.scroll_offset(node).unwrap_or_default()
        } else {
            self.stretch(node)
        };
        if x {
            to.x = value
        } else {
            to.y = value
        }
        if scroll {
            self.set_scroll(node, to);
        } else {
            self.set_stretch(node, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_eases_out_to_rest() {
        let glide = Segment::glide(0.0, 0.0, 100.0);
        let seconds = GLIDE.as_secs_f64();
        assert_eq!(glide.at(0.0), (0.0, 3.0 * 100.0 / seconds));
        let (half, _) = glide.at(seconds / 2.0);
        assert!((half - 87.5).abs() < 1e-9, "{half}");
        assert_eq!(glide.at(seconds), (100.0, 0.0));
    }

    #[test]
    fn a_glide_added_to_never_slows_or_overshoots() {
        let first = Segment::glide(0.0, 0.0, 100.0);
        let (at, speed) = first.at(0.01);
        // Little left, moving fast: it arrives sooner, at the same speed.
        let near = Segment::glide(at, speed, 100.0);
        assert!(near.seconds() < GLIDE.as_secs_f64());
        assert!((near.at(0.0).1 - speed).abs() < 1e-9);
        // Far, moving slowly: it speeds up and takes the whole glide.
        let far = Segment::glide(at, speed, 1_000.0);
        assert_eq!(far.seconds(), GLIDE.as_secs_f64());
        assert!(far.at(0.0).1 > speed);
        for glide in [near, far] {
            let mut last = at;
            for step in 0..=24 {
                let (value, _) = glide.at(f64::from(step) * 0.01);
                assert!(value >= last && value <= glide.end());
                last = value;
            }
        }
    }

    #[test]
    fn a_coast_slows_and_stops_or_stops_at_an_end() {
        let free =
            Segment::coast(0.0, 1_000.0, (0.0, 1e9), false).unwrap();
        let (_, early) = free.at(0.1);
        let (_, late) = free.at(0.5);
        assert!(late < early && early < 1_000.0);
        // A thousand pixels a second goes about 160.
        let far = free.end();
        assert!(
            (far - 1_000.0 / 0.002f64.ln().abs()).abs() < 1.0,
            "{far}"
        );
        assert!((free.at(free.seconds()).0 - far).abs() < 1e-9);

        let stopped =
            Segment::coast(0.0, 1_000.0, (0.0, 50.0), false).unwrap();
        assert_eq!(stopped.end(), 50.0);
        assert!(stopped.seconds() < free.seconds());
        assert!(
            (stopped.at(stopped.seconds()).0 - 50.0).abs() < 1e-9
        );

        // Going nowhere, or already at the end it goes toward.
        assert_eq!(
            Segment::coast(0.0, 0.5, (0.0, 50.0), false),
            None
        );
        assert_eq!(
            Segment::coast(0.0, -300.0, (0.0, 50.0), false),
            None
        );
        let back =
            Segment::coast(40.0, -300.0, (0.0, 50.0), false).unwrap();
        assert!(back.end() < 40.0 && back.end() >= 0.0);
    }

    #[test]
    fn an_edge_let_go_moves_as_appkits() {
        // `_NSElasticDeltaForTimeDelta` on macOS 26.3, every 50 ms, from
        // a stretch and a speed out.
        for (stretch, speed, appkit) in [
            (100.0, 0.0, [100.0, 53.526, 28.650, 15.335, 8.208]),
            (0.0, 1000.0, [0.0, 8.297, 8.882, 7.131, 5.089]),
        ] {
            let edge = Segment::let_go(stretch, speed).unwrap();
            for (i, expected) in appkit.into_iter().enumerate() {
                let (at, _) = edge.at(i as f64 * 0.05);
                assert!(
                    (at - expected).abs() < 0.001,
                    "{at}, not {expected}"
                );
            }
        }
        // Moving back already, it doesn't go on in past its end.
        let edge = Segment::let_go(10.0, -5000.0).unwrap();
        assert!(
            (0..50).all(|i| edge.at(f64::from(i) * 0.01).0 >= 0.0)
        );
    }

    #[test]
    fn a_coast_thrown_at_an_end_runs_past_and_springs_back() {
        let coast =
            Segment::coast(0.0, 3_000.0, (0.0, 50.0), true).unwrap();
        assert_eq!(coast.end(), 50.0);
        let spring = coast.throws().unwrap();
        let mut furthest: f64 = 0.0;
        for step in 0..100 {
            furthest =
                furthest.max(spring.at(f64::from(step) * 0.005).0);
        }
        // Past by about what AppKit's band takes it, then back.
        assert!(furthest > 5.0 && furthest < 40.0, "{furthest}");
        assert_eq!(spring.end(), 0.0);
        let (back, speed) = spring.at(spring.seconds());
        assert!(back.abs() <= BACK && speed.abs() <= STILL);
        // Not thrown, it stops at the end.
        let held =
            Segment::coast(0.0, 3_000.0, (0.0, 50.0), false).unwrap();
        assert_eq!(held.throws(), None);
        // At the end already, thrown, it springs at once.
        assert!(matches!(
            Segment::coast(50.0, 900.0, (0.0, 50.0), true),
            Some(Segment::Spring { .. })
        ));
    }

    #[test]
    fn going_back_starts_afresh() {
        let glide = Segment::glide(50.0, 400.0, 0.0);
        assert_eq!(glide.seconds(), GLIDE.as_secs_f64());
        assert!(glide.at(0.0).1 < 0.0);
    }
}
