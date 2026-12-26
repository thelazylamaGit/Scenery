//! Selecting text with a pointer: in a field, or in text nodes, which show
//! their text but can't be typed into.
//!
//! A selection in text nodes goes from one place to another in the order of
//! the tree, as on the web, and takes in the text of all that can be
//! selected between them. It stays in the page, or in the popover or dialog,
//! that it started in.

use std::ops::Range;
use std::time::Duration;

use hashbrown::HashMap;
use kurbo::{Point, Rect, Vec2};
use ui_events::keyboard::{KeyboardEvent, Modifiers};
use ui_events::pointer::PointerEvent;
use ui_events::pointer::PointerType;

use super::Ui;
use super::hit::Find;
use super::input::PointerKey;
use super::typing::ClipboardRequest;
use crate::edit::{Action, Keymap, Lines, Selection, Unit, action};
use crate::event::Payload;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::{UserSelect, Visibility};

/// How fast a drag past a field's edge scrolls it, in pixels a second for
/// each pixel past it (zgui's).
const DRAG_RATE: f64 = 12.0;

/// The fastest it does, in logical pixels a second.
const DRAG_FASTEST: f64 = 1600.0;

/// The longest time it makes up for at once, so a late frame doesn't jump.
const DRAG_STEP: Duration = Duration::from_millis(50);

/// A pointer selecting text.
#[derive(Debug)]
pub(super) struct TextDrag {
    pub(super) key: PointerKey,
    /// The text it started in, or nearest to.
    pub(super) node: NodeId,
    /// What was pressed: that text, or what is around it.
    pressed: NodeId,
    unit: Unit,
    /// What the press selected, or where it was.
    from: Range<usize>,
    /// When it last scrolled what it is in, while it does.
    scrolled: Option<Duration>,
}

impl TextDrag {
    /// Whether it is scrolling what it is in.
    pub(super) fn scrolls(&self) -> bool {
        self.scrolled.is_some()
    }
}

/// A place in the text of a text node.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    node: NodeId,
    /// The bytes of its text before it.
    at: usize,
}

/// What is selected in text nodes.
#[derive(Debug)]
pub(super) struct Selected {
    /// Where it started.
    anchor: Spot,
    /// Where the pointer took it.
    focus: Spot,
    /// Whether `focus` is after `anchor`, if they are in two nodes.
    forward: bool,
    /// The part of each node's text that is, for those with any. One that
    /// it goes on past ends at [`TO_END`], however long its text gets.
    parts: HashMap<NodeId, Range<usize>>,
}

/// Past the end of any text.
const TO_END: usize = usize::MAX;

impl Selected {
    /// The nodes it starts and ends in.
    pub(super) fn ends(&self) -> [NodeId; 2] {
        [self.anchor.node, self.focus.node]
    }

    /// The part of the text of `id`, one of its [`ends`](Self::ends), that
    /// is selected.
    fn part_at(&self, id: NodeId) -> Range<usize> {
        let (first, last) = match self.forward {
            true => (self.anchor, self.focus),
            false => (self.focus, self.anchor),
        };
        if first.node == last.node {
            return first.at.min(last.at)..first.at.max(last.at);
        }
        match id == first.node {
            true => first.at..TO_END,
            false => 0..last.at,
        }
    }
}

/// How far `point` is from `rect`, down or up and then across: text on the
/// same line is nearer than any above or below.
fn distance(point: Point, rect: Rect) -> (f64, f64) {
    let past = |at: f64, from: f64, to: f64| {
        (from - at).max(at - to).max(0.0)
    };
    (
        past(point.y, rect.y0, rect.y1),
        past(point.x, rect.x0, rect.x1),
    )
}

impl Ui {
    /// Whether a pointer can select text in `id`: any field's, and a text
    /// node's unless `user-select` says not, or it is in something to
    /// click, such as a button.
    pub(super) fn selectable(&self, id: NodeId) -> bool {
        match self.nodes.get(id.0).map(|node| node.kind) {
            Some(Kind::Field(_)) => true,
            Some(Kind::Text(_)) => {
                let presence = &self.inherited[id.slot()].presence;
                if presence.user_select == UserSelect::None {
                    return false;
                }
                let mut above =
                    std::iter::successors(Some(id), |&id| {
                        self.outer(id)
                    });
                !above.any(|id| self.is_clickable(id))
            }
            _ => false,
        }
    }

    /// Whether pointer `key` is selecting text.
    pub(super) fn selecting(&self, key: PointerKey) -> bool {
        self.typing.drag.as_ref().is_some_and(|it| it.key == key)
    }

    /// Whether pointer `key`, in `id`, is over text it can select, as
    /// CSS's `cursor: auto` asks: anywhere in a field, but only the lines
    /// of a text node, whose box can be bigger.
    pub(super) fn over_text(
        &mut self,
        key: PointerKey,
        id: NodeId,
    ) -> bool {
        if !self.selectable(id) {
            return false;
        }
        let Some(Kind::Text(text)) =
            self.nodes.get(id.0).map(|node| node.kind)
        else {
            return true;
        };
        let content =
            crate::layout::content_box(self.layout.get(id.slot()));
        let origin = self.window_rect(id).origin().to_vec2();
        let point = self.pointer(key).map(|it| it.point - origin);
        let (Some(point), Some(text)) =
            (point, self.texts.get_mut(text))
        else {
            return false;
        };
        text.contains(&mut self.fonts, content, point)
    }

    /// Whether a press on `id`, which isn't text that can be selected,
    /// starts from the text nearest to it: not in something to click, or
    /// on what paints itself, or where `user-select` says not.
    fn starts_near(&self, id: NodeId) -> bool {
        let is_box = self
            .nodes
            .get(id.0)
            .is_some_and(|node| matches!(node.kind, Kind::Div));
        let select = self.inherited[id.slot()].presence.user_select;
        is_box
            && select != UserSelect::None
            && !self.page(id).any(|id| self.is_clickable(id))
    }

    /// `id` and what it is in, up to the page, popover or dialog.
    fn page(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        std::iter::successors(Some(id), |&id| self.outer(id))
    }

    /// The page, popover or dialog that `id` is in, which a selection
    /// stays in.
    fn page_of(&self, id: NodeId) -> NodeId {
        self.page(id).last().unwrap_or(id)
    }

    /// Whether nothing in `id`, below `page`, can be selected from outside
    /// it.
    fn keeps_text(&self, page: NodeId, id: NodeId) -> bool {
        (id != page && self.is_on_top(id))
            || self.places[id.slot()].reach.hidden
            || self.is_clickable(id)
    }

    /// Whether `id` is text that shows and can be selected, if what it is
    /// in lets it.
    fn is_selectable_text(&self, id: NodeId) -> bool {
        let presence = &self.inherited[id.slot()].presence;
        let node = self.nodes.get(id.0);
        node.is_some_and(|node| matches!(node.kind, Kind::Text(_)))
            && presence.user_select != UserSelect::None
            && presence.visibility == Visibility::Visible
    }

    /// The text nodes in `page` that can be selected, in the order of the
    /// tree.
    fn texts_in(
        &self,
        page: NodeId,
    ) -> impl Iterator<Item = NodeId> + '_ {
        let mut next = self.contains(page).then_some(page);
        std::iter::from_fn(move || {
            loop {
                let id = next?;
                if self.keeps_text(page, id) {
                    next = self.after_all_in(page, id);
                    continue;
                }
                next = self.preorder_after(page, id);
                if self.is_selectable_text(id) {
                    return Some(id);
                }
            }
        })
    }

    /// The text in `page` nearest to `point` in `window`: in what is there
    /// if that has any, or else in what that is in, and so on.
    fn text_near(
        &self,
        window: usize,
        page: NodeId,
        point: Point,
    ) -> Option<NodeId> {
        let under = self
            .hit_window(Find::Target, window, point)
            .filter(|&id| self.page_of(id) == page)
            .unwrap_or(page);
        // All text in something to click is left out.
        let clickable =
            self.page(under).filter(|&id| self.is_clickable(id));
        let from = match clickable.last() {
            Some(id) => self.outer(id)?,
            None => under,
        };
        self.page(from).find_map(|id| {
            let space = self.places[id.slot()].space;
            let point = point - self.spaces.to_window(space);
            let mut nearest = None;
            self.look_near(page, id, point, (0.0, 0.0), &mut nearest);
            nearest.map(|(_, id)| id)
        })
    }

    /// Has `nearest` be the nearest text to `point` of it and those in
    /// `id`, with how far that is. `point` is in the space `id` is in, and
    /// `by` nearer than what was asked for.
    fn look_near(
        &self,
        page: NodeId,
        id: NodeId,
        point: Point,
        by: (f64, f64),
        nearest: &mut Option<((f64, f64), NodeId)>,
    ) {
        if self.keeps_text(page, id) {
            return;
        }
        let place = &self.places[id.slot()];
        let from = |rect: Rect| {
            let (down, across) = distance(point, rect);
            (by.0 + down, by.1 + across)
        };
        if self.is_selectable_text(id) {
            let is = from(place.rect);
            if nearest.is_none_or(|(least, _)| is < least) {
                *nearest = Some((is, id));
            }
            return;
        }
        let (mut point, mut by) = (point, by);
        if place.reach.clips {
            // What is scrolled out of view is only as near as its edge.
            by = from(place.rect);
            let rect = place.rect;
            point.x = point.x.clamp(rect.x0, rect.x1);
            point.y = point.y.clamp(rect.y0, rect.y1);
        }
        if place.scrolls {
            point -= self.shift_within(id);
        }
        for child in self.children(id) {
            let (down, across) =
                distance(point, self.places[child.slot()].hit);
            let least = (by.0 + down, by.1 + across);
            if nearest.is_none_or(|(so_far, _)| least < so_far) {
                self.look_near(page, child, point, by, nearest);
            }
        }
    }

    /// Where the press of pointer `key` on `target` starts selecting:
    /// there if it is text, or in the text nearest to it.
    fn text_pressed(
        &self,
        key: PointerKey,
        target: NodeId,
    ) -> Option<NodeId> {
        let pointer = self.pointer(key)?;
        // A handler that took the pointer drags something of its own.
        if pointer.captured.is_some() && !pointer.implicit {
            return None;
        }
        if self.selectable(target) {
            return Some(target);
        }
        // A finger scrolls there.
        if key.1 == PointerType::Touch || !self.starts_near(target) {
            return None;
        }
        let page = self.page_of(target);
        self.text_near(pointer.window, page, pointer.point)
    }

    /// Starts selecting text with the press `payload` of pointer `key` on
    /// `target`, if it can there.
    pub(super) fn press_text(
        &mut self,
        key: PointerKey,
        target: Option<NodeId>,
        payload: Payload<'_>,
    ) {
        let start = target.and_then(|pressed| {
            Some((pressed, self.text_pressed(key, pressed)?))
        });
        let shift = self.input.modifiers.contains(Modifiers::SHIFT);
        // Shift goes on from what was selected.
        let anchor = start
            .filter(|_| shift)
            .and_then(|(_, id)| self.anchor_for(id));
        if anchor.is_none_or(|it| self.field(it.node).is_some()) {
            self.select_text(None);
        }
        let (
            Some((pressed, node)),
            Payload::Pointer(PointerEvent::Down(press)),
        ) = (start, payload)
        else {
            return;
        };
        let unit = match anchor.is_some() || node != pressed {
            true => Unit::Letter,
            false => Unit::of_presses(press.state.count),
        };
        let (node, from) = match anchor {
            Some(Spot { node, at }) => (node, at..at),
            None => match self.reached(key, node, unit) {
                Some((_, from)) => (node, from),
                None => return,
            },
        };
        self.typing.drag = Some(TextDrag {
            key,
            node,
            pressed,
            unit,
            from,
            scrolled: None,
        });
        // So nothing else is hovered, and the release comes back. Beside
        // text it may be no more than a click: it waits for a selection.
        if self.selectable(pressed) {
            self.hold_for_text(key, pressed);
        }
        self.drag_text(key);
    }

    /// Where the selection that a Shift press in `id` goes on from
    /// started: in the same field, or in the same page.
    fn anchor_for(&self, id: NodeId) -> Option<Spot> {
        if let Some(field) = self.field(id) {
            let at = field.editor.selection().anchor;
            return Some(Spot { node: id, at });
        }
        let anchor = self.typing.selected.as_ref()?.anchor;
        (self.page_of(anchor.node) == self.page_of(id))
            .then_some(anchor)
    }

    fn hold_for_text(&mut self, key: PointerKey, id: NodeId) {
        if self.contains(id)
            && let Some(pointer) = self.pointer_mut(key)
        {
            pointer.captured = Some(id);
        }
    }

    /// Has the selection reach to where pointer `key` is, if it is
    /// selecting text.
    pub(super) fn drag_text(&mut self, key: PointerKey) {
        let Some(drag) =
            self.typing.drag.as_ref().filter(|it| it.key == key)
        else {
            return;
        };
        let (start, pressed, unit) =
            (drag.node, drag.pressed, drag.unit);
        let in_field = self.field(start).is_some();
        let node = match self.pointer(key) {
            Some(pointer) if !in_field => self
                .text_near(
                    pointer.window,
                    self.page_of(start),
                    pointer.point,
                )
                .unwrap_or(start),
            _ => start,
        };
        let Some((at, to)) = self.reached(key, node, unit) else {
            return;
        };
        let scrolls = self.drag_scrolls(key, start).is_some();
        let now = self.clock.now();
        let Some(drag) = &mut self.typing.drag else {
            return;
        };
        drag.scrolled = scrolls.then(|| drag.scrolled.unwrap_or(now));
        let from = drag.from.clone();
        if in_field {
            let selection = Selection::dragged(&from, &to, at);
            let field = self.field(node);
            if field.map(|it| it.editor.selection())
                != Some(selection)
            {
                self.select_in_field(node, selection);
            }
            return;
        }
        let forward = self.goes_forward(start, node);
        let (anchor, focus) = if start == node {
            let selection = Selection::dragged(&from, &to, at);
            (selection.anchor, selection.focus.offset)
        } else if forward {
            (from.start, to.end)
        } else {
            (from.end, to.start)
        };
        self.select_between(
            Spot {
                node: start,
                at: anchor,
            },
            Spot { node, at: focus },
            forward,
        );
        let holds = self
            .typing
            .selected
            .as_ref()
            .is_some_and(|it| !it.parts.is_empty());
        let is_free =
            self.pointer(key).is_some_and(|it| it.captured.is_none());
        if holds && is_free {
            self.hold_for_text(key, pressed);
        }
    }

    /// Whether `to` comes after `from`, another text node of its page.
    fn goes_forward(&self, from: NodeId, to: NodeId) -> bool {
        if from == to {
            return true;
        }
        // Most moves of a pointer stay in the same two.
        if let Some(selected) = &self.typing.selected
            && selected.ends() == [from, to]
        {
            return selected.forward;
        }
        self.texts_in(self.page_of(from))
            .find(|&id| id == from || id == to)
            == Some(from)
    }

    /// Scrolls what a drag is past the edge of, as far as it goes by `now`,
    /// and selects what came into view.
    pub(super) fn scroll_drag(&mut self, now: Duration) {
        let Some(TextDrag {
            key,
            node,
            scrolled: Some(last),
            ..
        }) = self.typing.drag
        else {
            return;
        };
        // What the last frame placed, before it moves on.
        self.drag_text(key);
        let Some((scroller, past)) = self.drag_scrolls(key, node)
        else {
            return;
        };
        let step = now.saturating_sub(last).min(DRAG_STEP);
        let speed = |past: f64| {
            (past * DRAG_RATE).clamp(-DRAG_FASTEST, DRAG_FASTEST)
        };
        let by = Vec2::new(speed(past.x), speed(past.y))
            * step.as_secs_f64();
        let offset = self.scroll_offset(scroller).unwrap_or_default();
        let to = super::scroll::clamp(
            offset + by,
            self.scroll_range(scroller),
        );
        if let Some(drag) = &mut self.typing.drag {
            drag.scrolled = Some(now);
        }
        self.scroll_to(scroller, to);
    }

    /// What pointer `key`, selecting from the text of `node`, is past the
    /// edge of and scrolls, and how far past it is: the field, or the
    /// innermost of what the text is in.
    fn drag_scrolls(
        &self,
        key: PointerKey,
        node: NodeId,
    ) -> Option<(NodeId, Vec2)> {
        let past = |id| {
            let past = self.dragged_past(key, id);
            (past != Vec2::ZERO).then_some((id, past))
        };
        if self.field(node).is_some() {
            return past(node);
        }
        self.page(node)
            .filter(|&id| self.is_scrolled_by_people(id))
            .find_map(past)
    }

    /// How far past the edges of `id`, which scrolls, pointer `key` is, on
    /// the axes that have more to scroll to that way.
    fn dragged_past(&self, key: PointerKey, id: NodeId) -> Vec2 {
        let Some(pointer) = self.pointer(key) else {
            return Vec2::ZERO;
        };
        let past = pointer.point - self.nearest_in(id, pointer.point);
        let at = self.scroll_offset(id).unwrap_or_default();
        let range = self.scroll_range(id);
        let more = |past: f64, at: f64, range: f64| {
            let more = (past > 0.0 && at < range)
                || (past < 0.0 && at > 0.0);
            if more { past } else { 0.0 }
        };
        Vec2::new(
            more(past.x, at.x, range.x),
            more(past.y, at.y, range.y),
        )
    }

    /// The place in the view of `id`, which scrolls, nearest `point`, both in the
    /// window.
    fn nearest_in(&self, id: NodeId, point: Point) -> Point {
        let space = self.places[id.slot()].space;
        let port = self.scrollport(id) + self.spaces.to_window(space);
        let nearest = |at: f64, from: f64, to: f64| {
            // The far edge is outside it.
            at.clamp(from, (to - 1.0).max(from))
        };
        Point::new(
            nearest(point.x, port.x0, port.x1),
            nearest(point.y, port.y0, port.y1),
        )
    }

    /// The place in the text of `id` nearest pointer `key`, and the `unit`
    /// there.
    fn reached(
        &mut self,
        key: PointerKey,
        id: NodeId,
        unit: Unit,
    ) -> Option<(scenery_text::TextPosition, Range<usize>)> {
        let point = self.pointer(key)?.point;
        match self.nodes.get(id.0)?.kind {
            Kind::Field(field) => {
                let point = self.nearest_in(id, point)
                    + self.to_field_text(id, self.field(id)?);
                let field = self.typing.fields.get_mut(field)?;
                let at = field.editor.hit(point, &mut self.fonts);
                Some((at, field.editor.around(at, unit)))
            }
            Kind::Text(text) => {
                let content = crate::layout::content_box(
                    self.layout.get(id.slot()),
                );
                let origin = self.window_rect(id).origin().to_vec2();
                let text = self.texts.get_mut(text)?;
                let at = text.hit(
                    &mut self.fonts,
                    content,
                    point - origin,
                );
                let range = unit.around(&text.content, at);
                Some((at, range))
            }
            _ => None,
        }
    }

    /// The part of the text of `id`, which can't be typed into, that is
    /// selected; empty if none is.
    pub(super) fn selected_in(&self, id: NodeId) -> Range<usize> {
        let selected = self.typing.selected.as_ref();
        selected
            .and_then(|it| it.parts.get(&id).cloned())
            .unwrap_or(0..0)
    }

    /// Selects `to` in text nodes, or nothing. Draws again only those in
    /// which another part is.
    pub(super) fn select_text(&mut self, to: Option<Selected>) {
        let from = std::mem::replace(&mut self.typing.selected, to);
        let was = from.map(|it| it.parts).unwrap_or_default();
        let mut changed = Vec::new();
        let none = HashMap::default();
        let is = self
            .typing
            .selected
            .as_ref()
            .map_or(&none, |it| &it.parts);
        changed.extend(
            was.iter()
                .filter(|(id, part)| is.get(*id) != Some(part))
                .map(|(&id, _)| id),
        );
        changed.extend(
            is.keys().filter(|id| !was.contains_key(*id)).copied(),
        );
        for id in changed {
            // One that is new is about to be drawn anyway.
            if self.contains(id)
                && self.places[id.slot()].recorded != 0
            {
                self.mark(id, Flags::PAINT);
            }
        }
    }

    /// Selects from `anchor` to `focus`, which is after it if `forward`.
    fn select_between(
        &mut self,
        anchor: Spot,
        focus: Spot,
        forward: bool,
    ) {
        let ends = [anchor.node, focus.node];
        let Some(selected) = self
            .typing
            .selected
            .as_mut()
            .filter(|it| it.ends() == ends)
        else {
            let mut selected = Selected {
                anchor,
                focus,
                forward,
                parts: HashMap::default(),
            };
            self.find_parts(&mut selected);
            return self.select_text(Some(selected));
        };
        // All between them stay as they are.
        selected.anchor = anchor;
        selected.focus = focus;
        let mut changed = [None; 2];
        for (id, changed) in ends.into_iter().zip(&mut changed) {
            let part = selected.part_at(id);
            let part = (!part.is_empty()).then_some(part);
            let was = match part.clone() {
                Some(part) => selected.parts.insert(id, part),
                None => selected.parts.remove(&id),
            };
            if was != part {
                *changed = Some(id);
            }
        }
        for id in changed.into_iter().flatten() {
            self.mark(id, Flags::PAINT);
        }
    }

    /// Works out the parts of `selected` from where it starts and ends.
    /// Returns whether both can still be selected.
    fn find_parts(&self, selected: &mut Selected) -> bool {
        selected.parts.clear();
        let ends = selected.ends();
        let mut started = false;
        for id in self.texts_in(self.page_of(ends[0])) {
            let is_end = ends.contains(&id);
            if !started && !is_end {
                continue;
            }
            if !started {
                selected.forward = id == ends[0];
            }
            let part = match is_end {
                true => selected.part_at(id),
                false => 0..TO_END,
            };
            if !part.is_empty() {
                selected.parts.insert(id, part);
            }
            if is_end && (started || ends[0] == ends[1]) {
                return true;
            }
            started = true;
        }
        selected.parts.clear();
        false
    }

    /// Has the selection take in what was put between its ends since it was
    /// made, such as the rows of a list scrolled back into view.
    pub(super) fn select_new_nodes(&mut self) {
        if !std::mem::take(&mut self.typing.relinked) {
            return;
        }
        let Some(was) = &self.typing.selected else {
            return;
        };
        let mut selected = Selected {
            anchor: was.anchor,
            focus: was.focus,
            forward: was.forward,
            parts: HashMap::default(),
        };
        let holds = self.find_parts(&mut selected);
        self.select_text(holds.then_some(selected));
    }

    /// Copies what is selected in text nodes, if `event` asks to: each
    /// node's on a line of its own.
    pub(super) fn copy_selected(&mut self, event: &KeyboardEvent) {
        let Some(selected) = &self.typing.selected else {
            return;
        };
        let asked = action(Keymap::CURRENT, Lines::Many, event);
        if asked != Some(Action::Copy) || selected.parts.is_empty() {
            return;
        }
        let mut copied = String::new();
        for id in self.texts_in(self.page_of(selected.anchor.node)) {
            let part = selected.parts.get(&id).and_then(|part| {
                let text = self.text(id)?;
                text.get(part.start..part.end.min(text.len()))
            });
            if let Some(part) = part.filter(|part| !part.is_empty()) {
                if !copied.is_empty() {
                    copied.push('\n');
                }
                copied.push_str(part);
            }
        }
        if !copied.is_empty() {
            self.ask_clipboard(ClipboardRequest::Write(copied));
        }
    }
}

#[cfg(test)]
mod tests {
    use kurbo::{Rect, Size};
    use ui_events::keyboard::Key;

    use super::*;
    use crate::harness::Harness;
    use crate::style::{CursorIcon, Styled, px};
    use crate::{NodeBuilder, ParentBuilder, div, text, text_input};

    fn drag(h: &mut Harness, from: Point, to: Point) {
        h.move_to(from);
        h.press();
        h.move_to(to);
        h.release();
        h.frame();
    }

    /// Copies, and returns what was.
    fn copied(h: &mut Harness) -> Option<String> {
        h.hold(if cfg!(target_os = "macos") {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        });
        h.key(Key::Character("c".into()));
        h.hold(Modifiers::empty());
        match h.ui_mut().take_clipboard_request()? {
            ClipboardRequest::Write(text) => Some(text),
            ClipboardRequest::Read(_) => None,
        }
    }

    fn left(rect: Rect) -> Point {
        Point::new(rect.x0, rect.center().y)
    }

    fn right(rect: Rect) -> Point {
        Point::new(rect.x1 - 0.5, rect.center().y)
    }

    #[test]
    fn a_pointer_selects_in_a_field_by_letters_words_and_lines() {
        let mut h = Harness::new();
        let id =
            h.mount(text_input().value("one two").padding(px(8.0)));
        h.frame();
        let rect = h.rect(id);
        h.move_to(left(rect));
        let window = h.window();
        assert_eq!(h.ui_mut().cursor(window), Some(CursorIcon::Text));
        h.press();
        h.release();
        assert_eq!(h.ui().focused(h.window()), Some(id));
        let flags = h.ui().flags(id).unwrap();
        assert!(flags.contains(crate::Flags::FOCUS_VISIBLE));
        assert_eq!(copied(&mut h), None);
        h.count_presses(2);
        h.press();
        h.release();
        assert_eq!(copied(&mut h).as_deref(), Some("one"));
        // A drag goes on by words, whichever way.
        h.press();
        h.move_to(right(rect));
        assert_eq!(copied(&mut h).as_deref(), Some("one two"));
        h.move_to(left(rect));
        assert_eq!(copied(&mut h).as_deref(), Some("one"));
        h.release();
        h.count_presses(3);
        h.press();
        h.release();
        assert_eq!(copied(&mut h).as_deref(), Some("one two"));
        // Shift goes on from where it began.
        h.count_presses(1);
        h.press();
        h.release();
        h.move_to(right(rect));
        h.hold(Modifiers::SHIFT);
        h.press();
        h.release();
        assert_eq!(copied(&mut h).as_deref(), Some("one two"));
        // Moving with nothing pressed doesn't.
        h.move_to(left(rect));
        assert_eq!(copied(&mut h).as_deref(), Some("one two"));
    }

    #[test]
    fn a_drag_past_the_edge_scrolls_until_the_end() {
        let mut h = Harness::new();
        h.resize(Size::new(300.0, 200.0));
        let lines = ["line"; 40].join("\n");
        let id = h.mount(
            text_input()
                .multiline()
                .value(lines.as_str())
                .height(px(100.0)),
        );
        h.frame();
        let offset =
            |h: &Harness| h.ui().scroll_offset(id).unwrap().y;
        h.move_to((0.5, 5.0));
        h.press();
        h.move_to((100.0, 160.0));
        h.frame();
        let start = offset(&h);
        h.wait(Duration::from_millis(20));
        let moved = offset(&h) - start;
        assert!(moved > 5.0 && moved < 20.0, "{moved}");
        // A late frame doesn't jump.
        h.wait(Duration::from_secs(5));
        assert!(offset(&h) - start < 80.0);
        h.settle();
        let content = h.ui().scroll_range(id).y;
        assert_eq!(offset(&h), content);
        h.release();
        assert_eq!(copied(&mut h).as_deref(), Some(&*lines));
        h.move_to((100.0, -50.0));
        h.frame();
        assert_eq!(offset(&h), content);
    }

    /// Three texts, each on a line of its own 40 px below the last.
    fn lines(h: &mut Harness) -> [NodeId; 3] {
        ["one two", "three", "four"].map(|words| {
            h.mount(div().height(px(40.0)).child(text(words)));
            h.ui().descendants(h.root()).last().unwrap()
        })
    }

    /// How many texts are drawn highlighted.
    fn highlighted(h: &Harness) -> usize {
        h.ui()
            .typing
            .selected
            .as_ref()
            .map_or(0, |it| it.parts.len())
    }

    #[test]
    fn a_drag_selects_all_the_text_it_goes_over() {
        let mut h = Harness::new();
        let ids = lines(&mut h);
        h.frame();
        let plain = h.paint().len();
        let [first, second, third] = ids.map(|id| h.rect(id));
        let all = "one two\nthree\nfour";
        drag(&mut h, left(first), right(third));
        assert_eq!(copied(&mut h).as_deref(), Some(all));
        assert_eq!(h.paint().len(), plain + 3);
        // The other way.
        drag(&mut h, right(third), left(first));
        assert_eq!(copied(&mut h).as_deref(), Some(all));
        // By words, whole ones at both ends.
        for (from, to, words) in [
            (first, second, "two\nthree"),
            (second, first, "one two\nthree"),
        ] {
            let (from, to) = match from == first {
                true => (right(from), left(to)),
                false => (right(from), left(to)),
            };
            h.move_to(from);
            h.count_presses(2);
            h.press();
            h.move_to(to);
            h.release();
            h.count_presses(1);
            assert_eq!(copied(&mut h).as_deref(), Some(words));
        }
        // A press lets go of it all.
        h.move_to(left(second));
        h.press();
        h.release();
        h.frame();
        assert_eq!(copied(&mut h), None);
        assert_eq!(h.paint().len(), plain);
    }

    #[test]
    fn a_drag_can_start_and_end_beside_text() {
        let mut h = Harness::new();
        let ids = lines(&mut h);
        h.frame();
        let [first, _, third] = ids.map(|id| h.rect(id));
        // Under the last, as far right as goes, to over the first.
        let below = Point::new(700.0, third.y1 + 200.0);
        h.move_to(below);
        h.press();
        h.frame();
        assert_eq!(copied(&mut h), None, "only pressed");
        h.move_to((0.0, first.y0));
        h.release();
        assert_eq!(
            copied(&mut h).as_deref(),
            Some("one two\nthree\nfour")
        );
        // Out of the window.
        drag(
            &mut h,
            Point::new(0.0, first.y0),
            (-50.0, -50.0).into(),
        );
        assert_eq!(copied(&mut h), None);
    }

    #[test]
    fn only_text_whose_part_changes_is_drawn_again() {
        let mut h = Harness::new();
        let ids = lines(&mut h);
        h.frame();
        let rects = ids.map(|id| h.rect(id));
        let drawn = |h: &Harness| {
            let areas = h.ui().damage(h.window()).rects().to_vec();
            rects
                .map(|r| areas.iter().any(|a| a.contains(r.center())))
        };
        h.move_to(left(rects[0]));
        h.press();
        h.move_to(left(rects[1]) + Vec2::new(9.0, 0.0));
        h.frame();
        assert_eq!(drawn(&h), [true, true, false]);
        h.move_to(left(rects[1]) + Vec2::new(20.0, 0.0));
        h.frame();
        assert_eq!(drawn(&h), [false, true, false]);
        h.move_to(right(rects[2]));
        h.frame();
        assert_eq!(drawn(&h), [false, true, true]);
        h.move_to(left(rects[0]));
        h.frame();
        assert_eq!(drawn(&h), [true; 3]);
    }

    #[test]
    fn a_selection_leaves_out_what_cant_be_selected() {
        let mut h = Harness::new();
        let label = || div().user_select(UserSelect::None);
        let words = h.mount(
            div()
                .child("one")
                .child(label().child("label"))
                .child(div().on_click(|_| {}).child("button"))
                .child(
                    div()
                        .display(crate::style::Display::None)
                        .child("hidden"),
                )
                .child("two")
                .child(label().child("no").child(
                    div().user_select(UserSelect::Text).child("yes"),
                )),
        );
        h.frame();
        let rect = h.rect(words);
        let ends =
            (rect.origin(), Point::new(rect.x1 - 1.0, rect.y1 - 1.0));
        drag(&mut h, ends.0, ends.1);
        assert_eq!(copied(&mut h).as_deref(), Some("one\ntwo\nyes"));
    }

    #[test]
    fn a_press_that_is_for_something_else_selects_nothing() {
        let mut h = Harness::new();
        let sized = || div().width(px(100.0)).height(px(20.0));
        h.mount(text("words"));
        let presses = [
            sized().on_click(|_| {}),
            sized().user_select(UserSelect::None),
            sized().on_pointer(|cx, event| {
                if matches!(event, PointerEvent::Down(_)) {
                    cx.capture_pointer();
                }
            }),
            sized().on_pointer(|cx, _| cx.prevent_default()),
        ]
        .map(|node| h.mount(node));
        h.frame();
        for id in presses {
            let from = h.rect(id).center();
            drag(&mut h, from, Point::ZERO);
            assert_eq!(copied(&mut h), None);
        }
    }

    #[test]
    fn shift_goes_on_from_where_it_started() {
        let mut h = Harness::new();
        let ids = lines(&mut h);
        h.frame();
        let rects = ids.map(|id| h.rect(id));
        h.move_to(left(rects[1]));
        h.press();
        h.release();
        h.hold(Modifiers::SHIFT);
        for (to, words) in [
            (right(rects[2]), "three\nfour"),
            (left(rects[0]), "one two"),
        ] {
            h.hold(Modifiers::SHIFT);
            h.move_to(to);
            h.press();
            h.release();
            assert_eq!(copied(&mut h).as_deref(), Some(words));
        }
    }

    #[test]
    fn a_drag_past_the_edge_scrolls_what_the_text_is_in() {
        let mut h = Harness::new();
        let lines: Vec<_> =
            (0..40).map(|line| format!("line {line}")).collect();
        let list = h.mount(
            div()
                .height(px(100.0))
                .overflow_y(crate::style::Overflow::Auto)
                .child(
                    lines
                        .iter()
                        .map(|it| text(it.as_str()))
                        .collect::<Vec<_>>(),
                ),
        );
        h.frame();
        h.move_to((0.0, 1.0));
        h.press();
        h.move_to((300.0, 160.0));
        h.settle();
        assert_eq!(
            h.ui().scroll_offset(list),
            Some(h.ui().scroll_range(list))
        );
        assert_eq!(copied(&mut h), Some(lines.join("\n")));
        h.release();
    }

    #[test]
    fn a_selection_follows_what_comes_and_goes() {
        let mut h = Harness::new();
        let ids = lines(&mut h);
        h.frame();
        let [first, _, third] = ids.map(|id| h.rect(id));
        drag(&mut h, left(first), right(third));
        // New between them, it is highlighted in its first frame.
        let row = h.ui().parent(ids[1]).unwrap();
        let new = h.ui_mut().mount(row, text("new")).unwrap();
        h.frame();
        assert_eq!(highlighted(&h), 4);
        assert_eq!(h.ui().next_frame(), None);
        h.ui_mut().set_text(ids[1], "a longer one");
        h.frame();
        assert_eq!(
            copied(&mut h).as_deref(),
            Some("one two\na longer one\nnew\nfour")
        );
        h.ui_mut().remove(new).unwrap();
        h.frame();
        assert_eq!(
            copied(&mut h).as_deref(),
            Some("one two\na longer one\nfour")
        );
        // Without one of its ends, it is let go of.
        h.ui_mut().remove(ids[2]).unwrap();
        h.frame();
        assert_eq!(copied(&mut h), None);
        assert_eq!(highlighted(&h), 0);
        let area = h.ui().damage(h.window()).bounds().unwrap();
        assert!(area.contains(first.center()));
    }

    #[test]
    fn a_popover_and_the_page_select_their_own() {
        let mut h = Harness::new();
        let page = h.mount(text("page"));
        let popover = h.mount(
            div()
                .popover(crate::Popover::Manual)
                .child("in it")
                .child("below"),
        );
        h.ui_mut().show_popover(popover);
        h.frame();
        let texts: Vec<_> = h.ui().children(popover).collect();
        let (inside, page) = (h.rect(texts[0]), h.rect(page));
        drag(&mut h, left(inside), Point::new(799.0, 599.0));
        assert_eq!(copied(&mut h).as_deref(), Some("in it\nbelow"));
        drag(&mut h, left(page), right(inside));
        assert_eq!(copied(&mut h).as_deref(), Some("page"));
    }

    #[test]
    fn the_i_beam_is_only_over_the_text_itself() {
        let mut h = Harness::new();
        let id = h.mount(text("a longer\nb").width(px(300.0)));
        h.frame();
        let rect = h.rect(id);
        let (top, bottom) = (rect.y0 + 3.0, rect.y1 - 3.0);
        let window = h.window();
        let mut over = |x, y| {
            h.move_to((rect.x0 + x, y));
            h.ui_mut().cursor(window) == Some(CursorIcon::Text)
        };
        assert!(over(3.0, top) && over(3.0, bottom));
        // As far along, the first line has letters.
        assert!(over(30.0, top) && !over(30.0, bottom));
        assert!(!over(200.0, top));
    }

    /// As in CSS, a press or a drag that selects makes no difference.
    #[test]
    fn selecting_leaves_the_cursor_to_what_is_under_it() {
        let mut h = Harness::new();
        let id = h.mount(text("words").width(px(300.0)));
        let hand = h.mount(
            div()
                .width(px(50.0))
                .height(px(20.0))
                .cursor(CursorIcon::Pointer),
        );
        h.frame();
        let (rect, hand) = (h.rect(id), h.rect(hand).center());
        let window = h.window();
        // Beside the text, whether pressed there or on it.
        let beside = right(rect);
        for from in [beside, left(rect)] {
            h.move_to(from);
            h.press();
            for (to, icon) in [
                (beside, CursorIcon::Default),
                (left(rect), CursorIcon::Text),
                (Point::new(400.0, 300.0), CursorIcon::Default),
                // Below the middle of the word.
                (hand, CursorIcon::Pointer),
            ] {
                h.move_to(to);
                assert_eq!(h.ui_mut().cursor(window), Some(icon));
            }
            assert!(copied(&mut h).is_some(), "it does select");
            h.release();
        }
    }

    #[test]
    fn a_press_draws_text_again_only_if_what_is_selected_changes() {
        let mut h = Harness::new();
        let ids = ["one", "two"]
            .map(|words| h.mount(text(words).width(px(100.0))));
        h.frame();
        let [first, second] = ids.map(|id| h.rect(id));
        let damage = |h: &Harness| h.ui().damage(h.window()).bounds();
        // Letters may reach a little past their box.
        let only_first = |h: &Harness| {
            damage(h).is_some_and(|area| {
                area.contains(first.center())
                    && !area.contains(second.center())
            })
        };
        for rect in [first, second, first] {
            h.move_to(rect.center());
            h.press();
            h.release();
            h.frame();
            assert_eq!(damage(&h), None);
        }
        drag(&mut h, left(first), right(first));
        assert!(only_first(&h));
        // What was selected no longer is.
        h.move_to(second.center());
        h.press();
        h.frame();
        assert!(only_first(&h));
    }

    #[test]
    fn a_press_elsewhere_selects_nothing() {
        let mut h = Harness::new();
        let id = h.mount(text("words").width(px(100.0)));
        h.frame();
        let rect = h.rect(id);
        drag(&mut h, left(rect), right(rect));
        assert!(copied(&mut h).is_some());
        h.move_to((400.0, 400.0));
        h.press();
        h.release();
        assert_eq!(copied(&mut h), None);
    }

    #[test]
    fn text_that_cant_be_selected_isnt() {
        let mut h = Harness::new();
        let label = h.mount(
            div()
                .user_select(UserSelect::None)
                .child(text("label").width(px(100.0))),
        );
        let button = h.mount(
            div()
                .on_click(|_| {})
                .child(text("button").width(px(100.0))),
        );
        h.frame();
        for id in [label, button] {
            let text = h.ui().children(id).next().unwrap();
            let rect = h.rect(text);
            drag(&mut h, left(rect), right(rect));
            assert_eq!(copied(&mut h), None);
            let window = h.window();
            assert_eq!(
                h.ui_mut().cursor(window),
                Some(CursorIcon::Default)
            );
        }
    }
}
