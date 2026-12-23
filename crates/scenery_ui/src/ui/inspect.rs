//! Looking into a [`Ui`] as it runs: what moves, and what a frame did.
//! What the inspector's messages are answered from, and tests ask.

use std::collections::HashSet;
use std::time::Duration;

use super::Ui;
pub use super::motion::{MotionKind, Moves};
use crate::node::NodeId;
use crate::style::AnimatedValue;

/// A value a [`Ui`] is moving on its own, from [`Ui::motions`].
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// The node it is of.
    pub node: NodeId,
    /// What of the node it moves.
    pub moves: Moves,
    /// How it moves it.
    pub kind: MotionKind,
    /// When it started, a transition's delay included; `None` until the
    /// first frame that shows it. On the clock of [`Ui::motion_time`], as
    /// is `end`.
    pub start: Option<Duration>,
    /// When it ends, if nothing stops it before.
    pub end: Option<Duration>,
    /// The value it started from.
    pub from: AnimatedValue,
    /// The value it ends on.
    pub to: AnimatedValue,
    /// The value in the last frame.
    pub value: AnimatedValue,
}

/// What a frame did, from [`Ui::frame_cost`]: the nodes each pass did
/// again, each once, in the order they were done.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameCost {
    /// The nodes whose styles were worked out again.
    pub restyled: Vec<NodeId>,
    /// The nodes laid out again, whether or not they moved.
    pub laid_out: Vec<NodeId>,
    /// The nodes whose drawing was recorded again.
    pub recorded: Vec<NodeId>,
}

impl FrameCost {
    /// Starts counting another frame's.
    pub(super) fn clear(&mut self) {
        self.restyled.clear();
        self.laid_out.clear();
        self.recorded.clear();
    }

    /// Lists each node once: a frame may do one again after its input
    /// settles.
    pub(super) fn finish(&mut self) {
        let mut seen = HashSet::new();
        for list in [
            &mut self.restyled,
            &mut self.laid_out,
            &mut self.recorded,
        ] {
            seen.clear();
            list.retain(|&id| seen.insert(id));
        }
    }
}

impl Ui {
    /// Everything the UI is moving on its own: properties on their way to
    /// a new value, what scrolls on, and edges springing back. Movies keep their own time, and aren't here.
    pub fn motions(&self) -> impl Iterator<Item = Motion> + '_ {
        self.motions.running(self.clock.motion())
    }

    /// The motion of what `moves` names of `id`, if it is moving.
    #[must_use]
    pub fn motion(&self, id: NodeId, moves: Moves) -> Option<Motion> {
        self.motions().find(|m| m.node == id && m.moves == moves)
    }

    /// The time [`motions`](Self::motions) are at: the last frame's, as
    /// [`set_motion_rate`](Self::set_motion_rate) has it pass.
    #[must_use]
    pub fn motion_time(&self) -> Duration {
        self.clock.motion()
    }

    /// What the last [`frame`](Self::frame) did.
    #[must_use]
    pub fn frame_cost(&self) -> &FrameCost {
        &self.cost
    }
}
