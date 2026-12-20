//! [`Layers`]: which layer each item is drawn in, so content that doesn't
//! overlap shares a run.
//!
//! An item must be drawn after every earlier item it overlaps. Within one
//! pipeline a single draw keeps that order, so an overlap only needs the
//! same layer or a later one; across pipelines it needs a later layer. Items
//! in one layer then never overlap across pipelines, and each layer can be
//! drawn as one Vello run and one shape run.

use kurbo::Rect;

/// The two ways an item is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pipeline {
    Shapes = 0,
    Vello = 1,
}

impl Pipeline {
    fn other(self) -> Self {
        match self {
            Pipeline::Shapes => Pipeline::Vello,
            Pipeline::Vello => Pipeline::Shapes,
        }
    }
}

/// Cell size of the overlap grid, in pixels. Coarser cells cost less per
/// item but separate items that only share a cell; neither is ever wrong.
const CELL: u32 = 32;

/// Items touching more cells than this are treated as covering the whole
/// frame, so each costs constant time instead of a pass over its cells
/// (500 curves spanning a 1080p frame were over a million cell visits). It
/// only makes them more cautious: they rarely miss much of the frame.
const LARGE: usize = 256;

/// Places items in layers by overlap, tracking per grid cell the highest
/// layer each pipeline has drawn there.
#[derive(Debug, Default)]
pub(crate) struct Layers {
    columns: usize,
    rows: usize,
    /// Per cell and pipeline, one more than the highest layer drawn there;
    /// zero when nothing is.
    cells: Vec<[u32; 2]>,
    /// The same for every item placed so far, anywhere: what a large item
    /// must come after.
    anywhere: [u32; 2],
    /// The same for large items, and for every item before the last
    /// [split](Self::split): what every later item must come after.
    large: [u32; 2],
}

/// The layer an item drawn by `pipeline` must be in to come after what
/// `drawn` records: one more than the highest layer per pipeline, zero
/// when nothing is.
fn after(drawn: [u32; 2], pipeline: Pipeline) -> u32 {
    let same = drawn[pipeline as usize].saturating_sub(1);
    let after_other = drawn[pipeline.other() as usize];
    same.max(after_other)
}

fn record(drawn: &mut [u32; 2], pipeline: Pipeline, layer: u32) {
    let slot = &mut drawn[pipeline as usize];
    *slot = (*slot).max(layer + 1);
}

impl Layers {
    /// Forgets every item, for a frame `width` × `height` pixels.
    pub fn reset(&mut self, width: u32, height: u32) {
        self.columns = width.div_ceil(CELL).max(1) as usize;
        self.rows = height.div_ceil(CELL).max(1) as usize;
        self.cells.clear();
        self.cells.resize(self.columns * self.rows, [0; 2]);
        self.anywhere = [0; 2];
        self.large = [0; 2];
    }

    /// The layer an item drawn by `pipeline` over `bounds` (pixels, already
    /// clipped to the frame) goes in, after every item placed before it.
    pub fn place(&mut self, bounds: Rect, pipeline: Pipeline) -> u32 {
        let (columns, rows) = self.covered(bounds);
        if columns.len() * rows.len() > LARGE {
            let layer = after(self.anywhere, pipeline);
            record(&mut self.large, pipeline, layer);
            record(&mut self.anywhere, pipeline, layer);
            return layer;
        }
        let mut layer = after(self.large, pipeline);
        for row in rows.clone() {
            for column in columns.clone() {
                let cell = self.cells[row * self.columns + column];
                layer = layer.max(after(cell, pipeline));
            }
        }
        for row in rows {
            for column in columns.clone() {
                record(
                    &mut self.cells[row * self.columns + column],
                    pipeline,
                    layer,
                );
            }
        }
        record(&mut self.anywhere, pipeline, layer);
        layer
    }

    /// Has every later item go in a layer after those placed so far.
    pub fn split(&mut self) {
        let [shapes, vello] = self.anywhere;
        self.anywhere = [shapes.max(vello); 2];
        self.large = self.anywhere;
    }

    /// The columns and rows of the cells `bounds` touches.
    fn covered(
        &self,
        bounds: Rect,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        // The cast can't wrap: the value is never negative after `max`, and
        // `as` saturates (NaN gives 0). `min` keeps far edges in the grid.
        let cell = |value: f64, count: usize| {
            ((value / f64::from(CELL)).floor().max(0.0) as usize)
                .min(count - 1)
        };
        let columns = cell(bounds.x0, self.columns)
            ..cell(bounds.x1, self.columns) + 1;
        let rows = cell(bounds.y0, self.rows)
            ..cell(bounds.y1, self.rows) + 1;
        (columns, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Layers {
        let mut layers = Layers::default();
        layers.reset(320, 200);
        layers
    }

    const LEFT: Rect = Rect::new(0.0, 0.0, 40.0, 40.0);
    const RIGHT: Rect = Rect::new(200.0, 100.0, 260.0, 160.0);

    #[test]
    fn content_that_doesnt_overlap_shares_the_first_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 0);
        assert_eq!(layers.place(RIGHT, Pipeline::Vello), 0);
        assert_eq!(layers.place(RIGHT, Pipeline::Vello), 0);
    }

    #[test]
    fn overlapping_another_pipeline_moves_to_a_later_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 0);
        assert_eq!(layers.place(LEFT, Pipeline::Vello), 1);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 2);
        // Something elsewhere is unaffected.
        assert_eq!(layers.place(RIGHT, Pipeline::Shapes), 0);
    }

    const WHOLE: Rect = Rect::new(0.0, 0.0, 320.0, 200.0);

    #[test]
    fn a_large_item_comes_after_everything_before_it() {
        let mut layers = layers();
        assert_eq!(layers.place(RIGHT, Pipeline::Shapes), 0);
        // Far from the shape, but large: taken to cover it.
        assert_eq!(layers.place(WHOLE, Pipeline::Vello), 1);
        // Large items of one pipeline share a layer.
        assert_eq!(layers.place(WHOLE, Pipeline::Vello), 1);
    }

    #[test]
    fn everything_after_a_large_item_comes_after_it() {
        let mut layers = layers();
        assert_eq!(layers.place(WHOLE, Pipeline::Vello), 0);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 1);
        assert_eq!(layers.place(RIGHT, Pipeline::Vello), 0);
    }

    #[test]
    fn overlapping_the_same_pipeline_keeps_the_layer() {
        let mut layers = layers();
        assert_eq!(layers.place(LEFT, Pipeline::Vello), 0);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 1);
        assert_eq!(layers.place(LEFT, Pipeline::Shapes), 1);
    }
}
