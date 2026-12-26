//! What lists that make only some of their rows ask of the tree: what of
//! them can be seen, where rows were placed, and which can't go. And the
//! rounds of a frame that make those missing.

use std::ops::Range;

use kurbo::Rect;

use super::Ui;
use super::frame::Work;
use super::motion::Moves;
use crate::flags::Flags;
use crate::node::NodeId;
use crate::style::Display;

/// How often in one frame rows may be made and laid out. Each time needs
/// more only if rows turn out shorter than was guessed, so a few do; past
/// it the rest wait for the next frame.
const ROUNDS: usize = 8;

/// What is asked of lists after layout.
#[derive(Default)]
pub(super) struct Lists {
    /// The [`Ui::places_changed`] they were last asked at.
    settled: u32,
    /// Whether to ask again though no place changed.
    waiting: bool,
    /// How far down layout took off containers' offsets in this frame,
    /// to stay in reach of what is in them.
    pub(super) cut: Vec<(NodeId, f64)>,
}

/// What can be seen in a node, and how far down it is scrolled.
pub(crate) struct Seen {
    /// The part of what is in it that shows, down, where that is placed.
    pub(crate) view: Range<f64>,
    /// How far its container is scrolled.
    pub(crate) offset: f64,
    /// How far that can be.
    pub(crate) end: f64,
    /// How much was taken off its offset as it was laid out.
    pub(crate) cut: f64,
}

/// Where nodes were placed, down.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub(crate) top: f64,
    pub(crate) bottom: f64,
    /// The whole pixel the top shows at.
    pub(crate) shown: f64,
}

impl Ui {
    /// Has the virtualized list in `list` scrolled so that its item at
    /// `index` is in view, by the next frame: by as little as shows it,
    /// as [`scroll_into_view`](Self::scroll_into_view), which can't be
    /// told of a row that isn't made. An `index` past the last item means
    /// that. Returns whether there is such a list, the first
    /// [`virtualized`](crate::Each::virtualized) one directly in `list`.
    ///
    /// `index` is counted in the items as they are at that frame, so an
    /// item just added can be gone to at once.
    ///
    /// ```
    /// use scenery_ui::style::{Overflow, Styled, px};
    /// use scenery_ui::{IntoNode, NodeBuilder, ParentBuilder, div, each};
    ///
    /// fn lines() -> impl IntoNode {
    ///     let lines = div().height(px(400.0)).overflow_y(Overflow::Auto);
    ///     lines
    ///         .child(
    ///             each(
    ///                 || 0..100_000,
    ///                 |line| *line,
    ///                 |line| div().child(format!("Line {line}")),
    ///             )
    ///             .virtualized(),
    ///         )
    ///         .on_click(|cx| {
    ///             let list = cx.node();
    ///             cx.defer(move |ui| {
    ///                 ui.scroll_to_row(list, 50_000);
    ///             });
    ///         })
    /// }
    /// ```
    pub fn scroll_to_row(
        &mut self,
        list: NodeId,
        index: usize,
    ) -> bool {
        let found = self
            .bindings
            .lists
            .iter()
            .copied()
            .find(|&at| self.parent(at) == Some(list));
        let Some(at) = found else {
            return false;
        };
        self.lists.waiting = true;
        self.bindings.go_to(at, index)
    }

    /// Has lists look at their rows in the next frame, as for one that is
    /// focused now and needs those beside it.
    pub(super) fn ask_lists(&mut self) {
        self.lists.waiting |= !self.bindings.lists.is_empty();
    }

    /// Whether lists wait for a frame.
    pub(super) fn lists_waiting(&self) -> bool {
        self.lists.waiting
    }

    /// Makes the rows that came into view, after the passes placed the
    /// others, and runs the passes for them, until none is missing.
    pub(super) fn fill_lists<const REPORT: bool>(
        &mut self,
        work: &mut Work,
    ) {
        for _ in 0..ROUNDS {
            if self.bindings.lists.is_empty()
                || (!self.lists.waiting
                    && self.lists.settled == self.places_changed)
            {
                return;
            }
            self.lists.settled = self.places_changed;
            self.lists.waiting = self.fill_regions();
            self.lists.cut.clear();
            if !self.lists.waiting {
                return;
            }
            self.follow_signals();
            self.run_passes::<REPORT>(work);
        }
    }

    /// The nearest container that `id`, or what it is in, scrolls down
    /// with.
    fn scroller(&self, id: NodeId) -> Option<NodeId> {
        let mut at = Some(id);
        while let Some(id) = at {
            let style = self.store.get(self.styles[id.slot()]);
            if style.overflow_y.scrolls() {
                return Some(id);
            }
            at = self.outer(id);
        }
        None
    }

    /// What of what is in `id` can be seen; `None` if it isn't laid out.
    pub(crate) fn seen_in(&self, id: NodeId) -> Option<Seen> {
        let place = &self.places[id.slot()];
        if place.composed == 0 {
            return None;
        }
        let window = &self.windows[self.spaces.window(place.space)];
        let mut view = f64::NEG_INFINITY..f64::INFINITY;
        let mut offset = 0.0;
        let mut within = |top: f64, bottom: f64, offset: f64| {
            view.start = view.start.max(top + offset);
            view.end = view.end.min(bottom + offset);
        };
        let mut at = Some(id);
        // Not by what is around the top layer, which it is over.
        let mut moves = true;
        while let Some(id) = at {
            let style = self.store.get(self.styles[id.slot()]);
            if style.display == Display::None {
                return None;
            }
            if moves && style.overflow_y.scrolls() {
                offset += self.scroll_offset(id)?.y;
                let port = self.scrollport(id);
                within(port.y0, port.y1, offset);
            }
            moves &= !self.places[id.slot()].top;
            at = self.parent(id);
        }
        within(0.0, window.size.height, offset);

        let Some(scroller) = self.scroller(id) else {
            return Some(Seen {
                view,
                offset: 0.0,
                end: 0.0,
                cut: 0.0,
            });
        };
        let cut = self.lists.cut.iter();
        Some(Seen {
            view,
            offset: self.scroll_offset(scroller)?.y,
            end: self.scroll_range(scroller).y,
            cut: cut
                .filter(|(id, _)| *id == scroller)
                .map(|(_, cut)| cut)
                .sum(),
        })
    }

    /// Scrolls what `id` scrolls with `by` more, as what is in it moved
    /// by that much, taking along what moves it. `ends` is how far it
    /// could scroll before and can now, if that is known.
    pub(crate) fn hold_scroll(
        &mut self,
        id: NodeId,
        by: f64,
        ends: Option<(f64, f64)>,
    ) {
        let Some(id) = self.scroller(id) else {
            return;
        };
        let offset = self.scroll_offset(id).unwrap_or_default();
        if by != 0.0
            && let Some(space) = self.scroll_space(id, true)
        {
            self.note_scroll(id);
            let mut to = offset;
            to.y += by;
            self.spaces.scroll(space, to);
            self.mark(id, Flags::SCROLL);
        }
        let thrown = self.overscrolls && self.stretch_axes(id).1;
        let now = self.clock.motion();
        self.motions.hold(id, Moves::ScrollY, by, ends, thrown, now);
    }

    /// Scrolls the containers `at` is in so that `down`, a part of what
    /// it is in, shows. Returns whether any had to.
    pub(crate) fn show_down(
        &mut self,
        at: NodeId,
        down: Range<f64>,
    ) -> bool {
        let Some(scroller) =
            self.parent(at).and_then(|id| self.scroller(id))
        else {
            return false;
        };
        let before = self.scroll_offset(scroller);
        let x = self.scrollport(scroller).x0
            + before.unwrap_or_default().x;
        let shown = Rect::new(x, down.start, x, down.end);
        self.show_in_containers(at, shown);
        self.scroll_offset(scroller) != before
    }

    /// Where the nodes `id` stands for were placed, from the first one's
    /// top to the last one's bottom; `None` if none has a box.
    pub(crate) fn placed(&self, id: NodeId) -> Option<Placed> {
        let placed = |id: NodeId| {
            let place = &self.places[id.slot()];
            if place.composed == 0 || place.reach.hidden {
                return None;
            }
            let height = self.layout.get(id.slot()).size.height;
            let top = place.origin.y;
            Some(Placed {
                top,
                bottom: top + f64::from(height),
                shown: place.rect.y0,
            })
        };
        if !self.is_region(id) {
            return self.contains(id).then(|| placed(id))?;
        }
        let nodes = self.spanned(id).into_iter();
        nodes
            .filter(|&id| self.contains(id) && !self.is_region(id))
            .filter_map(placed)
            .reduce(|all, one| Placed {
                bottom: one.bottom,
                ..all
            })
    }

    /// The children of `parent` that hold something that can't go though
    /// they are scrolled away, and whether that is the keyboard's place:
    /// what has focus, what a pointer pressed or holds, and what text is
    /// selected in.
    pub(crate) fn held_in(
        &self,
        parent: NodeId,
    ) -> Vec<(NodeId, bool)> {
        let keyboard = self.windows.iter().flat_map(|window| {
            [window.focus, window.navigate_from].map(|id| (id, true))
        });
        let pointers = self.input.pointers.iter();
        let pointers =
            pointers.flat_map(|p| p.held().map(|id| (id, false)));
        #[cfg(feature = "text-input")]
        let selected = self.typing.selected.iter();
        #[cfg(feature = "text-input")]
        let selected = selected.flat_map(|it| it.ends().map(Some));
        #[cfg(not(feature = "text-input"))]
        let selected = std::iter::empty();
        keyboard
            .chain(pointers)
            .chain(selected.map(|id| (id, false)))
            .filter_map(|(id, focused)| {
                let mut child = id?;
                loop {
                    let above = self.parent(child)?;
                    if above == parent {
                        return Some((child, focused));
                    }
                    child = above;
                }
            })
            .collect()
    }

    /// Whether assistive technology is told of anything.
    pub(crate) fn is_described(&self) -> bool {
        self.access_changes.wanted
    }

    /// Has `id` described to assistive technology again.
    pub(crate) fn describe_again(&self, id: NodeId) {
        self.mark(id, Flags::ACCESSIBILITY);
    }

    /// Which item of a virtualized list `id` is the row of, or in it
    /// beside others.
    pub(super) fn row_place(&self, id: NodeId) -> Option<usize> {
        let parent = self.parent(id)?;
        self.bindings
            .lists
            .iter()
            .filter(|&&at| self.parent(at) == Some(parent))
            .find_map(|&at| {
                self.bindings.region(at)?.place_of(self, id)
            })
    }

    /// How many items the virtualized list in `id` has, if there is one.
    pub(super) fn row_count(&self, id: NodeId) -> Option<usize> {
        self.bindings
            .lists
            .iter()
            .filter(|&&at| self.parent(at) == Some(id))
            .find_map(|&at| self.bindings.region(at)?.count())
    }
}
