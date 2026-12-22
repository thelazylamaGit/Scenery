//! The coordinate spaces nodes are placed in.
//!
//! Each window is one, with its origin at its top-left. A node that
//! scrolls makes another for what is in it, moved by how far it is
//! scrolled: scrolling changes that one shift, and no node's place.

use kurbo::Vec2;

use crate::node::NodeId;
use crate::paint::snap;

/// The spaces nodes are placed in, by index. A node's
/// [`Place`](crate::paint::Place) says which it is in.
#[derive(Default)]
pub(crate) struct Spaces {
    all: Vec<Space>,
    /// Indices of spaces whose nodes went, for new ones.
    free: Vec<u32>,
}

/// One coordinate space.
#[derive(Clone, Copy, Debug)]
struct Space {
    /// The window it is in, by index.
    window: u32,
    /// The node it is in, if it isn't the window's own.
    within: Option<Within>,
}

/// How a node's content is placed in the space the node is in.
#[derive(Clone, Copy, Debug)]
struct Within {
    node: NodeId,
    /// The space `node` is in.
    space: u32,
    /// How far it was asked to scroll.
    scrolled: Vec2,
    /// From a place in this space to the same in `space`: whole physical
    /// pixels, so what is snapped to them stays so.
    shift: Vec2,
}

impl Spaces {
    /// Adds the space of `window`, itself.
    pub(crate) fn add_window(&mut self, window: u32) -> u32 {
        self.add(Space {
            window,
            within: None,
        })
    }

    /// Adds the space of what is in `node`, which is placed later:
    /// [`settle`](Self::settle) says where.
    pub(crate) fn add_within(&mut self, node: NodeId) -> u32 {
        self.add(Space {
            window: 0,
            within: Some(Within {
                node,
                space: 0,
                scrolled: Vec2::ZERO,
                shift: Vec2::ZERO,
            }),
        })
    }

    fn add(&mut self, space: Space) -> u32 {
        match self.free.pop() {
            Some(at) => {
                self.all[at as usize] = space;
                at
            }
            None => {
                self.all.push(space);
                (self.all.len() - 1) as u32
            }
        }
    }

    /// The space of what is in `node`, which has one.
    pub(crate) fn within(&self, node: NodeId) -> u32 {
        self.all
            .iter()
            .position(|space| {
                space.within.is_some_and(|w| w.node == node)
            })
            .expect("a node that scrolls has a space") as u32
    }

    /// Frees the space of what was in `node`, which has one.
    pub(crate) fn remove_within(&mut self, node: NodeId) {
        let at = self.within(node);
        self.all[at as usize].within = None;
        self.free.push(at);
    }

    /// The window `space` is in, by index.
    pub(crate) fn window(&self, space: u32) -> usize {
        self.all[space as usize].window as usize
    }

    /// The node `space` is in, the space that is in, and the shift from
    /// `space` to it; `None` if `space` is a window's own.
    pub(crate) fn outer(
        &self,
        space: u32,
    ) -> Option<(NodeId, u32, Vec2)> {
        self.all[space as usize]
            .within
            .map(|w| (w.node, w.space, w.shift))
    }

    /// From a place in `space` to the same in its window.
    pub(crate) fn to_window(&self, space: u32) -> Vec2 {
        let mut shift = Vec2::ZERO;
        let mut at = space;
        while let Some((_, outer, by)) = self.outer(at) {
            shift += by;
            at = outer;
        }
        shift
    }

    /// How far what is in `space`, a node's, was asked to scroll.
    pub(crate) fn scrolled(&self, space: u32) -> Vec2 {
        let within = self.all[space as usize].within.as_ref();
        within.expect("a node's space").scrolled
    }

    /// Asks for what is in `space`, a node's, to be scrolled by `to`.
    pub(crate) fn scroll(&mut self, space: u32, to: Vec2) {
        let within = self.all[space as usize].within.as_mut();
        within.expect("a node's space").scrolled = to;
    }

    /// Puts `space`, a node's, in `outer`, scrolled as it was asked to be
    /// and `stretch` past its ends, if it `clips`. Returns whether that
    /// moves what is in it.
    ///
    /// The stretch is added only here, so the offset kept is exact.
    pub(crate) fn settle(
        &mut self,
        space: u32,
        outer: u32,
        clips: bool,
        scale: f64,
        stretch: Vec2,
    ) -> bool {
        let window = self.all[outer as usize].window;
        let state = &mut self.all[space as usize];
        let within = state.within.as_mut().expect("a node's space");
        let shown = within.scrolled + stretch;
        let shift = if clips {
            Vec2::new(snap(-shown.x, scale), snap(-shown.y, scale))
        } else {
            Vec2::ZERO
        };
        let moved = within.shift != shift
            || within.space != outer
            || state.window != window;
        within.shift = shift;
        within.space = outer;
        state.window = window;
        moved
    }
}
