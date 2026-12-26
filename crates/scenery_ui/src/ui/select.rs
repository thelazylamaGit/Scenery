//! Selecting text with a pointer: in a field, or in a text node, which
//! shows its text but can't be typed into.

use std::ops::Range;
use std::time::Duration;

use kurbo::{Point, Vec2};
use ui_events::keyboard::{KeyboardEvent, Modifiers};
use ui_events::pointer::PointerEvent;

use super::Ui;
use super::input::PointerKey;
use super::typing::ClipboardRequest;
use crate::edit::{Action, Keymap, Lines, Selection, Unit, action};
use crate::event::Payload;
use crate::flags::Flags;
use crate::node::{Kind, NodeId};
use crate::style::UserSelect;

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
    pub(super) node: NodeId,
    unit: Unit,
    /// What the press selected, or where it was.
    from: Range<usize>,
    /// When it last scrolled the field it is in, while it does.
    scrolled: Option<Duration>,
}

impl TextDrag {
    /// Whether it is scrolling the field it is in.
    pub(super) fn scrolls(&self) -> bool {
        self.scrolled.is_some()
    }
}

/// What is selected in a text node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Selected {
    pub(super) node: NodeId,
    selection: Selection,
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

    /// Starts selecting text in `target` with the press `payload` of
    /// pointer `key`, if there is text in it that can be.
    pub(super) fn press_text(
        &mut self,
        key: PointerKey,
        target: Option<NodeId>,
        payload: Payload<'_>,
    ) {
        let target = target.filter(|&id| self.selectable(id));
        let shift = self.input.modifiers.contains(Modifiers::SHIFT);
        // Shift goes on from what was selected.
        let anchor = target
            .filter(|_| shift)
            .and_then(|id| self.selection_in(id))
            .map(|selection| selection.anchor);
        if self.typing.selected.is_some_and(|it| {
            Some(it.node) != target || anchor.is_none()
        }) {
            self.select_text(None);
        }
        let (Some(node), Payload::Pointer(PointerEvent::Down(press))) =
            (target, payload)
        else {
            return;
        };
        let unit = Unit::of_presses(press.state.count);
        let Some((_, from)) = self.reached(key, node, unit) else {
            return;
        };
        let (unit, from) = match anchor {
            Some(anchor) => (Unit::Letter, anchor..anchor),
            None => (unit, from),
        };
        self.typing.drag = Some(TextDrag {
            key,
            node,
            unit,
            from,
            scrolled: None,
        });
        // So nothing else is hovered, and the release comes back.
        if let Some(pointer) = self.pointer_mut(key) {
            pointer.captured = Some(node);
        }
        self.drag_text(key);
    }

    /// Has the selection reach to where pointer `key` is, if it is
    /// selecting text.
    pub(super) fn drag_text(&mut self, key: PointerKey) {
        let Some(drag) =
            self.typing.drag.as_ref().filter(|it| it.key == key)
        else {
            return;
        };
        let (node, unit) = (drag.node, drag.unit);
        let Some((at, to)) = self.reached(key, node, unit) else {
            return;
        };
        let scrolls = self.dragged_past(key, node) != Vec2::ZERO;
        let now = self.clock.now();
        let Some(drag) = &mut self.typing.drag else {
            return;
        };
        drag.scrolled = scrolls.then(|| drag.scrolled.unwrap_or(now));
        let selection = Selection::dragged(&drag.from, &to, at);
        if self.selection_in(node) == Some(selection) {
            return;
        }
        if self.field(node).is_some() {
            self.select_in_field(node, selection);
        } else {
            self.select_text(Some(Selected { node, selection }));
        }
    }

    /// Scrolls the field a drag is past the edge of, as far as it goes by
    /// `now`, and selects what comes into view.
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
        let past = self.dragged_past(key, node);
        let step = now.saturating_sub(last).min(DRAG_STEP);
        let speed = |past: f64| {
            (past * DRAG_RATE).clamp(-DRAG_FASTEST, DRAG_FASTEST)
        };
        let by = Vec2::new(speed(past.x), speed(past.y))
            * step.as_secs_f64();
        let offset = self.scroll_offset(node).unwrap_or_default();
        let to = super::scroll::clamp(
            offset + by,
            self.scroll_range(node),
        );
        if let Some(drag) = &mut self.typing.drag {
            drag.scrolled = Some(now);
        }
        self.scroll_to(node, to);
        self.drag_text(key);
    }

    /// How far past the edges of field `id` pointer `key` is, on the axes
    /// that have more to scroll to that way.
    fn dragged_past(&self, key: PointerKey, id: NodeId) -> Vec2 {
        let (Some(_), Some(pointer)) =
            (self.field(id), self.pointer(key))
        else {
            return Vec2::ZERO;
        };
        let past =
            pointer.point - self.nearest_in_field(id, pointer.point);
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

    /// The place in the view of field `id` nearest `point`, both in the
    /// window.
    fn nearest_in_field(&self, id: NodeId, point: Point) -> Point {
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
                let point = self.nearest_in_field(id, point)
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

    /// What is selected in `id`, if it has a selection.
    fn selection_in(&self, id: NodeId) -> Option<Selection> {
        if let Some(field) = self.field(id) {
            return Some(field.editor.selection());
        }
        let selected = self.typing.selected?;
        (selected.node == id).then_some(selected.selection)
    }

    /// The part of the text of `id`, which can't be typed into, that is
    /// selected; empty if none is.
    pub(super) fn selected_in(&self, id: NodeId) -> Range<usize> {
        let selected = self.typing.selected;
        selected
            .filter(|it| it.node == id)
            .map_or(0..0, |it| it.selection.range())
    }

    /// Selects this in a text node, and nothing in any other.
    pub(super) fn select_text(&mut self, to: Option<Selected>) {
        let from = std::mem::replace(&mut self.typing.selected, to);
        // A press alone selects nothing yet: it is only where a drag
        // would start from, and isn't seen.
        let [from, to] = [from, to].map(|it| {
            it.map(|it| (it.node, it.selection.range()))
                .filter(|(_, range)| !range.is_empty())
        });
        if from == to {
            return;
        }
        for (node, _) in from.into_iter().chain(to) {
            self.mark(node, Flags::PAINT);
        }
    }

    /// Copies what is selected in a text node, if `event` asks to.
    pub(super) fn copy_selected(&mut self, event: &KeyboardEvent) {
        let Some(selected) = self.typing.selected else {
            return;
        };
        let asked = action(Keymap::CURRENT, Lines::Many, event);
        let range = selected.selection.range();
        if asked == Some(Action::Copy)
            && let Some(text) = self.text(selected.node)
            && let Some(copied) = text.get(range)
            && !copied.is_empty()
        {
            let copied = copied.to_owned();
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

    #[test]
    fn text_is_selected_within_its_node_and_copied() {
        let mut h = Harness::new();
        let ids = ["one two", "three"]
            .map(|words| h.mount(text(words).width(px(100.0))));
        h.frame();
        let plain = h.paint().len();
        let [first, second] = ids.map(|id| h.rect(id));
        // Past its end, and over the other.
        drag(&mut h, left(first), right(second));
        assert_eq!(copied(&mut h).as_deref(), Some("one two"));
        assert_eq!(h.paint().len(), plain + 1);
        // Only one has a selection.
        h.move_to(left(second));
        h.count_presses(2);
        h.press();
        h.release();
        h.frame();
        assert_eq!(copied(&mut h).as_deref(), Some("three"));
        assert_eq!(h.paint().len(), plain + 1);
        // Other text has none of what was selected.
        h.ui_mut().set_text(ids[1], "four");
        h.frame();
        assert_eq!(copied(&mut h), None);
        assert_eq!(h.paint().len(), plain);
        // Gone, it is let go of.
        drag(&mut h, left(first), right(first));
        h.ui_mut().remove(ids[0]).unwrap();
        h.frame();
        assert_eq!(copied(&mut h), None);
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
