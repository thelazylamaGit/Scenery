//! [`PathRuns`]: the stretches of a frame `vello_gpu` draws, each kept
//! from one frame to the next and prepared again only when it changes.

use scenery_render::DisplayList;
use scenery_render_vello_gpu::{Painting, RenderError, Renderer};

/// A run as it was last drawn.
#[derive(Debug)]
struct Kept {
    /// Its paths, prepared for the GPU.
    painting: Painting,
    /// What was painted, to tell whether the run has changed.
    list: DisplayList,
}

/// The runs of the last frame, in drawing order.
///
/// `vello_gpu` prepares a path on the CPU when it's painted, which is most
/// of what a run costs, and keeps the result until it's reset. So each run
/// has a painting of its own, reset and painted again only if the run
/// isn't what it was a frame ago. One change prepares its whole run
/// again: `vello_gpu` can't replace a single path.
#[derive(Debug, Default)]
pub(crate) struct PathRuns {
    runs: Vec<Kept>,
    /// The run being drawn, recorded to compare with the one kept.
    incoming: DisplayList,
    /// How many runs the frame has drawn, and how many of them were
    /// drawn as they were kept.
    drawn: usize,
    reused: usize,
}

impl PathRuns {
    /// Starts a frame.
    pub fn begin(&mut self) {
        self.drawn = 0;
        self.reused = 0;
    }

    /// Draws the run `record` records, in `size` pixels, with `renderer`:
    /// paints it if it has changed, then calls `draw`.
    pub fn draw(
        &mut self,
        size: (u16, u16),
        renderer: &mut Renderer,
        record: impl FnOnce(&mut DisplayList),
        draw: impl FnOnce(&mut Renderer) -> Result<(), RenderError>,
    ) -> Result<(), RenderError> {
        self.incoming.clear();
        record(&mut self.incoming);
        let new = || Kept {
            painting: Painting::new(size.0, size.1),
            list: DisplayList::new(),
        };
        if self.drawn == self.runs.len() {
            self.runs.push(new());
        }
        let kept = &mut self.runs[self.drawn];
        self.drawn += 1;
        renderer.swap_painting(&mut kept.painting);
        let resized = (renderer.width(), renderer.height()) != size;
        if resized || kept.list != self.incoming {
            if resized {
                renderer.resize(size.0, size.1);
            } else {
                renderer.reset();
            }
            self.incoming.replay(renderer);
            std::mem::swap(&mut kept.list, &mut self.incoming);
        } else {
            self.reused += 1;
        }
        let drawn = draw(renderer);
        // Back to its run, even if drawing failed.
        renderer.swap_painting(&mut kept.painting);
        drawn
    }

    /// Ends a frame, forgetting the runs the last one had and this one
    /// didn't.
    pub fn end(&mut self) {
        self.runs.truncate(self.drawn);
    }

    /// How many of the frame's runs were drawn as they were kept.
    pub fn reused(&self) -> usize {
        self.reused
    }
}
