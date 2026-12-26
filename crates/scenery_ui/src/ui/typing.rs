//! Text fields in the tree: what keys and input methods do to one, its
//! caret, and painting it.
//!
//! A field is one node, which keeps its text and scrolls it inside itself.
//! Its text is painted from its layouts as the window is, and never
//! recorded, so an edit costs the paragraph it is in and a blink only the
//! caret's few pixels.

use std::time::Duration;

use kurbo::{Affine, Point, Rect, Vec2};
use scenery_render::Sink;
use scenery_text::FontSystem;
use ui_events::keyboard::{KeyState, KeyboardEvent};

use super::frame::Painting;
use super::input::Delivery;
use super::scroll::{clamp, nearest};
use super::select::{Selected, TextDrag};
use super::{Ui, WindowId};
use crate::arena::{Arena, Key};
use crate::edit::{
    Action, Command, Editor, Keymap, Lines, Move, Reply, Selection,
    Splice, action,
};
use crate::event::{
    FocusEvent, Handlers, Payload, Phase, Requests, TextEvent,
};
use crate::field::{Field, FieldPaint};
use crate::flags::Flags;
use crate::layout::content_box;
use crate::node::{Kind, NodeId};
use crate::paint::{push_clip, snap};
use crate::style::{BoxStyle, TextAlign};

/// How long the caret shows, then doesn't.
const BLINK: Duration = Duration::from_millis(500);

/// How many times it changes before it stays, so that a window left alone
/// goes back to sleep.
const BLINKS: u32 = 20;

/// Something a [`Ui`] asks of the system's clipboard: see
/// [`Ui::take_clipboard_request`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardRequest {
    /// Put this text in it.
    Write(String),
    /// Send the text in it to this window, as a [`TextEvent::Paste`].
    Read(WindowId),
}

/// What is typed into, selected and copied.
#[derive(Default)]
pub(super) struct Typing {
    pub(super) fields: Arena<Field>,
    /// The field with the keyboard, and its caret.
    caret: Option<Caret>,
    /// The field whose caret is to be brought into view.
    reveal: Option<NodeId>,
    /// The pointer selecting text, if one does.
    pub(super) drag: Option<TextDrag>,
    /// The text selected in text nodes, if any is.
    pub(super) selected: Option<Selected>,
    /// Whether nodes were put in the tree since the last frame, which may
    /// be between the ends of what is selected.
    pub(super) relinked: bool,
    clipboard: Option<ClipboardRequest>,
}

impl Typing {
    /// A live node's field.
    fn of(&self, key: Key<Field>) -> &Field {
        self.fields
            .get(key)
            .expect("a live field node has its field")
    }

    fn of_mut(&mut self, key: Key<Field>) -> &mut Field {
        self.fields
            .get_mut(key)
            .expect("a live field node has its field")
    }
}

struct Caret {
    field: NodeId,
    /// When it last moved; `None` until the frame after.
    since: Option<Duration>,
    /// Whether it shows now, as it blinks.
    shows: bool,
}

/// What a field showed before an edit.
struct Before {
    selection: Selection,
    caret: Rect,
    size: kurbo::Size,
}

impl Ui {
    // What programs ask.

    /// The text in a [`text_input`](crate::text_input), or `None` if `id`
    /// isn't a live one.
    #[must_use]
    pub fn value(&self, id: NodeId) -> Option<String> {
        self.field(id).map(|field| field.editor.text())
    }

    /// Puts `value` in a [`text_input`](crate::text_input) in place of all
    /// its text, with the caret at its end. It can't be undone, and
    /// `on_change` isn't told. Does nothing if that is its text. Returns
    /// whether `id` is a live one.
    pub fn set_value(&mut self, id: NodeId, value: &str) -> bool {
        let Some(key) = self.field_key(id) else {
            return false;
        };
        if self.value(id).as_deref() != Some(value) {
            self.edit(id, key, |editor, _| {
                editor.set_text(value);
                Reply::Taken(None)
            });
            // All of it may be other text of the same size.
            self.mark(id, Flags::PAINT | Flags::SCROLL);
        }
        true
    }

    /// Puts `value` in field `id` in place of what was typed there, which
    /// what it is bound to changed. The caret stays where it was, or at
    /// the end if it was there, as in browsers' frameworks. What an input
    /// method composes is left to it: the field changes again when that
    /// is done, and is corrected then.
    #[cfg(feature = "reactive")]
    pub(crate) fn correct_value(&mut self, id: NodeId, value: &str) {
        let Some(field) = self.field(id) else {
            return;
        };
        let before = field.editor.text();
        if before == value || field.editor.composing().is_some() {
            return;
        }
        let selected = field.editor.selection();
        let at_end = selected.is_caret()
            && selected.focus.offset == before.len();
        self.set_value(id, value);
        if !at_end {
            self.select_in_field(id, selected);
        }
    }

    /// What was last asked of the system's clipboard, if anything since
    /// this was last called: a person copied, cut or pasted. The host asks
    /// after each [`input`](Self::input), and answers a
    /// [`Read`](ClipboardRequest::Read) whenever it can.
    pub fn take_clipboard_request(
        &mut self,
    ) -> Option<ClipboardRequest> {
        self.typing.clipboard.take()
    }

    pub(super) fn ask_clipboard(
        &mut self,
        request: ClipboardRequest,
    ) {
        self.typing.clipboard = Some(request);
    }

    fn field_key(&self, id: NodeId) -> Option<Key<Field>> {
        match self.nodes.get(id.0)?.kind {
            Kind::Field(key) => Some(key),
            _ => None,
        }
    }

    pub(super) fn field(&self, id: NodeId) -> Option<&Field> {
        self.typing.fields.get(self.field_key(id)?)
    }

    // Keys and input methods.

    /// Does what an event asks of the text of the field it was sent to, if
    /// that is one. Returns whether it was used, and so is for nothing
    /// else.
    pub(super) fn type_in(
        &mut self,
        delivery: &Delivery<'_>,
        requests: &mut Requests,
    ) -> bool {
        let id = delivery.target;
        let Some(key) = self.field_key(id) else {
            return false;
        };
        let edited = match delivery.payload {
            Payload::Key(event) => {
                return self.key_in(id, key, event, requests);
            }
            Payload::Text(TextEvent::Insert(text)) => {
                self.command(id, key, Command::Insert(text))
            }
            Payload::Text(TextEvent::Paste(text)) => {
                self.command(id, key, Command::Paste(text))
            }
            Payload::Text(TextEvent::CompositionUpdate {
                text,
                selection,
            }) => self.edit(id, key, |editor, _| {
                let selection = selection.clone();
                Reply::Taken(editor.compose(text, selection))
            }),
            Payload::Text(TextEvent::CompositionEnd) => {
                self.edit(id, key, |editor, _| {
                    Reply::Taken(editor.cancel_composition())
                })
            }
            _ => return false,
        };
        self.typed(id, edited, requests)
    }

    fn key_in(
        &mut self,
        id: NodeId,
        key: Key<Field>,
        event: &KeyboardEvent,
        requests: &mut Requests,
    ) -> bool {
        let editor = &self.typing.of(key).editor;
        let asked = action(Keymap::CURRENT, editor.lines(), event);
        // An input method's until it is done.
        let Some(asked) =
            asked.filter(|_| editor.composing().is_none())
        else {
            return false;
        };
        if event.state == KeyState::Up {
            return true;
        }
        let command = match asked {
            Action::Do(command) => command,
            Action::Page(way) => {
                let caret = self.typing.of(key).caret.height();
                let page = self.scrollport(id).height();
                let lines = (page / caret.max(1.0)).max(1.0) as isize;
                let to = Move::Lines(way * lines);
                match event.modifiers.shift() {
                    true => Command::Select(to),
                    false => Command::Move(to),
                }
            }
            Action::Copy | Action::Cut => {
                let selected = editor.selected_text();
                if !selected.is_empty() {
                    self.ask_clipboard(ClipboardRequest::Write(
                        selected,
                    ));
                    if asked == Action::Cut {
                        let nothing = Command::Paste("");
                        let edited = self.command(id, key, nothing);
                        self.typed(id, edited, requests);
                    }
                }
                return true;
            }
            Action::Paste => {
                if let Some(window) = self.window_of(id) {
                    let window =
                        WindowId(self.windows[window].content);
                    self.ask_clipboard(ClipboardRequest::Read(
                        window,
                    ));
                }
                return true;
            }
            Action::Submit => {
                let text = editor.text();
                self.tell(id, Payload::Submit(&text), requests);
                return true;
            }
        };
        let edited = self.command(id, key, command);
        self.typed(id, edited, requests)
    }

    /// Follows up on something typed: shows the caret, and tells what
    /// listens if it `edited` the text. Returns whether it was used.
    fn typed(
        &mut self,
        id: NodeId,
        edited: Reply,
        requests: &mut Requests,
    ) -> bool {
        let Reply::Taken(splice) = edited else {
            return false;
        };
        self.typing.reveal = Some(id);
        let heard = self.handlers[id.slot()]
            .as_deref()
            .is_some_and(Handlers::hears_changes);
        if splice.is_some()
            && heard
            && let Some(text) = self.value(id)
        {
            self.tell(id, Payload::Change(&text), requests);
        }
        true
    }

    /// Runs what `id` itself has for `payload`. What that asks for is
    /// carried out with the event that led to it.
    fn tell(
        &mut self,
        id: NodeId,
        payload: Payload<'_>,
        requests: &mut Requests,
    ) {
        let delivery = Delivery {
            target: id,
            payload,
            pointer: None,
            point: None,
            captured: None,
        };
        self.deliver(id, Phase::Target, &delivery, requests);
    }

    fn command(
        &mut self,
        id: NodeId,
        key: Key<Field>,
        command: Command<'_>,
    ) -> Reply {
        self.edit(id, key, |editor, fonts| {
            editor.apply(command, fonts)
        })
    }

    /// Selects `selection` in field `id`.
    pub(super) fn select_in_field(
        &mut self,
        id: NodeId,
        selection: Selection,
    ) {
        if let Some(key) = self.field_key(id) {
            self.edit(id, key, |editor, _| {
                editor.select(selection);
                Reply::Taken(None)
            });
        }
    }

    /// Selects all in field `id`.
    pub(super) fn select_all_in(&mut self, id: NodeId) {
        if let Some(key) = self.field_key(id) {
            self.command(id, key, Command::SelectAll);
        }
    }

    /// Has the next frame bring the caret of field `id` into view.
    pub(super) fn reveal_later(&mut self, id: NodeId) {
        self.typing.reveal = Some(id);
    }

    /// Makes `change` to a field's text or selection, and has the next
    /// frame show what is different.
    fn edit(
        &mut self,
        id: NodeId,
        key: Key<Field>,
        change: impl FnOnce(&mut Editor, &mut FontSystem) -> Reply,
    ) -> Reply {
        let field = self.typing.of_mut(key);
        let before = Before {
            selection: field.editor.selection(),
            caret: field.caret,
            size: field.size,
        };
        let reply = change(&mut field.editor, &mut self.fonts);
        // Until it is first laid out, it is all still to be shown.
        if let Reply::Taken(splice) = reply
            && self.places[id.slot()].composed != 0
        {
            field.update(&mut self.fonts);
            self.show_edit(id, key, &before, splice);
        }
        reply
    }

    /// Has the next frame draw what an edit changed, and lay the field out
    /// if its text is now of another height.
    fn show_edit(
        &mut self,
        id: NodeId,
        key: Key<Field>,
        before: &Before,
        splice: Option<Splice>,
    ) {
        if let Some(caret) = self.caret_of_mut(id) {
            caret.since = None;
            caret.shows = true;
        }
        let field = self.typing.of(key);
        let editor = &field.editor;
        let (was, is) = (before.selection, editor.selection());
        let carets = was.is_caret() && is.is_caret();
        let grew = before.size.height != field.size.height;
        let one_line = editor.lines() == Lines::One;
        let mut flags = Flags::ACCESSIBILITY;
        // Shorter text may no longer scroll as far. Lines are never wider
        // than the box if there may be several.
        if grew || (one_line && splice.is_some()) {
            flags |= Flags::SCROLL;
        }
        if grew {
            flags |= Flags::LAYOUT;
        }
        let text_align = self.inherited[id.slot()].text.text_align;
        // One line that isn't at the start of its box moves as it grows,
        // and a placeholder goes or comes back.
        let whole = grew
            || splice.is_some()
                && (!carets
                    || before.size.width == 0.0
                    || editor.is_empty()
                    || (one_line && text_align != TextAlign::Start))
            || !carets && was.anchor != is.anchor;
        if whole {
            self.mark(id, flags | Flags::PAINT);
            return;
        }
        let across = Rect {
            x0: f64::NEG_INFINITY,
            x1: f64::INFINITY,
            ..Rect::ZERO
        };
        let mut areas =
            [before.caret, field.caret, field.caret].map(around);
        if let Some(splice) = splice {
            let touched = editor
                .paragraphs()
                .skip(splice.start)
                .take(splice.inserted);
            areas[2] = touched
                .map(|part| Rect {
                    y0: part.top - field.overhang(),
                    y1: part.top
                        + part.size.height
                        + field.overhang(),
                    ..across
                })
                .reduce(|all, part| all.union(part))
                .unwrap_or(areas[2]);
        } else if !carets {
            let passed = before.caret.union(field.caret);
            areas[2] = Rect {
                y0: passed.y0,
                y1: passed.y1,
                ..across
            };
        }
        let shift = self.text_origin(id, field).to_vec2()
            + self.shown_shift(id);
        for area in areas {
            self.partial.push((id, area + shift));
        }
        self.mark(id, flags | Flags::PAINT_PART);
    }

    // Where things are.

    /// Where the text of field `id` starts in the node's own space, before
    /// it is scrolled. One line is centred in a taller box, as HTML's is.
    pub(super) fn text_origin(
        &self,
        id: NodeId,
        field: &Field,
    ) -> Point {
        let content = content_box(self.layout.get(id.slot()));
        if field.editor.lines() == Lines::Many {
            return content.origin();
        }
        let spare =
            (content.size() - field.size).max(Vec2::ZERO.to_size());
        let along = match self.inherited[id.slot()].text.text_align {
            TextAlign::Start => 0.0,
            TextAlign::Center => spare.width / 2.0,
            TextAlign::End => spare.width,
        };
        let down = (content.height() - field.size.height) / 2.0;
        content.origin() + Vec2::new(along, down.round())
    }

    /// How far what is in `id` shows moved by scrolling.
    fn shown_shift(&self, id: NodeId) -> Vec2 {
        if self.places[id.slot()].scrolls {
            self.shift_within(id)
        } else {
            Vec2::ZERO
        }
    }

    /// From the window to the text of field `id`, scrolled as far as it
    /// was last asked to be.
    pub(super) fn to_field_text(
        &self,
        id: NodeId,
        field: &Field,
    ) -> Vec2 {
        let scrolled = self.scroll_offset(id).unwrap_or_default();
        scrolled
            - self.window_rect(id).origin().to_vec2()
            - self.text_origin(id, field).to_vec2()
    }

    /// How far the text of field `id` can scroll in its content box. One
    /// line leaves room for the caret after it.
    pub(super) fn field_range(
        &self,
        id: NodeId,
        field: &Field,
    ) -> Vec2 {
        let content = content_box(self.layout.get(id.slot()));
        let scale = self.scale_of(id);
        let past =
            |text: f64, content: f64| (text - content).max(0.0);
        let caret = caret_width(scale);
        match field.editor.lines() {
            Lines::One => Vec2::new(
                past(field.size.width + caret, content.width()),
                0.0,
            ),
            Lines::Many => Vec2::new(
                past(field.size.width, content.width()),
                past(field.size.height, content.height()),
            ),
        }
    }

    fn scale_of(&self, id: NodeId) -> f64 {
        let space = self.places[id.slot()].space;
        self.windows[self.spaces.window(space)].scale
    }

    /// Where the caret of field `id` is in its window.
    pub(super) fn field_caret(&self, id: NodeId) -> Option<Rect> {
        let field = self.field(id)?;
        Some(field.caret - self.to_field_text(id, field))
    }

    // Each frame.

    fn caret_of_mut(&mut self, id: NodeId) -> Option<&mut Caret> {
        self.typing.caret.as_mut().filter(|it| it.field == id)
    }

    /// Whether field `id` has the keyboard.
    pub(super) fn is_typed_in(&self, id: NodeId) -> bool {
        let caret = self.typing.caret.as_ref();
        caret.is_some_and(|it| it.field == id)
    }

    /// Follows field `id`, if it is one, gaining or losing the keyboard.
    pub(super) fn field_focus(
        &mut self,
        id: NodeId,
        event: FocusEvent,
    ) {
        let Some(key) = self.field_key(id) else {
            return;
        };
        if let FocusEvent::Gained { .. } = event {
            self.typing.caret = Some(Caret {
                field: id,
                since: None,
                shows: true,
            });
        } else {
            if self.is_typed_in(id) {
                self.typing.caret = None;
            }
            self.typing.of_mut(key).editor.finish_composition();
        }
        // Its caret, and what is selected.
        self.mark(id, Flags::PAINT);
    }

    /// Blinks the caret and scrolls after a drag, as they are at `now`.
    pub(super) fn type_on(&mut self, now: Duration) {
        self.scroll_drag(now);
        let Some(caret) = &mut self.typing.caret else {
            return;
        };
        let since = *caret.since.get_or_insert(now);
        let shows = blinked(since, now).is_multiple_of(2);
        if caret.shows != shows {
            caret.shows = shows;
            let id = caret.field;
            if let Some(field) = self.field(id) {
                let at = self.places[id.slot()].rect.origin()
                    + self.text_origin(id, field).to_vec2()
                    + self.shown_shift(id);
                let area = around(field.caret) + at.to_vec2();
                self.damage_in(self.places[id.slot()].space, area);
            }
        }
    }

    /// When the caret next blinks, or a drag next scrolls.
    pub(super) fn next_typing(&self) -> Option<Duration> {
        if self.typing.drag.as_ref().is_some_and(TextDrag::scrolls) {
            return Some(self.clock.now());
        }
        let since = self.typing.caret.as_ref()?.since?;
        let blinked = blinked(since, self.clock.now());
        (blinked < BLINKS).then(|| since + BLINK * (blinked + 1))
    }

    /// Lays every field's text out in the box it was given. A pass may
    /// have measured one at a width it didn't get.
    pub(super) fn settle_fields(&mut self) {
        let fields = self.typing.fields.iter();
        let fields: Vec<_> = fields
            .filter_map(|(key, field)| Some((key, field.node?)))
            .collect();
        for (key, id) in fields {
            let content = content_box(self.layout.get(id.slot()));
            let field = self.typing.of_mut(key);
            field.settle(&mut self.fonts, content.width());
        }
    }

    /// Scrolls the caret last moved by a key into view, in its field and
    /// then in what that is in.
    pub(super) fn reveal_caret(&mut self) {
        let Some(id) = self.typing.reveal.take() else {
            return;
        };
        let Some(field) = self.field(id) else {
            return;
        };
        let rect = self.places[id.slot()].rect;
        let origin = rect.origin().to_vec2();
        let mut caret = field.caret
            + self.text_origin(id, field).to_vec2()
            + origin;
        caret.x1 += caret_width(self.scale_of(id));
        let port = match field.editor.lines() {
            Lines::One => {
                content_box(self.layout.get(id.slot())) + origin
            }
            Lines::Many => self.scrollport(id),
        };
        let offset = self.scroll_offset(id).unwrap_or_default();
        let to = Vec2::new(
            nearest(offset.x, caret.x0, caret.x1, port.x0, port.x1),
            nearest(offset.y, caret.y0, caret.y1, port.y0, port.y1),
        );
        let to = clamp(to, self.field_range(id, field));
        if to != offset {
            self.scroll_to(id, to);
        }
        self.show_in_containers(id, caret - to);
    }

    /// Lets go of `top` and what is in it, which is leaving the tree.
    pub(super) fn let_go_of_text(&mut self, top: NodeId) {
        let gone = |id| self.is_below(Some(id), top);
        let Typing {
            caret,
            reveal,
            drag,
            selected,
            ..
        } = &self.typing;
        let caret = caret.as_ref().is_some_and(|it| gone(it.field));
        let reveal = reveal.is_some_and(gone);
        let drag = drag.as_ref().is_some_and(|it| gone(it.node));
        let selected = selected
            .as_ref()
            .is_some_and(|it| it.ends().map(gone).contains(&true));
        let typing = &mut self.typing;
        typing.caret.take_if(|_| caret);
        typing.reveal.take_if(|_| reveal);
        typing.drag.take_if(|_| drag);
        if selected {
            self.select_text(None);
        }
    }

    // Painting.

    /// Paints the text of field `id`, styled `style`, and its scrollbars.
    /// Apart, so painting what isn't one pays nothing for it.
    #[inline(never)]
    pub(super) fn paint_field<S: Sink>(
        &self,
        id: NodeId,
        style: &BoxStyle,
        to: &mut Painting<'_, S>,
    ) {
        let rect = self.places[id.slot()].rect + to.shift;
        let Some(field) = self.field(id).filter(|_| to.wants(rect))
        else {
            return;
        };
        let content = content_box(self.layout.get(id.slot()))
            + rect.origin().to_vec2();
        let clip = to.clip;
        to.clip = clip.intersect(rect);
        push_clip(style, rect, to.scale, to.sink);
        // One line that scrolls does so inside its padding.
        let inside = field.editor.lines() == Lines::One
            && field.size.width > content.width();
        if inside {
            let across = Rect {
                y0: rect.y0,
                y1: rect.y1,
                ..content.inflate(1.0, 0.0)
            };
            to.clip = to.clip.intersect(across);
            to.sink.push_clip(Affine::scale(to.scale), across.into());
        }
        let at = rect.origin().to_vec2()
            + self.text_origin(id, field).to_vec2()
            + self.shown_shift(id);
        let typed_in = self.typing.caret.as_ref();
        let typed_in = typed_in.filter(|it| it.field == id);
        let caret = typed_in.filter(|it| it.shows).map(|_| {
            let caret = field.caret;
            let x0 = snap(caret.x0 + at.x, to.scale) - at.x;
            let x1 = x0 + caret_width(to.scale);
            Rect { x0, x1, ..caret }
        });
        let how = FieldPaint {
            transform: Affine::scale(to.scale)
                * Affine::translate(at),
            wanted: to.wanted() - at,
            color: self.shown_text(id.slot()).color,
            focused: typed_in.is_some(),
            caret,
        };
        field.paint(&how, to.sink);
        if inside {
            to.sink.pop_clip();
        }
        self.paint_scrollbars(id, to);
        to.sink.pop_clip();
        to.clip = clip;
    }
}

/// How many times a caret that last moved at `since` has changed by `now`.
fn blinked(since: Duration, now: Duration) -> u32 {
    let phases =
        now.saturating_sub(since).as_nanos() / BLINK.as_nanos();
    u32::try_from(phases).unwrap_or(BLINKS).min(BLINKS)
}

/// How wide a caret is drawn at `scale`: a logical pixel, in whole
/// physical ones.
fn caret_width(scale: f64) -> f64 {
    scale.round().max(1.0) / scale
}

/// Where `caret`, which has no width, may be drawn.
fn around(caret: Rect) -> Rect {
    caret.inflate(2.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use kurbo::Size;
    use ui_events::keyboard::{Key as Pressed, Modifiers, NamedKey};

    use super::*;
    use crate::harness::Harness;
    use crate::style::{Display, FlexDirection, Styled, px};
    use crate::{
        NodeBuilder, ParentBuilder, TextInput, div, text_input,
    };

    const LEADS: Modifiers = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };

    /// A window with a focused `field` in it, laid out.
    fn focused(field: TextInput) -> (Harness, NodeId) {
        let mut h = Harness::new();
        h.resize(Size::new(400.0, 300.0));
        let id = h.mount(field);
        h.frame();
        assert!(h.ui_mut().focus(id));
        h.frame();
        (h, id)
    }

    fn value(h: &Harness, id: NodeId) -> String {
        h.ui().value(id).expect("a live field")
    }

    fn named(key: NamedKey) -> Pressed {
        Pressed::Named(key)
    }

    /// Presses `letter` with the key that leads shortcuts.
    fn shortcut(h: &mut Harness, letter: &str) {
        h.hold(LEADS);
        h.key(Pressed::Character(letter.into()));
        h.hold(Modifiers::empty());
    }

    fn caret(h: &Harness) -> Rect {
        h.ui().caret(h.window()).expect("a focused field")
    }

    #[test]
    fn typing_goes_to_the_focused_field_and_no_further() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (keys, changes) = (Rc::clone(&heard), Rc::clone(&heard));
        let mut h = Harness::new();
        let around = h.mount(
            div()
                .on_key(move |_, key| {
                    keys.borrow_mut().push(format!("{}", key.key));
                })
                .child(text_input().on_change(move |_, text| {
                    changes.borrow_mut().push(format!("={text}"));
                })),
        );
        let id = h.ui().children(around).next().unwrap();
        h.frame();
        h.ui_mut().focus(id);
        h.type_text("a ");
        h.key(named(NamedKey::ArrowLeft));
        h.key(named(NamedKey::Backspace));
        // For whoever wants it, coming and going.
        h.key(named(NamedKey::Escape));
        assert_eq!(value(&h, id), " ");
        assert_eq!(
            *heard.borrow(),
            ["=a", "=a ", "= ", "Escape", "Escape"]
        );
    }

    #[test]
    fn a_field_can_take_a_key_for_itself() {
        let (mut h, id) = focused(text_input().on_key(|cx, key| {
            if key.key == Pressed::Character("x".into()) {
                cx.prevent_default();
            }
        }));
        h.type_text("axb");
        assert_eq!(value(&h, id), "ab");
    }

    #[test]
    fn enter_submits_one_line_and_breaks_several() {
        let sent = Rc::new(RefCell::new(String::new()));
        let to = Rc::clone(&sent);
        let (mut h, id) = focused(
            text_input().value("hi").on_submit(move |cx, text| {
                to.borrow_mut().push_str(text);
                let id = cx.node();
                cx.defer(move |ui| {
                    ui.set_value(id, "");
                });
            }),
        );
        h.type_text("!");
        h.key(named(NamedKey::Enter));
        assert_eq!(*sent.borrow(), "hi!");
        assert_eq!(value(&h, id), "");

        let (mut h, id) = focused(text_input().multiline());
        let one = h.rect(id).height();
        h.type_text("a");
        h.key(named(NamedKey::Enter));
        h.type_text("b");
        h.frame();
        assert_eq!(value(&h, id), "a\nb");
        assert_eq!(h.rect(id).height(), 2.0 * one);
    }

    #[test]
    fn the_clipboard_is_asked_for_and_answers_later() {
        let (mut h, id) = focused(text_input().value("one"));
        shortcut(&mut h, "a");
        shortcut(&mut h, "x");
        let write = ClipboardRequest::Write("one".into());
        let asked = h.ui_mut().take_clipboard_request();
        assert_eq!(asked, Some(write));
        assert_eq!(value(&h, id), "");
        // Nothing selected leaves what was copied.
        shortcut(&mut h, "c");
        assert_eq!(h.ui_mut().take_clipboard_request(), None);

        shortcut(&mut h, "v");
        let read = ClipboardRequest::Read(h.window());
        let asked = h.ui_mut().take_clipboard_request();
        assert_eq!(asked, Some(read));
        assert_eq!(value(&h, id), "");
        h.input(TextEvent::Paste("two\nthree".into()));
        assert_eq!(value(&h, id), "two three");
        shortcut(&mut h, "z");
        shortcut(&mut h, "z");
        assert_eq!(value(&h, id), "one");
    }

    #[test]
    fn what_is_composed_shows_and_takes_the_keys() {
        let (mut h, id) = focused(text_input().value("a"));
        let compose = |text: &str| TextEvent::CompositionUpdate {
            text: text.into(),
            selection: None,
        };
        h.input(compose("ni"));
        assert_eq!(value(&h, id), "ani");
        let key = h.key(named(NamedKey::Backspace));
        assert!(!key.default_prevented);
        assert_eq!(value(&h, id), "ani");
        h.input(TextEvent::CompositionEnd);
        h.input(TextEvent::Insert("\u{4f60}".into()));
        assert_eq!(value(&h, id), "a\u{4f60}");
        // Left behind, it stays as it shows.
        h.input(compose("hao"));
        let window = h.window();
        h.ui_mut().blur(window);
        assert_eq!(value(&h, id), "a\u{4f60}hao");
    }

    #[cfg(feature = "reactive")]
    fn bound(
        keep: impl Fn(String) -> Option<String> + 'static,
    ) -> (Harness, NodeId, crate::RwSignal<String>) {
        let kept = crate::RwSignal::new(String::from("ab"));
        let (h, id) = focused(text_input().value(crate::bind_with(
            move || kept.get(),
            move |typed| {
                if let Some(typed) = keep(typed) {
                    kept.set(typed);
                }
            },
        )));
        (h, id, kept)
    }

    #[cfg(feature = "reactive")]
    #[test]
    fn a_binding_goes_both_ways() {
        let kept = crate::RwSignal::new(String::new());
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hears = Rc::clone(&heard);
        let field = text_input()
            .on_change(move |_, typed| {
                let pair = (typed.to_owned(), kept.get_untracked());
                hears.borrow_mut().push(pair);
            })
            .value(crate::bind(kept));
        let (mut h, id) = focused(field);
        h.type_text("hi");
        assert_eq!(kept.get_untracked(), "hi");
        // The signal was set by the time the other handler ran.
        let last = heard.borrow().last().cloned();
        assert_eq!(last, Some(("hi".into(), "hi".into())));
        h.frame();
        shortcut(&mut h, "z");
        assert_eq!(kept.get_untracked(), "", "undoing is kept");

        kept.set("yes".into());
        h.frame();
        assert_eq!(value(&h, id), "yes");
    }

    #[cfg(feature = "reactive")]
    #[test]
    fn a_field_shows_what_its_binding_keeps() {
        let (mut h, id, kept) =
            bound(|typed| Some(typed.to_uppercase()));
        h.key(named(NamedKey::ArrowLeft));
        h.type_text("cd");
        // At once, not in the next frame, and with the caret in place.
        assert_eq!(value(&h, id), "ACDB");
        h.frame();
        h.type_text("e");
        assert_eq!(value(&h, id), "ACDEB");
        assert_eq!(kept.get_untracked(), "ACDEB");

        let (mut h, id, kept) =
            bound(|typed| (typed.len() < 4).then_some(typed));
        h.type_text("cdef");
        assert_eq!(value(&h, id), "abc");
        assert_eq!(kept.get_untracked(), "abc");
    }

    #[cfg(feature = "reactive")]
    #[test]
    fn what_is_composed_is_corrected_once_it_is_done() {
        let compose = |text: &str| TextEvent::CompositionUpdate {
            text: text.into(),
            selection: None,
        };
        let upper = |typed: String| Some(typed.to_uppercase());
        let (mut h, id, _) = bound(upper);
        h.input(compose("ni"));
        h.frame();
        assert_eq!(value(&h, id), "abni", "still being composed");
        h.input(TextEvent::CompositionEnd);
        h.input(TextEvent::Insert("ni".into()));
        assert_eq!(value(&h, id), "ABNI");

        let (mut h, id, _) = bound(upper);
        h.input(compose("ni"));
        h.frame();
        let window = h.window();
        h.ui_mut().blur(window);
        h.frame();
        assert_eq!(value(&h, id), "ABNI", "left as it was");
    }

    #[test]
    fn a_letter_draws_only_its_line_and_lays_nothing_out() {
        let (mut h, id) = focused(
            text_input()
                .multiline()
                .value("one\ntwo\nthree")
                .width(px(200.0))
                .padding(px(10.0)),
        );
        h.key(named(NamedKey::ArrowUp));
        h.frame();
        let before = h.rect(id);
        h.type_text("x");
        h.frame();
        assert_eq!(value(&h, id), "one\ntwox\nthree");
        assert_eq!(h.rect(id), before);
        let line = caret(&h);
        let damage = h.ui().damage(h.window()).bounds().unwrap();
        assert!(
            damage.y0 >= line.y0 - 4.0 && damage.y1 <= line.y1 + 4.0,
            "{damage:?} is more than the line of {line:?}"
        );
    }

    /// Every edit's damage, against painting the whole window again.
    #[test]
    fn what_changed_is_all_drawn_again() {
        use crate::ui::scroll::tests::{SIZE, drawn, redraw};
        use scenery_render_vello_cpu::Renderer;

        let field = text_input()
            .multiline()
            .placeholder("Say something")
            .width(px(90.0))
            .max_height(px(70.0))
            .padding(px(7.0));
        let (mut h, _) = focused(field);
        h.resize(Size::new(f64::from(SIZE.0), f64::from(SIZE.1)));
        h.frame();
        let mut renderer = Renderer::new(SIZE.0, SIZE.1);
        let mut kept = drawn(h.ui(), h.window(), &mut renderer);
        let mut step = |h: &mut Harness, what: &str| {
            h.wait(Duration::from_millis(300));
            redraw(h.ui(), h.window(), &mut renderer, &mut kept);
            let whole = drawn(h.ui(), h.window(), &mut renderer);
            assert!(kept == whole, "{what} left something behind");
        };
        h.type_text("a");
        step(&mut h, "a letter for the placeholder");
        h.type_text("bc defg hijk lmnop");
        step(&mut h, "wrapping");
        step(&mut h, "a blink");
        h.key(named(NamedKey::Enter));
        h.type_text("next");
        step(&mut h, "a line");
        h.hold(Modifiers::SHIFT);
        for _ in 0..3 {
            h.key(named(NamedKey::ArrowUp));
            step(&mut h, "selecting up");
        }
        h.key(named(NamedKey::ArrowRight));
        step(&mut h, "selecting less");
        h.hold(Modifiers::empty());
        h.key(named(NamedKey::ArrowDown));
        step(&mut h, "leaving the selection");
        for key in ["a", "x", "z", "z", "y"] {
            shortcut(&mut h, key);
            step(&mut h, key);
        }
        let window = h.window();
        h.ui_mut().blur(window);
        step(&mut h, "losing focus");
    }

    /// So it is whatever the keys and the pointer do, in one line and
    /// several, and on a display that scales.
    #[test]
    fn redrawing_what_any_edit_damages_is_redrawing_everything() {
        use crate::style::TextAlign;
        use crate::ui::scroll::tests::{SIZE, drawn, random, redraw};
        use scenery_render_vello_cpu::Renderer;

        const KEYS: [NamedKey; 10] = [
            NamedKey::ArrowLeft,
            NamedKey::ArrowRight,
            NamedKey::ArrowUp,
            NamedKey::ArrowDown,
            NamedKey::Home,
            NamedKey::End,
            NamedKey::PageUp,
            NamedKey::Backspace,
            NamedKey::Delete,
            NamedKey::Enter,
        ];
        let words =
            ["a", "wide ", "gone", " ", "i", "\u{5d0}\u{5d1}"];
        for (scale, field) in [
            (1.0, text_input().text_align(TextAlign::Center)),
            (1.0, text_input().multiline().max_height(px(50.0))),
            (1.5, text_input().multiline().max_height(px(40.0))),
        ] {
            let mut next = random(0x9E37_79B9_7F4A_7C15);
            let (mut h, id) = focused(
                field
                    .width(px(70.0))
                    .padding(px(3.0))
                    .placeholder("-"),
            );
            let window = h.window();
            let (w, tall) = (f64::from(SIZE.0), f64::from(SIZE.1));
            h.ui_mut().set_viewport(
                window,
                Size::new(w, tall) / scale,
                scale,
            );
            h.frame();
            let mut renderer = Renderer::new(SIZE.0, SIZE.1);
            let mut kept = drawn(h.ui(), window, &mut renderer);
            for frame in 0..2_000 {
                let modifiers = match next(4) {
                    0 => Modifiers::SHIFT,
                    1 => Modifiers::CONTROL,
                    _ => Modifiers::empty(),
                };
                if h.ui().focused(window).is_none() && next(4) > 0 {
                    h.ui_mut().focus(id);
                }
                match next(10) {
                    0..4 => h.type_text(words[next(words.len())]),
                    4..8 => {
                        h.hold(modifiers);
                        h.key(named(KEYS[next(KEYS.len())]));
                        h.hold(Modifiers::empty());
                    }
                    8 => {
                        let mut at = || {
                            Point::new(
                                next(80) as f64,
                                next(60) as f64,
                            )
                        };
                        h.move_to(at());
                        h.press();
                        h.move_to(at());
                        h.release();
                    }
                    _ => shortcut(&mut h, ["z", "y"][next(2)]),
                }
                if next(3) == 0 {
                    h.wait(Duration::from_millis(next(600) as u64));
                } else {
                    h.frame();
                }
                redraw(h.ui(), window, &mut renderer, &mut kept);
                let whole = drawn(h.ui(), window, &mut renderer);
                assert!(
                    kept == whole,
                    "frame {frame} at {scale} of {:?}",
                    value(&h, id)
                );
            }
        }
    }

    #[test]
    fn the_caret_blinks_then_rests_and_the_window_sleeps() {
        let (mut h, _) = focused(text_input().value("a"));
        let shapes = |h: &Harness| h.paint().len();
        let shown = shapes(&h);
        let start = h.now();
        let next = |h: &Harness| h.ui().next_frame();
        assert_eq!(next(&h), Some(start + BLINK));
        h.wait(BLINK);
        assert_eq!(shapes(&h), shown - 1);
        let damage = h.ui().damage(h.window()).bounds().unwrap();
        assert!(damage.width() < 8.0, "{damage:?}");
        assert_eq!(next(&h), Some(start + 2 * BLINK));
        h.wait(BLINK);
        assert_eq!(shapes(&h), shown);
        // Moving it starts it over.
        h.wait(BLINK);
        h.key(named(NamedKey::ArrowLeft));
        h.frame();
        assert_eq!(shapes(&h), shown);
        h.settle();
        assert_eq!(shapes(&h), shown);
        assert_eq!(next(&h), None);
        // Late, all at once.
        h.key(named(NamedKey::ArrowRight));
        h.frame();
        h.wait(Duration::from_secs(1_000));
        assert_eq!(next(&h), None);
        assert_eq!(shapes(&h), shown);
    }

    #[test]
    fn a_line_longer_than_its_field_scrolls_with_the_caret() {
        let (mut h, id) =
            focused(text_input().width(px(100.0)).padding(px(10.0)));
        let offset =
            |h: &Harness| h.ui().scroll_offset(id).unwrap().x;
        h.type_text("some words that are far too long for it");
        h.frame();
        let inside = h.rect(id).inflate(-9.0, 0.0);
        let in_view = |h: &Harness| {
            let at = caret(h);
            assert!(
                at.x0 >= inside.x0 && at.x1 <= inside.x1,
                "{at:?}"
            );
        };
        assert!(offset(&h) > 100.0);
        in_view(&h);
        h.key(named(NamedKey::Home));
        h.frame();
        assert_eq!(offset(&h), 0.0);
        in_view(&h);
        // Emptied, there is nothing left to scroll.
        h.key(named(NamedKey::End));
        h.frame();
        shortcut(&mut h, "a");
        h.key(named(NamedKey::Backspace));
        h.frame();
        assert_eq!(offset(&h), 0.0);
        in_view(&h);
    }

    #[test]
    fn several_lines_break_a_word_that_is_too_long() {
        let (mut h, id) = focused(
            text_input().multiline().width(px(60.0)).padding(px(4.0)),
        );
        let one = h.rect(id).height();
        h.type_text(&"address".repeat(5));
        h.frame();
        assert!(h.rect(id).height() > 2.0 * one);
        assert_eq!(h.ui().scroll_range(id), Vec2::ZERO);
    }

    #[test]
    fn a_field_that_grows_keeps_its_caret_in_view_of_what_it_is_in() {
        let mut h = Harness::new();
        h.resize(Size::new(200.0, 100.0));
        let page = h.mount(
            div()
                .height(px(100.0))
                .overflow(crate::style::Overflow::Auto)
                .child(text_input().multiline()),
        );
        let id = h.ui().children(page).next().unwrap();
        h.frame();
        h.ui_mut().focus(id);
        for _ in 0..10 {
            h.key(named(NamedKey::Enter));
            h.frame();
            let at = caret(&h);
            assert!(at.y0 >= 0.0 && at.y1 <= 100.5, "{at:?}");
        }
        assert!(h.rect(id).height() > 100.0);
    }

    #[test]
    fn a_field_has_a_width_and_keeps_its_text_inside() {
        let mut h = Harness::new();
        let row = h.mount(
            div()
                .display(Display::Flex)
                .flex_direction(FlexDirection::Row)
                .child([text_input(), text_input().value("long")]),
        );
        h.frame();
        let fields: Vec<_> = h.ui().children(row).collect();
        let [empty, long] = [0, 1].map(|at| h.rect(fields[at]));
        assert_eq!(empty.size(), long.size());
        assert!(empty.width() > 100.0 && empty.height() > 10.0);
        let style = h.ui().style(fields[0]).unwrap();
        assert!(style.clips());
    }

    #[test]
    fn programs_set_the_text_without_being_told_of_it() {
        let told = Rc::new(RefCell::new(0));
        let count = Rc::clone(&told);
        let (mut h, id) =
            focused(text_input().on_change(move |_, _| {
                *count.borrow_mut() += 1;
            }));
        assert!(h.ui_mut().set_value(id, "set"));
        h.frame();
        assert_eq!(
            (value(&h, id).as_str(), *told.borrow()),
            ("set", 0)
        );
        h.type_text("!");
        assert_eq!(
            (value(&h, id).as_str(), *told.borrow()),
            ("set!", 1)
        );
        let root = h.root();
        assert!(!h.ui_mut().set_value(root, "no"));
        assert_eq!(h.ui().value(root), None);
        h.ui_mut().remove(id).unwrap();
        h.frame();
        assert_eq!(h.ui().value(id), None);
        assert_eq!(h.ui().next_frame(), None);
    }

    #[cfg(feature = "reactive")]
    #[test]
    fn a_field_follows_a_signal_it_also_sets() {
        let draft = crate::RwSignal::new(String::from("a"));
        let (mut h, id) = focused(
            text_input()
                .value(move || draft.get())
                .on_change(move |_, text| draft.set(text.into())),
        );
        h.type_text("b");
        h.frame();
        assert_eq!(value(&h, id), "ab");
        // Its own change came back without touching the undo.
        shortcut(&mut h, "z");
        assert_eq!(value(&h, id), "a");
        draft.set(String::new());
        h.frame();
        assert_eq!(value(&h, id), "");
    }
}
