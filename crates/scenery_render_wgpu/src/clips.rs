//! [`Clips`]: the frame's clip chains, as the planner meets them.
//!
//! A display list clips with push and pop markers around a stretch of
//! items, but layering reorders items, so each item instead carries the
//! chain of clips open around it. A chain of clips that are all aligned
//! with the screen is one rectangle: an entry in the table the shape
//! pipeline tests each pixel against. Any other chain (a turned clip) can
//! only be drawn by Vello, so its items go to Vello, which pushes the
//! chain's layers around them.

use std::ops::Range;

use kurbo::{Affine, Rect};

/// A chain no clip is open in: chain 0, table entry 0.
pub(crate) const UNCLIPPED: u32 = 0;

/// Everything open around an item.
#[derive(Debug, Clone)]
pub(crate) struct Chain {
    /// The screen box nothing in the chain draws outside: exact when the
    /// chain has a table entry, a bounding box otherwise.
    pub bounds: Rect,
    /// Its entry in the shape pipeline's clip table, if every clip in it is
    /// aligned with the screen.
    pub entry: Option<u16>,
    /// What Vello pushes for it, outermost first: a range of
    /// [`Clips::layers`].
    layers: Range<u32>,
    /// The chain this one was opened in.
    parent: u32,
}

/// The clip chains of one frame and the shape pipeline's table of them.
/// Rebuilt every frame; it keeps its allocations.
#[derive(Debug)]
pub(crate) struct Clips {
    chains: Vec<Chain>,
    /// Every chain's Vello layers: a transform and a rectangle each.
    layers: Vec<(Affine, Rect)>,
    /// Per entry, a screen rectangle `[x0, y0, x1, y1]` in pixels.
    table: Vec<[f32; 4]>,
    /// The chain items are in now.
    current: u32,
}

impl Default for Clips {
    fn default() -> Self {
        let mut clips = Self {
            chains: Vec::new(),
            layers: Vec::new(),
            table: Vec::new(),
            current: UNCLIPPED,
        };
        clips.reset();
        clips
    }
}

/// Whether `transform` keeps a rectangle a rectangle on screen: no turn
/// other than a quarter turn, and no skew.
fn aligned(transform: Affine) -> bool {
    let [a, b, c, d, ..] = transform.as_coeffs();
    (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0)
}

impl Clips {
    /// Forgets every chain but the unclipped one.
    pub fn reset(&mut self) {
        self.chains.clear();
        self.layers.clear();
        self.table.clear();
        self.current = UNCLIPPED;
        let everywhere = Rect::new(
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        );
        self.chains.push(Chain {
            bounds: everywhere,
            entry: Some(0),
            layers: 0..0,
            parent: UNCLIPPED,
        });
        // Far past any target, but finite, so the shader's arithmetic
        // stays exact.
        self.table.push([-1e9, -1e9, 1e9, 1e9]);
    }

    /// Opens a clip to `shape` drawn through `transform` inside the
    /// current chain.
    pub fn push(&mut self, transform: Affine, shape: Rect) {
        let parent = self.current;
        let outer = &self.chains[parent as usize];
        let bounds = outer
            .bounds
            .intersect(transform.transform_rect_bbox(shape));
        let start = self.layers.len();
        let entry = match outer.entry {
            Some(_) if aligned(transform) => {
                u16::try_from(self.table.len()).ok()
            }
            _ => None,
        };
        if entry.is_some() {
            self.table.push(table_rect(bounds));
            // The whole chain is one rectangle on screen.
            self.layers.push((Affine::IDENTITY, bounds));
        } else {
            let outer = outer.layers.clone();
            self.layers.extend_from_within(
                outer.start as usize..outer.end as usize,
            );
            self.layers.push((transform, shape));
        }
        self.chains.push(Chain {
            bounds,
            entry,
            layers: index(start)..index(self.layers.len()),
            parent,
        });
        self.current = index(self.chains.len() - 1);
    }

    /// Closes the innermost clip. A pop with none open is ignored.
    pub fn pop(&mut self) {
        self.current = self.chains[self.current as usize].parent;
    }

    /// The chain items are in now, and its index.
    pub fn current(&self) -> (u32, &Chain) {
        (self.current, &self.chains[self.current as usize])
    }

    /// What Vello pushes for chain `chain`, outermost first.
    pub fn layers(&self, chain: u32) -> &[(Affine, Rect)] {
        let range = &self.chains[chain as usize].layers;
        &self.layers[range.start as usize..range.end as usize]
    }

    /// The shape pipeline's clip table: never empty, entry 0 clips
    /// nothing.
    pub fn table(&self) -> &[[f32; 4]] {
        &self.table
    }
}

fn index(len: usize) -> u32 {
    u32::try_from(len).expect("a frame holds under 2^32 clips")
}

/// `rect` as the table stores it.
fn table_rect(rect: Rect) -> [f32; 4] {
    [rect.x0, rect.y0, rect.x1, rect.y1].map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_clips_nest_into_one_rectangle() {
        let mut clips = Clips::default();
        clips.push(
            Affine::translate((10.0, 0.0)),
            Rect::new(0.0, 0.0, 100.0, 50.0),
        );
        clips.push(
            Affine::scale(2.0),
            Rect::new(20.0, 10.0, 200.0, 100.0),
        );
        let (inner, chain) = clips.current();
        assert_eq!(chain.bounds, Rect::new(40.0, 20.0, 110.0, 50.0));
        assert_eq!(chain.entry, Some(2));
        assert_eq!(clips.table()[2], [40.0, 20.0, 110.0, 50.0]);
        assert_eq!(
            clips.layers(inner),
            [(Affine::IDENTITY, chain.bounds)]
        );
        clips.pop();
        clips.pop();
        clips.pop();
        assert_eq!(clips.current().0, UNCLIPPED);
    }

    #[test]
    fn a_turned_clip_keeps_its_layers_for_vello() {
        let mut clips = Clips::default();
        let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let turned = Affine::rotate(0.3);
        let shape = Rect::new(0.0, 0.0, 50.0, 50.0);
        clips.push(Affine::IDENTITY, outer);
        clips.push(turned, shape);
        let (id, chain) = clips.current();
        assert_eq!(chain.entry, None);
        assert_eq!(
            clips.layers(id),
            [(Affine::IDENTITY, outer), (turned, shape)]
        );
        // Anything opened inside it is Vello's too.
        clips.push(Affine::IDENTITY, outer);
        assert_eq!(clips.current().1.entry, None);
    }
}
