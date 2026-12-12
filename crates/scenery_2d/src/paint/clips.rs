//! [`Clips`]: the clips and masks around each object, opened and closed
//! as painting walks the drawing order.

use kurbo::Affine;
use scenery_render::{ClipShape, Sink};

use super::shapes::FLIP_Y;
use crate::World;
use crate::clip::Area;
use crate::world::ClipSpan;

/// The world's clips and masks for one frame, and those open around the
/// object being painted. Kept by the painter for its allocations.
#[derive(Debug, Default)]
pub(super) struct Clips {
    /// Every clip, ordered by where it starts.
    spans: Vec<ClipSpan>,
    /// The next of `spans` to reach.
    next: usize,
    /// Where each open clip or mask ends, and whether it's a mask,
    /// innermost last.
    open: Vec<(usize, bool)>,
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
        if !self.spans.is_empty() {
            self.walk(position, screen, sink);
        }
    }

    /// [`reach`](Self::reach) once the world has clips or masks: out of
    /// line, so painting a world with none keeps the per-object loop as
    /// small as it was without them.
    #[inline(never)]
    fn walk(
        &mut self,
        position: usize,
        screen: Affine,
        sink: &mut impl Sink,
    ) {
        while let Some(&(end, mask)) = self.open.last()
            && end <= position
        {
            self.open.pop();
            close(mask, sink);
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
                    Area::Mask(mask) => sink.push_mask(world, *mask),
                }
                self.open.push((
                    span.positions.end,
                    matches!(span.area, Area::Mask(_)),
                ));
            }
        }
    }

    /// Closes every clip and mask still open, at the end of a frame.
    pub fn finish(&mut self, sink: &mut impl Sink) {
        while let Some((_, mask)) = self.open.pop() {
            close(mask, sink);
        }
    }
}

/// Closes a mask if `mask`, otherwise a clip.
fn close(mask: bool, sink: &mut impl Sink) {
    if mask {
        sink.pop_mask();
    } else {
        sink.pop_clip();
    }
}
