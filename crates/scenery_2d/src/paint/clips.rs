//! [`Clips`]: the clips around each object, opened and closed as painting
//! walks the drawing order.

use kurbo::Affine;
use scenery_render::{ClipShape, Sink};

use super::shapes::FLIP_Y;
use crate::World;
use crate::clip::Area;
use crate::world::ClipSpan;

/// The world's clips for one frame, and those open around the object
/// being painted. Kept by the painter for its allocations.
#[derive(Debug, Default)]
pub(super) struct Clips {
    /// Every clip, ordered by where it starts.
    spans: Vec<ClipSpan>,
    /// The next of `spans` to reach.
    next: usize,
    /// Where each open clip ends, innermost last.
    open: Vec<usize>,
}

impl Clips {
    /// Starts a frame of `world`, with no clip open.
    pub fn start(&mut self, world: &World) {
        world.clip_spans(&mut self.spans);
        self.next = 0;
        self.open.clear();
    }

    /// Closes the clips that end before `position` and opens those that
    /// cover it, so exactly the clips around the object there are open.
    /// Positions must come in increasing order.
    #[inline]
    pub fn reach(
        &mut self,
        position: usize,
        screen: Affine,
        sink: &mut impl Sink,
    ) {
        if self.spans.is_empty() {
            return;
        }
        while self.open.last().is_some_and(|&end| end <= position) {
            self.open.pop();
            sink.pop_clip();
        }
        while let Some(span) = self.spans.get(self.next)
            && span.positions.start <= position
        {
            self.next += 1;
            // A clip whose subtree has nothing left to paint is skipped;
            // spans nest, so the one opened last always ends first.
            if position < span.positions.end {
                let world = screen * span.world;
                match &span.area {
                    Area::RoundedRect(rect) => sink.push_clip(
                        world,
                        ClipShape::RoundedRect(*rect),
                    ),
                    Area::Path(path) => {
                        sink.push_clip(
                            world * FLIP_Y,
                            ClipShape::Path(path),
                        );
                    }
                }
                self.open.push(span.positions.end);
            }
        }
    }

    /// Closes every clip still open, at the end of a frame.
    pub fn finish(&mut self, sink: &mut impl Sink) {
        for _ in self.open.drain(..) {
            sink.pop_clip();
        }
    }
}
