//! A text with a selection, a history and what an input method composes.

use std::ops::Range;

use kurbo::{Point, Rect, Size, Vec2};
use scenery_text::{
    Affinity, FontSystem, LayoutStyle, Paragraph, TextPosition,
};

use super::buffer::{Buffer, Lines, Splice, with_breaks};
use super::history::{Change, History, Kind};
use super::words::{
    Unit, WordStop, letter_after, letter_before, letter_start,
    word_after, word_before,
};

/// What is selected: from where it began to where the caret is, which may
/// be before it. Only a caret, if they are the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) anchor: usize,
    /// Where the caret is.
    pub(crate) focus: TextPosition,
}

impl Selection {
    /// Nothing selected, and the caret at `at`.
    pub(crate) fn caret(at: TextPosition) -> Self {
        Self {
            anchor: at.offset,
            focus: at,
        }
    }

    /// What is selected, in the order of the text.
    pub(crate) fn range(self) -> Range<usize> {
        let focus = self.focus.offset;
        self.anchor.min(focus)..self.anchor.max(focus)
    }

    pub(crate) fn is_caret(self) -> bool {
        self.anchor == self.focus.offset
    }

    /// What a drag from `from` that came to `at`, in `to`, selects: all of
    /// both, with the caret at the far end of `to`.
    pub(crate) fn dragged(
        from: &Range<usize>,
        to: &Range<usize>,
        at: TextPosition,
    ) -> Self {
        if to.is_empty() {
            return Self {
                anchor: from.start,
                focus: at,
            };
        }
        if to.end <= from.start {
            Self {
                anchor: from.end,
                focus: TextPosition::before(to.start),
            }
        } else {
            Self {
                anchor: from.start,
                focus: TextPosition::after(to.end.max(from.end)),
            }
        }
    }
}

/// A paragraph as it is laid out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown<'a> {
    /// How far its top is below the text's.
    pub(crate) top: f64,
    /// The offset it starts at.
    pub(crate) start: usize,
    pub(crate) text: &'a str,
    pub(crate) size: Size,
    pub(crate) paragraph: &'a Paragraph,
}

/// Something to do to a text, as a key or a menu asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command<'a> {
    /// Types text in place of the selection. If an input method is
    /// composing, this is what it settled on.
    Insert(&'a str),
    /// Puts text in place of the selection, undone on its own.
    Paste(&'a str),
    /// Deletes the selection, or from the caret if there is none.
    Delete(Direction, Reach),
    /// Moves the caret, leaving nothing selected.
    Move(Move),
    /// Moves the caret, selecting what it passes.
    Select(Move),
    SelectAll,
    Undo,
    Redo,
}

/// Which way of the caret, as the text is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Back,
    Forward,
}

/// How much to delete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    Letter,
    Word,
    /// To the end of the line as it is wrapped, or its start.
    Line,
}

/// Where to move the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    /// One letter to the left, as the text is drawn.
    Left,
    Right,
    /// One word to the left. Unlike letters, words are taken in the order
    /// they are read, by the direction their paragraph has.
    WordLeft,
    WordRight,
    /// The start of the line as it is wrapped.
    LineStart,
    LineEnd,
    /// This many lines down, or up if negative, as near as can be to where
    /// on its line the caret was. The text's end is past the last line.
    Lines(isize),
    ParagraphStart,
    ParagraphEnd,
    Start,
    End,
}

/// What came of a [`Command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    /// Nothing: an input method is composing, and the text is its until it
    /// is done. What asked is left for others to handle.
    Refused,
    /// It was done, if there was anything to do, and changed these
    /// paragraphs, if any.
    Taken(Option<Splice>),
}

/// Text an input method is composing, in the text but not yet entered.
#[derive(Debug)]
struct Composition {
    /// Where it is.
    range: Range<usize>,
    /// What was selected and it is in place of.
    displaced: String,
    /// What was selected before it.
    before: Selection,
}

/// A text being edited.
///
/// Its layout is made when something asks where things are, and kept for
/// each paragraph until an edit touches it.
#[derive(Debug)]
pub(crate) struct Editor {
    buffer: Buffer,
    lines: Lines,
    word_stop: WordStop,
    style: LayoutStyle,
    /// The fonts the paragraphs were shaped with.
    revision: u64,
    selection: Selection,
    /// Where on its line the caret started moving up or down from.
    goal: Option<f64>,
    history: History,
    composition: Option<Composition>,
}

impl Editor {
    /// No text, for a field of `lines` where a step of a word goes to
    /// `word_stop`.
    pub(crate) fn new(lines: Lines, word_stop: WordStop) -> Self {
        Self {
            buffer: Buffer::new(""),
            lines,
            word_stop,
            style: LayoutStyle::default(),
            revision: 0,
            selection: Selection::default(),
            goal: None,
            history: History::default(),
            composition: None,
        }
    }

    pub(crate) fn text(&self) -> String {
        self.buffer.slice(0..self.buffer.len())
    }

    /// Replaces all of the text, with the caret at its end. There is no
    /// undoing past it, and anything being composed is dropped.
    pub(crate) fn set_text(&mut self, text: &str) {
        self.buffer = Buffer::new(&with_breaks(text, self.lines));
        self.history = History::default();
        self.composition = None;
        self.goal = None;
        self.selection = Selection::caret(self.end());
    }

    /// Whether there is no text.
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self.buffer.blocks(), [only] if only.text().is_empty())
    }

    pub(crate) fn lines(&self) -> Lines {
        self.lines
    }

    pub(crate) fn selection(&self) -> Selection {
        self.selection
    }

    /// Selects something else, as a pointer does, even while an input
    /// method is composing: what it settles on still goes where it was
    /// composed. Places inside a letter become its start.
    pub(crate) fn select(&mut self, selection: Selection) {
        let anchor = self.letter_start(selection.anchor);
        let focus = TextPosition {
            offset: self.letter_start(selection.focus.offset),
            ..selection.focus
        };
        self.goal = None;
        self.move_selection(Selection { anchor, focus });
    }

    /// Selects something else, after which typing is a new step to undo.
    fn move_selection(&mut self, selection: Selection) {
        self.selection = selection;
        self.history.seal();
    }

    pub(crate) fn selected_text(&self) -> String {
        self.buffer.slice(self.selection.range())
    }

    /// Where the text being composed is, if any is.
    pub(crate) fn composing(&self) -> Option<Range<usize>> {
        self.composition.as_ref().map(|it| it.range.clone())
    }

    /// Does `command`, unless an input method is composing: then it is
    /// refused, unless it is what the composing came to.
    pub(crate) fn apply(
        &mut self,
        command: Command<'_>,
        fonts: &mut FontSystem,
    ) -> Reply {
        if self.composition.is_some()
            && !matches!(command, Command::Insert(_))
        {
            return Reply::Refused;
        }
        let splice = match command {
            Command::Insert(text) => self.put(text, Kind::Typed),
            Command::Paste(text) => self.put(text, Kind::Alone),
            Command::Delete(direction, reach) => {
                self.delete(direction, reach, fonts)
            }
            Command::Move(to) => {
                let focus = self
                    .selection_edge(to, fonts)
                    .unwrap_or_else(|| self.destination(to, fonts));
                self.move_selection(Selection::caret(focus));
                None
            }
            Command::Select(to) => {
                let focus = self.destination(to, fonts);
                self.move_selection(Selection {
                    focus,
                    ..self.selection
                });
                None
            }
            Command::SelectAll => {
                self.select(Selection {
                    anchor: 0,
                    focus: self.end(),
                });
                None
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
        };
        Reply::Taken(splice)
    }

    #[cfg(test)]
    pub(super) fn blocks(&self) -> &[super::buffer::Block] {
        self.buffer.blocks()
    }

    /// How many steps can be undone.
    #[cfg(test)]
    pub(super) fn steps(&self) -> usize {
        self.history.len()
    }

    // Changing the text.

    /// Puts `text` in place of what is being composed, or else of the
    /// selection.
    fn put(&mut self, text: &str, kind: Kind) -> Option<Splice> {
        let text = with_breaks(text, self.lines);
        let composed = self.composition.take();
        let (range, before) = match &composed {
            Some(it) => (it.range.clone(), it.before),
            None => (self.selection.range(), self.selection),
        };
        if range.is_empty() && text.is_empty() {
            return None;
        }
        let at = range.start;
        let (removed, splice) = self.buffer.replace(range, &text);
        let removed = composed.map_or(removed, |it| it.displaced);
        self.record(Change {
            at,
            removed,
            after: caret_after(at, &text),
            inserted: text.into_owned(),
            before,
            kind,
        });
        Some(splice)
    }

    /// Takes in a change made to the text, and puts the caret after it.
    fn record(&mut self, change: Change) {
        self.selection = change.after;
        self.goal = None;
        if !(change.removed.is_empty() && change.inserted.is_empty())
        {
            self.history.record(change);
        }
    }

    fn delete(
        &mut self,
        direction: Direction,
        reach: Reach,
        fonts: &mut FontSystem,
    ) -> Option<Splice> {
        let mut range = self.selection.range();
        let mut kind = Kind::Alone;
        if range.is_empty() {
            range = self.reached(direction, reach, fonts);
            kind = match direction {
                Direction::Back => Kind::DeletedBack,
                Direction::Forward => Kind::DeletedForward,
            };
        }
        if range.is_empty() {
            return None;
        }
        let at = range.start;
        let (removed, splice) = self.buffer.replace(range, "");
        self.record(Change {
            at,
            removed,
            inserted: String::new(),
            before: self.selection,
            after: caret_after(at, ""),
            kind,
        });
        Some(splice)
    }

    /// What is `reach` from the caret in `direction`. At the end of its
    /// line, one letter is, so that there is always something to delete.
    fn reached(
        &mut self,
        direction: Direction,
        reach: Reach,
        fonts: &mut FontSystem,
    ) -> Range<usize> {
        let at = self.selection.focus.offset;
        let to = match (reach, direction) {
            (Reach::Line, Direction::Back) => {
                self.destination(Move::LineStart, fonts).offset
            }
            (Reach::Line, Direction::Forward) => {
                self.destination(Move::LineEnd, fonts).offset
            }
            (Reach::Word, _) => self.word_from(at, direction),
            (Reach::Letter, _) => at,
        };
        let to = if to == at {
            self.letter_from(at, direction)
        } else {
            to
        };
        at.min(to)..at.max(to)
    }

    /// The place one letter from `at` in `direction`, or `at` at the end
    /// of the text. A line break is a letter.
    fn letter_from(&self, at: usize, direction: Direction) -> usize {
        self.step(at, direction, |text, within| match direction {
            Direction::Back => letter_before(text, within),
            Direction::Forward => letter_after(text, within),
        })
    }

    /// The place one word from `at` in `direction`, or `at` at the end of
    /// the text. A line break is a word.
    fn word_from(&self, at: usize, direction: Direction) -> usize {
        let stop = self.word_stop;
        self.step(at, direction, |text, within| match direction {
            Direction::Back => word_before(text, within, stop),
            Direction::Forward => word_after(text, within, stop),
        })
    }

    /// Where `within` goes from `at` in the text of its paragraph, or past
    /// the line break beside `at`.
    fn step(
        &self,
        at: usize,
        direction: Direction,
        within: impl FnOnce(&str, usize) -> usize,
    ) -> usize {
        let (block, from) = self.buffer.locate(at);
        let text = self.buffer.blocks()[block].text();
        match direction {
            Direction::Back if from == 0 => at.saturating_sub(1),
            Direction::Forward if from == text.len() => {
                (at + 1).min(self.buffer.len())
            }
            _ => at - from + within(text, from),
        }
    }

    fn undo(&mut self) -> Option<Splice> {
        let change = self.history.undo()?;
        let range = change.at..change.at + change.inserted.len();
        let (_, splice) = self.buffer.replace(range, &change.removed);
        self.selection = change.before;
        self.goal = None;
        Some(splice)
    }

    fn redo(&mut self) -> Option<Splice> {
        let change = self.history.redo()?;
        let range = change.at..change.at + change.removed.len();
        let (_, splice) =
            self.buffer.replace(range, &change.inserted);
        self.selection = change.after;
        self.goal = None;
        Some(splice)
    }

    // Composing.

    /// Shows `text`, which an input method is composing, in place of the
    /// selection or of what it last showed. `selected` is what it has
    /// selected of it. No text ends the composing, as window systems have
    /// it: what was selected is back until something is entered.
    pub(crate) fn compose(
        &mut self,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> Option<Splice> {
        if text.is_empty() {
            return self.cancel_composition();
        }
        let text = with_breaks(text, self.lines);
        let mut composition =
            self.composition.take().unwrap_or_else(|| {
                let range = self.selection.range();
                Composition {
                    displaced: self.buffer.slice(range.clone()),
                    range,
                    before: self.selection,
                }
            });
        let start = composition.range.start;
        let (_, splice) =
            self.buffer.replace(composition.range, &text);
        composition.range = start..start + text.len();
        self.composition = Some(composition);
        let selected = selected.map_or_else(
            || caret_after(start, &text),
            |range| Selection {
                anchor: start + letter_start(&text, range.start),
                focus: TextPosition::after(
                    start + letter_start(&text, range.end),
                ),
            },
        );
        self.select(selected);
        Some(splice)
    }

    /// Enters the text being composed as it shows, as when the field loses
    /// focus.
    pub(crate) fn finish_composition(&mut self) {
        if let Some(composition) = self.composition.take() {
            let at = composition.range.start;
            let inserted = self.buffer.slice(composition.range);
            self.record(Change {
                at,
                removed: composition.displaced,
                before: composition.before,
                after: caret_after(at, &inserted),
                inserted,
                kind: Kind::Typed,
            });
        }
    }

    /// Takes the text being composed out again, and puts back what was
    /// there.
    pub(crate) fn cancel_composition(&mut self) -> Option<Splice> {
        let composition = self.composition.take()?;
        let (_, splice) = self
            .buffer
            .replace(composition.range, &composition.displaced);
        self.selection = composition.before;
        self.goal = None;
        Some(splice)
    }

    // Where things are.

    /// Lays text out in `style`, but still to the width last given to
    /// [`wrap`](Self::wrap).
    pub(crate) fn set_style(&mut self, style: LayoutStyle) -> bool {
        let style = LayoutStyle {
            wrap_width: self.style.wrap_width,
            ..style
        };
        let changed = style != self.style;
        if changed {
            self.style = style;
            self.buffer.unshape();
        }
        changed
    }

    /// Wraps lines to `width`, or none if it is zero.
    pub(crate) fn wrap(&mut self, width: f64) {
        if width != self.style.wrap_width {
            self.style.wrap_width = width;
            self.buffer.rewrap();
        }
    }

    /// The size of all of the text. Shapes only paragraphs that changed.
    pub(crate) fn size(&mut self, fonts: &mut FontSystem) -> Size {
        self.use_fonts(fonts);
        let mut size = Size::ZERO;
        for block in self.buffer.blocks_mut() {
            let Size { width, height } =
                block.size(fonts, &self.style);
            if width > size.width {
                size.width = width;
            }
            size.height += height;
        }
        size
    }

    /// The paragraphs, from the top, as [`size`](Self::size) last laid
    /// them out. One changed since then is left out.
    pub(crate) fn paragraphs(
        &self,
    ) -> impl Iterator<Item = Shown<'_>> {
        let (mut top, mut start) = (0.0, 0);
        self.buffer.blocks().iter().filter_map(move |block| {
            let text = block.text();
            let at = (top, start);
            start += text.len() + 1;
            let (paragraph, size) = block.laid_out()?;
            top += size.height;
            Some(Shown {
                top: at.0,
                start: at.1,
                text,
                size,
                paragraph,
            })
        })
    }

    /// The word or paragraph at `at`, if that is the `unit`.
    pub(crate) fn around(
        &self,
        at: TextPosition,
        unit: Unit,
    ) -> Range<usize> {
        let (index, offset) = self.buffer.locate(at.offset);
        let start = at.offset.min(self.buffer.len()) - offset;
        let within = TextPosition { offset, ..at };
        let text = self.buffer.blocks()[index].text();
        let range = unit.around(text, within);
        start + range.start..start + range.end
    }

    /// The place nearest `point`, from the top left of the text.
    pub(crate) fn hit(
        &mut self,
        point: Point,
        fonts: &mut FontSystem,
    ) -> TextPosition {
        self.use_fonts(fonts);
        let last = self.buffer.blocks().len() - 1;
        let (mut start, mut top) = (0, 0.0);
        for (index, block) in
            self.buffer.blocks_mut().iter_mut().enumerate()
        {
            let height = block.size(fonts, &self.style).height;
            if index == last || point.y < top + height {
                let point = Point::new(point.x, point.y - top);
                let paragraph = block.paragraph(fonts, &self.style);
                return from_start(paragraph.hit(point), start);
            }
            top += height;
            start += block.text().len() + 1;
        }
        self.end()
    }

    /// Where the caret is drawn, from the top left of the text. It has no
    /// width.
    pub(crate) fn caret(&mut self, fonts: &mut FontSystem) -> Rect {
        self.use_fonts(fonts);
        let focus = self.selection.focus;
        let (index, within) = self.buffer.locate(focus.offset);
        let (above, rest) =
            self.buffer.blocks_mut().split_at_mut(index);
        let top: f64 = above
            .iter_mut()
            .map(|block| block.size(fonts, &self.style).height)
            .sum();
        let at = TextPosition {
            offset: within,
            ..focus
        };
        rest[0].paragraph(fonts, &self.style).caret(at)
            + Vec2::new(0.0, top)
    }

    /// Forgets layouts made with other fonts than `fonts` has now.
    pub(super) fn use_fonts(&mut self, fonts: &FontSystem) {
        if self.revision != fonts.revision() {
            self.revision = fonts.revision();
            self.buffer.unshape();
        }
    }

    fn paragraph(
        &mut self,
        index: usize,
        fonts: &mut FontSystem,
    ) -> &Paragraph {
        self.use_fonts(fonts);
        self.buffer.blocks_mut()[index].paragraph(fonts, &self.style)
    }

    fn end(&self) -> TextPosition {
        TextPosition::after(self.buffer.len())
    }

    /// The start of the letter `offset` is inside, or `offset` if it is
    /// between two.
    fn letter_start(&self, offset: usize) -> usize {
        let (index, within) = self.buffer.locate(offset);
        let text = self.buffer.blocks()[index].text();
        self.buffer.start_of(index) + letter_start(text, within)
    }

    // Moving.

    /// The end of the selection that `to` leaves the caret at, if it is
    /// one that only leaves the selection.
    fn selection_edge(
        &mut self,
        to: Move,
        fonts: &mut FontSystem,
    ) -> Option<TextPosition> {
        if self.selection.is_caret()
            || !matches!(to, Move::Left | Move::Right)
        {
            return None;
        }
        self.goal = None;
        let range = self.selection.range();
        let (index, _) =
            self.buffer.locate(self.selection.focus.offset);
        let rtl = self.paragraph(index, fonts).is_rtl();
        Some(if (to == Move::Left) != rtl {
            TextPosition::before(range.start)
        } else {
            TextPosition::after(range.end)
        })
    }

    /// Where `to` takes the caret from where it is.
    fn destination(
        &mut self,
        to: Move,
        fonts: &mut FontSystem,
    ) -> TextPosition {
        let goal = self.goal.take();
        let focus = self.selection.focus;
        let (index, within) = self.buffer.locate(focus.offset);
        let start = focus.offset - within;
        let at = TextPosition {
            offset: within,
            ..focus
        };
        match to {
            Move::Left | Move::Right => self.beside(to, fonts),
            Move::WordLeft | Move::WordRight => {
                let rtl = self.paragraph(index, fonts).is_rtl();
                let direction = if (to == Move::WordLeft) != rtl {
                    Direction::Back
                } else {
                    Direction::Forward
                };
                TextPosition::before(
                    self.word_from(focus.offset, direction),
                )
            }
            Move::LineStart => from_start(
                self.paragraph(index, fonts).line_start(at),
                start,
            ),
            Move::LineEnd => from_start(
                self.paragraph(index, fonts).line_end(at),
                start,
            ),
            Move::Lines(lines) => {
                let paragraph = self.paragraph(index, fonts);
                let goal =
                    goal.unwrap_or_else(|| paragraph.caret(at).x0);
                let line = paragraph.line_of(at) as isize;
                self.goal = Some(goal);
                self.on_line(
                    index,
                    line.saturating_add(lines),
                    goal,
                    fonts,
                )
            }
            Move::ParagraphStart => TextPosition::before(start),
            Move::ParagraphEnd => {
                let text = self.buffer.blocks()[index].text();
                TextPosition::after(start + text.len())
            }
            Move::Start => TextPosition::before(0),
            Move::End => self.end(),
        }
    }

    /// The place one letter to the left or right, as `to` says. Past the
    /// end of a paragraph, it is where the next one is come to from that
    /// side.
    fn beside(
        &mut self,
        to: Move,
        fonts: &mut FontSystem,
    ) -> TextPosition {
        let left = to == Move::Left;
        let focus = self.selection.focus;
        let (index, within) = self.buffer.locate(focus.offset);
        let paragraph = self.paragraph(index, fonts);
        let at = TextPosition {
            offset: within,
            ..focus
        };
        let next = if left {
            paragraph.left_of(at)
        } else {
            paragraph.right_of(at)
        };
        if let Some(next) = next {
            return from_start(next, focus.offset - within);
        }
        let (index, line) = if left != paragraph.is_rtl() {
            match index.checked_sub(1) {
                Some(above) => (above, usize::MAX),
                None => return focus,
            }
        } else if index + 1 < self.buffer.blocks().len() {
            (index + 1, 0)
        } else {
            return focus;
        };
        let side = if left {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        };
        let place = self.paragraph(index, fonts).hit_line(line, side);
        from_start(place, self.buffer.start_of(index))
    }

    /// The place nearest `x` on the line `line` down from the first of
    /// paragraph `index`, or the end of the text it is past.
    fn on_line(
        &mut self,
        mut index: usize,
        mut line: isize,
        x: f64,
        fonts: &mut FontSystem,
    ) -> TextPosition {
        while line < 0 {
            let Some(above) = index.checked_sub(1) else {
                return TextPosition::before(0);
            };
            index = above;
            line +=
                self.paragraph(index, fonts).line_count() as isize;
        }
        loop {
            let paragraph = self.paragraph(index, fonts);
            let count = paragraph.line_count() as isize;
            if line < count {
                let place = paragraph.hit_line(line as usize, x);
                return from_start(
                    place,
                    self.buffer.start_of(index),
                );
            }
            if index + 1 == self.buffer.blocks().len() {
                return self.end();
            }
            index += 1;
            line -= count;
        }
    }
}

/// `at`, a place in a paragraph, in the text it starts at `start` of.
fn from_start(at: TextPosition, start: usize) -> TextPosition {
    TextPosition {
        offset: start + at.offset,
        ..at
    }
}

/// The caret after `text`, put in at `at`.
fn caret_after(at: usize, text: &str) -> Selection {
    Selection::caret(TextPosition {
        offset: at + text.len(),
        // Beside what was typed, or what is left.
        affinity: if text.is_empty() {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        },
    })
}
