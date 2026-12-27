//! Which node is under a point, and the bounds that keep finding it cheap.
//!
//! Each node has hit bounds: its border box and its descendants', so a
//! subtree whose bounds miss a point is skipped whole. Compose keeps them
//! exact, touching only the nodes that moved and the ancestors their
//! bounds reach. Beside them it keeps bounds of all a subtree draws, for
//! painting to skip it by, which needn't be exact.

use kurbo::{Point, Rect};
use scenery_render::RoundedBox;

use super::Ui;
use super::frame::Work;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::paint::{Place, Reach, clip_box};
use crate::style::Presence;
#[cfg(feature = "devtools")]
use crate::style::Visibility;

/// Bounds holding nothing: the identity of [`merge`].
pub(crate) const EMPTY: Rect = Rect::new(
    f64::INFINITY,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
);

/// Which nodes a point finds.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Find {
    /// Those pointers' events can go to.
    Target,
    /// All that are drawn, for developer tools.
    #[cfg(feature = "devtools")]
    Drawn,
}

impl Find {
    fn finds(self, presence: Presence) -> bool {
        match self {
            Self::Target => presence.is_found(),
            #[cfg(feature = "devtools")]
            Self::Drawn => presence.visibility == Visibility::Visible,
        }
    }
}

/// The bounds of `a` and `b`. Unlike [`Rect::union`] it leaves the other
/// as it is when one is [`EMPTY`].
fn merge(a: Rect, b: Rect) -> Rect {
    Rect::new(
        a.x0.min(b.x0),
        a.y0.min(b.y0),
        a.x1.max(b.x1),
        a.y1.max(b.y1),
    )
}

/// Whether `outer` may shrink when bounds in it go from `before` to
/// `after`: they held up an edge they no longer reach.
fn may_shrink(outer: Rect, before: Rect, after: Rect) -> bool {
    (before.x0 == outer.x0 && after.x0 > outer.x0)
        || (before.y0 == outer.y0 && after.y0 > outer.y0)
        || (before.x1 == outer.x1 && after.x1 < outer.x1)
        || (before.y1 == outer.y1 && after.y1 < outer.y1)
}

impl Ui {
    /// The node at `point` in `window`, in logical pixels, as the last
    /// [`frame`](Self::frame) placed them: the one painted last of those
    /// whose shape holds it, what is open over the content before that.
    /// While a dialog is, it is the dialog anywhere outside it, as its
    /// backdrop is there. Clipped content counts only where it shows, and nodes that are
    /// hidden or have
    /// [`PointerEvents::None`](crate::style::PointerEvents::None) don't
    /// count. `None` outside the window.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn hit_test(
        &self,
        window: super::WindowId,
        point: Point,
    ) -> Option<NodeId> {
        self.hit_window(
            Find::Target,
            self.window_index(window),
            point,
        )
    }

    /// The node drawn at `point` in `window`, in logical pixels, for
    /// developer tools to point at: what [`hit_test`](Self::hit_test)
    /// finds, but whether or not it lets pointers through.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[cfg(feature = "devtools")]
    #[must_use]
    pub fn pick(
        &self,
        window: super::WindowId,
        point: Point,
    ) -> Option<NodeId> {
        self.hit_window(Find::Drawn, self.window_index(window), point)
    }

    pub(super) fn hit_window(
        &self,
        find: Find,
        window: usize,
        point: Point,
    ) -> Option<NodeId> {
        let state = &self.windows[window];
        if !Rect::from_origin_size(Point::ZERO, state.size)
            .contains(point)
        {
            return None;
        }
        if !state.top.is_empty()
            && let Some(hit) = self.hit_top_layer(find, window, point)
        {
            return Some(hit);
        }
        self.hit_node(find, state.content, point)
    }

    /// As [`hit_window`](Self::hit_window), of what is over the content.
    fn hit_top_layer(
        &self,
        find: Find,
        window: usize,
        point: Point,
    ) -> Option<NodeId> {
        let modal =
            self.modal(window).filter(|_| find == Find::Target);
        for entry in self.windows[window].top.iter().rev() {
            let id = entry.node;
            let reached =
                modal.is_none_or(|m| self.is_below(Some(id), m));
            let place = &self.places[id.slot()];
            if reached
                && place.top
                && place.hit.contains(point)
                && self.showed(id)
                && let Some(hit) = self.hit_inside(find, id, point)
            {
                return Some(hit);
            }
            if modal == Some(id) {
                return modal;
            }
        }
        None
    }

    /// The topmost node at `point`, in the space `id` is in, of `id` and
    /// what is in it. None if `id` is in the top layer, which is looked
    /// through before what `id` is in.
    fn hit_node(
        &self,
        find: Find,
        id: NodeId,
        point: Point,
    ) -> Option<NodeId> {
        let place = &self.places[id.slot()];
        // Few hold the point, so what is on top is only asked of those.
        if !place.hit.contains(point) || place.top {
            return None;
        }
        self.hit_inside(find, id, point)
    }

    /// As [`hit_node`](Self::hit_node), for `id` whose bounds hold
    /// `point`.
    fn hit_inside(
        &self,
        find: Find,
        id: NodeId,
        point: Point,
    ) -> Option<NodeId> {
        let slot = id.slot();
        let place = &self.places[slot];
        if let Some(hit) = self.hit_children(find, id, point) {
            return Some(hit);
        }
        if !find.finds(self.inherited[slot].presence)
            || !place.rect.contains(point)
        {
            return None;
        }
        let local = point - place.rect.origin().to_vec2();
        let size = place.rect.size();
        let style = self.shown_box(slot);
        if style.border_radius.as_single_radius() != Some(0.0) {
            let shape =
                RoundedBox::new(size.to_rect(), style.border_radius);
            if !holds(shape, local) {
                return None;
            }
        }
        let node =
            self.nodes.get(id.0).expect("linked nodes are live");
        if let Kind::Custom(key) = node.kind
            && find == Find::Target
        {
            let held = self
                .widgets
                .get(key)
                .expect("a live custom node has its widget");
            if !held.widget.hit(local, size) {
                return None;
            }
        }
        Some(id)
    }

    /// The topmost node at `point`, in the space `id` is in, of those in
    /// `id`: its children, last painted first, where `id` lets them show.
    fn hit_children(
        &self,
        find: Find,
        id: NodeId,
        point: Point,
    ) -> Option<NodeId> {
        let node =
            self.nodes.get(id.0).expect("linked nodes are live");
        let last = node.last_child?;
        let place = &self.places[id.slot()];
        if place.reach.clips {
            let local = point - place.rect.origin().to_vec2();
            let style = self.shown_box(id.slot());
            if !holds(clip_box(style, place.rect.size()), local) {
                return None;
            }
        }
        let point = match place.scrolls {
            true => point - self.shift_within(id),
            false => point,
        };
        if let Some(children) = self.layered_children(id, node) {
            return children
                .into_iter()
                .rev()
                .find_map(|child| self.hit_node(find, child, point));
        }
        let mut next = Some(last);
        while let Some(child) = next {
            let node = self
                .nodes
                .get(child.0)
                .expect("linked nodes are live");
            if !node.is_marker()
                && let Some(hit) = self.hit_node(find, child, point)
            {
                return Some(hit);
            }
            next = node.prev_sibling;
        }
        None
    }

    /// Works out the bounds of the subtree just placed, listed parents
    /// first, from the bottom up.
    pub(super) fn bound_placed(&mut self, placed: &[NodeId]) {
        for &id in placed.iter().skip(1).rev() {
            let Place {
                hit, drawn, top, ..
            } = self.places[id.slot()];
            if top {
                continue;
            }
            let parent = self
                .parent(id)
                .expect("a node below another has a parent");
            let parent = &mut self.places[parent.slot()];
            if !parent.reach.bounds_itself() {
                parent.hit = merge(parent.hit, hit);
                parent.drawn = merge(parent.drawn, drawn);
            }
        }
    }

    /// Has `id`'s bounds of what is drawn in it cover `area`, and its
    /// ancestors' too.
    pub(super) fn draws_in(&mut self, id: NodeId, area: Rect) {
        let mut at = Some(id);
        while let Some(id) = at {
            let place = &mut self.places[id.slot()];
            let grown = merge(place.drawn, area);
            if grown == place.drawn {
                return;
            }
            place.drawn = grown;
            at = self.outer(id).filter(|parent| {
                !self.places[parent.slot()].reach.bounds_itself()
            });
        }
    }

    /// Has the parent of `id`, just placed, cover what is drawn in it.
    pub(super) fn report_drawn(&mut self, id: NodeId) {
        if let Some(parent) = self.outer(id)
            && !self.places[parent.slot()].reach.bounds_itself()
        {
            self.draws_in(parent, self.places[id.slot()].drawn);
        }
    }

    /// Brings `id`'s ancestors' bounds up to date with its own, which
    /// were `before`. Growing is settled here; a parent that may have
    /// shrunk must look at all its children, so it is listed to be looked
    /// at once, after every child that moved has said so.
    pub(super) fn report_bounds(
        &mut self,
        id: NodeId,
        before: Rect,
        work: &mut Work,
    ) {
        let (mut id, mut before) = (id, before);
        while let Some(parent) = self.outer(id) {
            let after = self.places[id.slot()].hit;
            let place = &mut self.places[parent.slot()];
            if place.reach.bounds_itself() {
                return;
            }
            if may_shrink(place.hit, before, after) {
                self.list_bounds(parent, work);
                return;
            }
            let grown = merge(place.hit, after);
            if grown == place.hit {
                return;
            }
            before = std::mem::replace(&mut place.hit, grown);
            id = parent;
        }
    }

    /// Lists `id` for its bounds to be worked out from its children.
    pub(super) fn list_bounds(&self, id: NodeId, work: &mut Work) {
        work.bounds.push((self.depth(id), id.to_bits()));
    }

    /// Works out the bounds of every listed node, deepest first, so each
    /// is looked at once.
    pub(super) fn rebound(&mut self, work: &mut Work) {
        let mut last = None;
        while let Some((_, bits)) = work.bounds.pop() {
            // Listed once for each child that moved; equal entries come
            // out together.
            if last == Some(bits) {
                continue;
            }
            last = Some(bits);
            let id = NodeId::from_bits(bits);
            if !self.contains(id) {
                continue;
            }
            let place = &self.places[id.slot()];
            let before = place.hit;
            let mut bounds = place.own_hit();
            if !place.reach.bounds_itself() {
                for child in self.children(id) {
                    let Place { hit, top, .. } =
                        self.places[child.slot()];
                    if !top {
                        bounds = merge(bounds, hit);
                    }
                }
            }
            if bounds != before {
                self.places[id.slot()].hit = bounds;
                self.report_bounds(id, before, work);
            }
        }
    }

    /// What `id`'s style says about finding it and what is in it.
    pub(super) fn reach(&self, id: NodeId) -> Reach {
        let mut reach =
            Reach::of(self.store.get(self.styles[id.slot()]));
        reach.hidden |= self
            .flags(id)
            .is_some_and(|f| f.contains(Flags::FORCE_HIDDEN));
        reach
    }
}

/// Whether `shape` holds `point`.
fn holds(shape: RoundedBox, point: Point) -> bool {
    // A rectangle's test is a few comparisons; a path's winding isn't.
    shape.rect().contains(point)
        && (shape.is_sharp() || kurbo::Shape::contains(&shape, point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{
        Display, IntoValue, Overflow, PointerEvents, Position,
        Styled, Translate, pct, px,
    };
    use crate::{Div, Popover, div};

    /// What every node's bounds should be, from scratch.
    fn expected(ui: &Ui, id: NodeId) -> Rect {
        let place = &ui.places[id.slot()];
        let mut bounds = place.own_hit();
        let covers = |area| merge(place.drawn, area) == place.drawn;
        assert!(covers(place.own_drawn()), "{id:?}");
        for child in ui.children(id) {
            let hit = expected(ui, child);
            let top = ui.places[child.slot()].top;
            assert_eq!(top, ui.is_on_top(child), "{child:?}");
            if !place.reach.bounds_itself() && !top {
                bounds = merge(bounds, hit);
                let drawn = ui.places[child.slot()].drawn;
                assert!(covers(drawn), "{child:?} in {id:?}");
            }
        }
        assert_eq!(place.hit, bounds, "{id:?}");
        bounds
    }

    fn random_div(next: &mut impl FnMut(usize) -> usize) -> Div {
        let (w, h) = (next(80) as f64, next(40) as f64);
        let margin = next(60) as f64 - 30.0;
        let node = div()
            .width(px(w))
            .height(px(h))
            .margin((px(margin), px(-margin)));
        match next(14) {
            0 => node.overflow(Overflow::Hidden),
            1 => node.display(Display::None),
            2 | 3 => node.display(Display::Flex),
            4 => node.position(Position::Relative).top(px(margin)),
            5 => node.position(Position::Absolute).left(px(margin)),
            6 => node.position(Position::Fixed).bottom(px(margin)),
            7 => node.popover(Popover::Manual),
            8 => node.translate((pct(margin), px(-margin))),
            _ => node,
        }
    }

    /// Random mounts, moves, removals and restyling leave every node's
    /// bounds as working them out from scratch does.
    #[test]
    fn bounds_stay_exact() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut ui = Ui::new();
        let window = ui.add_window();
        let root = ui.content(window);
        for _ in 0..1_500 {
            for _ in 0..=next(3) {
                let nodes: Vec<_> = ui.descendants(root).collect();
                let a = nodes[next(nodes.len())];
                let b = nodes[next(nodes.len())];
                match next(10) {
                    0..=2 => {
                        ui.mount(a, random_div(&mut next)).unwrap();
                    }
                    3 => drop(ui.append(a, b)),
                    4 => drop(ui.insert_before(a, b)),
                    5 if nodes.len() > 40 => drop(ui.remove(a)),
                    6 => drop(ui.show_popover(a)),
                    7 => drop(ui.hide_popover(a)),
                    _ => {
                        let wide = next(90) as f64;
                        let kind = next(6);
                        let by = next(80) as f64 - 40.0;
                        ui.set_style(a, |s| {
                            s.width(px(wide))
                                .overflow(if kind == 0 {
                                    Overflow::Hidden
                                } else {
                                    Overflow::Visible
                                })
                                .display(if kind == 1 {
                                    Display::None
                                } else {
                                    Display::Block
                                })
                                .translate(if kind > 3 {
                                    Translate::NONE.into_value()
                                } else {
                                    (px(by), pct(-by)).into_value()
                                })
                                .pointer_events(if kind == 2 {
                                    PointerEvents::None
                                } else {
                                    PointerEvents::Auto
                                })
                        });
                    }
                }
            }
            ui.frame(std::time::Duration::ZERO);
            expected(&ui, root);
        }
    }
}
