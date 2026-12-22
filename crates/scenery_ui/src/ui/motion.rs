//! Values that move on their own between frames: each a track, worked out
//! from when it started rather than stepped from the frame before, so the
//! frame rate changes nothing and a missed frame costs nothing.
//!
//! Only running tracks are kept, in one list: a frame walks just them,
//! and with none running it checks one length. A track that ends takes
//! its end value and leaves.

use std::time::Duration;

use kurbo::Vec2;

use super::Ui;
use crate::node::NodeId;

/// How long a glide takes: long enough for the eye to follow, short
/// enough not to fight a held key (zgui's).
pub(super) const GLIDE: Duration = Duration::from_millis(240);

/// What a track moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// How far what is in a node is scrolled, across.
    ScrollX,
    /// How far what is in a node is scrolled, down.
    ScrollY,
}

impl What {
    /// The scroll offset's axis that moves, along `x` or not.
    pub(super) const fn scroll(x: bool) -> Self {
        if x { Self::ScrollX } else { Self::ScrollY }
    }
}

/// How a track's value moves after it starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Segment {
    /// From `from` to rest on `to` over `seconds`, fast at first:
    /// `1 − (1 − t)³`, zgui's ease-out.
    Glide { from: f64, to: f64, seconds: f64 },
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

    /// The value and its speed a second, `time` seconds after the start.
    fn at(self, time: f64) -> (f64, f64) {
        match self {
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
            Self::Glide { seconds, .. } => seconds,
        }
    }

    /// Where it ends.
    pub(super) fn end(self) -> f64 {
        match self {
            Self::Glide { to, .. } => to,
        }
    }
}

/// A value moving on its own.
#[derive(Clone, Copy, Debug)]
struct Track {
    node: NodeId,
    what: What,
    segment: Segment,
    /// When it started; `None` until the first frame that shows it.
    start: Option<Duration>,
}

/// The tracks running.
#[derive(Debug, Default)]
pub(super) struct Motions {
    running: Vec<Track>,
}

impl Motions {
    /// Whether nothing moves.
    pub(super) fn is_idle(&self) -> bool {
        self.running.is_empty()
    }

    /// The track moving `what` of `node`, if one runs.
    fn find(&self, node: NodeId, what: What) -> Option<usize> {
        self.running
            .iter()
            .position(|t| t.node == node && t.what == what)
    }

    /// The segment moving `what` of `node`, if one runs.
    pub(super) fn segment(
        &self,
        node: NodeId,
        what: What,
    ) -> Option<Segment> {
        self.find(node, what).map(|i| self.running[i].segment)
    }

    /// The value and speed of `what` of `node` at `now`, if it moves.
    pub(super) fn sample(
        &self,
        node: NodeId,
        what: What,
        now: Duration,
    ) -> Option<(f64, f64)> {
        let track = &self.running[self.find(node, what)?];
        let time = track.start.map_or(0.0, |start| {
            now.saturating_sub(start).as_secs_f64()
        });
        Some(track.segment.at(time))
    }

    /// Moves `what` of `node` by `segment`, in place of what moved it,
    /// from `start`: the time it was sampled at to take over from a
    /// track, else (`None`) the next frame.
    pub(super) fn start(
        &mut self,
        node: NodeId,
        what: What,
        segment: Segment,
        start: Option<Duration>,
    ) {
        let track = Track {
            node,
            what,
            segment,
            start,
        };
        match self.find(node, what) {
            Some(i) => self.running[i] = track,
            None => self.running.push(track),
        }
    }

    /// Stops `what` of `node` where it is, if it moves.
    pub(super) fn stop(&mut self, node: NodeId, what: What) {
        if let Some(i) = self.find(node, what) {
            self.running.swap_remove(i);
        }
    }
}

impl Ui {
    /// Moves every running track to `now`, writing what it moves, and
    /// lets go of those that end.
    pub(super) fn animate(&mut self, now: Duration) {
        let mut i = 0;
        while i < self.motions.running.len() {
            let track = &mut self.motions.running[i];
            let start = *track.start.get_or_insert(now);
            let time = now.saturating_sub(start).as_secs_f64();
            let ended = time >= track.segment.seconds();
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
    fn write(&mut self, node: NodeId, what: What, value: f64) {
        let offset = self.scroll_offset(node).unwrap_or_default();
        let to = match what {
            What::ScrollX => Vec2::new(value, offset.y),
            What::ScrollY => Vec2::new(offset.x, value),
        };
        self.set_scroll(node, to);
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
    fn going_back_starts_afresh() {
        let glide = Segment::glide(50.0, 400.0, 0.0);
        assert_eq!(glide.seconds(), GLIDE.as_secs_f64());
        assert!(glide.at(0.0).1 < 0.0);
    }
}
