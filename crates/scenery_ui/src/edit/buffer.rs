//! The text as paragraphs, each with its layout once it has been needed.

use std::borrow::Cow;
use std::ops::Range;

use kurbo::Size;
use scenery_text::{FontSystem, LayoutStyle, Paragraph};

/// How many lines a text may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lines {
    /// One: line breaks put into it become spaces.
    One,
    /// Any number.
    Many,
}

/// The paragraphs an edit touched. The others kept their text and layout,
/// though those after may have a new index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Splice {
    /// The first paragraph touched.
    pub(crate) start: usize,
    /// How many there were from it on that aren't there now.
    pub(crate) removed: usize,
    /// How many are there in their place.
    pub(crate) inserted: usize,
}

/// A paragraph: text without line breaks.
#[derive(Debug)]
pub(super) struct Block {
    text: String,
    /// Boxed as most text of a long field is out of sight, and so that
    /// paragraphs after a new one are cheap to move along.
    shaped: Option<Box<Paragraph>>,
    /// The layout's size at the width last wrapped to. Kept here so that
    /// adding up a long text doesn't visit every layout.
    size: Option<Size>,
}

impl Block {
    fn new(text: String) -> Self {
        Self {
            text,
            shaped: None,
            size: None,
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Its layout and size, if they are up to date.
    pub(super) fn laid_out(&self) -> Option<(&Paragraph, Size)> {
        Some((self.shaped.as_deref()?, self.size?))
    }

    /// Whether it is laid out, at any width.
    #[cfg(test)]
    pub(super) fn is_shaped(&self) -> bool {
        self.shaped.is_some()
    }

    /// The text laid out in `style`, shaped only if it isn't yet.
    pub(super) fn paragraph(
        &mut self,
        fonts: &mut FontSystem,
        style: &LayoutStyle,
    ) -> &Paragraph {
        let paragraph = self.shaped.get_or_insert_with(|| {
            Box::new(fonts.paragraph(&self.text, style))
        });
        paragraph.wrap(style.wrap_width);
        paragraph
    }

    /// The size of the text laid out in `style`.
    #[inline]
    pub(super) fn size(
        &mut self,
        fonts: &mut FontSystem,
        style: &LayoutStyle,
    ) -> Size {
        match self.size {
            Some(size) => size,
            None => self.measure(fonts, style),
        }
    }

    /// Apart from [`size`](Self::size), which is called for every
    /// paragraph where this is for the few that changed.
    #[cold]
    #[inline(never)]
    fn measure(
        &mut self,
        fonts: &mut FontSystem,
        style: &LayoutStyle,
    ) -> Size {
        let size = self.paragraph(fonts, style).size();
        self.size = Some(size);
        size
    }

    /// Forgets the layout, as the text is no longer what it was made of.
    fn unshape(&mut self) {
        self.shaped = None;
        self.size = None;
    }
}

/// A text of one paragraph or more.
#[derive(Debug)]
pub(super) struct Buffer {
    /// Never empty: no text is one empty paragraph.
    blocks: Vec<Block>,
}

impl Buffer {
    /// `text`, whose only line breaks are `\n`s.
    pub(super) fn new(text: &str) -> Self {
        let blocks = text
            .split('\n')
            .map(|part| Block::new(part.to_owned()))
            .collect();
        Self { blocks }
    }

    pub(super) fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub(super) fn blocks_mut(&mut self) -> &mut [Block] {
        &mut self.blocks
    }

    /// Forgets every layout.
    pub(super) fn unshape(&mut self) {
        self.blocks.iter_mut().for_each(Block::unshape);
    }

    /// Has every paragraph wrapped again, to another width.
    pub(super) fn rewrap(&mut self) {
        for block in &mut self.blocks {
            block.size = None;
        }
    }

    /// How many bytes the text has.
    pub(super) fn len(&self) -> usize {
        let text: usize =
            self.blocks.iter().map(|block| block.text.len()).sum();
        text + self.blocks.len() - 1
    }

    /// The paragraph `offset` is in and where in it, both the last there
    /// are if it is past the end.
    pub(super) fn locate(&self, offset: usize) -> (usize, usize) {
        let mut within = offset;
        for (index, block) in self.blocks.iter().enumerate() {
            if within <= block.text.len() {
                return (index, within);
            }
            within -= block.text.len() + 1;
        }
        let last = self.blocks.len() - 1;
        (last, self.blocks[last].text.len())
    }

    /// The offset paragraph `index` starts at.
    pub(super) fn start_of(&self, index: usize) -> usize {
        self.blocks[..index]
            .iter()
            .map(|block| block.text.len() + 1)
            .sum()
    }

    /// The text in `range`.
    pub(super) fn slice(&self, range: Range<usize>) -> String {
        let from = self.locate(range.start);
        self.between(from, self.locate(range.end))
    }

    /// The text between two places, as [`locate`](Self::locate) has them.
    fn between(
        &self,
        (first, from): (usize, usize),
        (last, to): (usize, usize),
    ) -> String {
        if first == last {
            return self.blocks[first].text[from..to].to_owned();
        }
        let mut slice = String::new();
        slice.push_str(&self.blocks[first].text[from..]);
        for block in &self.blocks[first + 1..last] {
            slice.push('\n');
            slice.push_str(&block.text);
        }
        slice.push('\n');
        slice.push_str(&self.blocks[last].text[..to]);
        slice
    }

    /// Puts `with` in place of `range`. Returns the text that was there.
    pub(super) fn replace(
        &mut self,
        range: Range<usize>,
        with: &str,
    ) -> (String, Splice) {
        let start = self.locate(range.start);
        let end = if range.is_empty() {
            start
        } else {
            self.locate(range.end)
        };
        let removed = self.between(start, end);
        let ((first, from), (last, to)) = (start, end);
        let mut parts = with.split('\n');
        let head = parts.next().unwrap_or_default();
        let mut added: Vec<Block> =
            parts.map(|part| Block::new(part.to_owned())).collect();
        let splice = Splice {
            start: first,
            removed: last - first + 1,
            inserted: added.len() + 1,
        };
        if first == last && added.is_empty() {
            let block = &mut self.blocks[first];
            block.text.replace_range(from..to, head);
            block.unshape();
            return (removed, splice);
        }
        let tail = self.blocks[last].text.split_off(to);
        let block = &mut self.blocks[first];
        block.text.truncate(from);
        block.text.push_str(head);
        block.unshape();
        added.last_mut().unwrap_or(block).text.push_str(&tail);
        self.blocks.splice(first + 1..=last, added);
        (removed, splice)
    }
}

/// `text` with the line breaks a field of `lines` keeps: each a `\n`, or
/// a space if it has one line.
pub(super) fn with_breaks(text: &str, lines: Lines) -> Cow<'_, str> {
    // What Unicode has a line always break after.
    let is_break = |c: char| {
        matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    let (with, kept) = match lines {
        Lines::One => (' ', None),
        Lines::Many => ('\n', Some('\n')),
    };
    if !text.contains(|c| is_break(c) && Some(c) != kept) {
        return Cow::Borrowed(text);
    }
    let mut changed = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\r' && letters.peek() == Some(&'\n') {
            // The two are one break, which the second stands for.
            continue;
        }
        changed.push(if is_break(letter) { with } else { letter });
    }
    Cow::Owned(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(buffer: &Buffer) -> String {
        buffer.slice(0..buffer.len())
    }

    #[test]
    fn places_are_found_and_named_the_same() {
        let buffer = Buffer::new("one\n\nthree");
        assert_eq!(buffer.len(), 10);
        assert_eq!(buffer.blocks().len(), 3);
        let places = [(0, 0), (0, 3), (1, 0), (2, 0), (2, 5)];
        for ((block, within), offset) in
            places.into_iter().zip([0, 3, 4, 5, 10])
        {
            assert_eq!(buffer.locate(offset), (block, within));
            assert_eq!(buffer.start_of(block) + within, offset);
        }
        assert_eq!(buffer.locate(99), (2, 5));
        assert_eq!(Buffer::new("").len(), 0);
    }

    #[test]
    fn replacing_is_what_a_string_does_and_touches_only_its_paragraphs()
     {
        let source = "one\ntwo\n\nfour";
        for start in 0..=source.len() {
            for end in start..=source.len() {
                for with in ["", "x", "\n", "x\ny\nz"] {
                    let mut buffer = Buffer::new(source);
                    let blocks = |buffer: &Buffer| -> Vec<String> {
                        let texts = buffer.blocks().iter();
                        texts.map(|b| b.text().to_owned()).collect()
                    };
                    let before = blocks(&buffer);
                    let (removed, splice) =
                        buffer.replace(start..end, with);
                    let mut expected = source.to_owned();
                    expected.replace_range(start..end, with);
                    assert_eq!(text(&buffer), expected);
                    assert_eq!(removed, source[start..end]);

                    let after = blocks(&buffer);
                    let Splice {
                        start,
                        removed,
                        inserted,
                    } = splice;
                    assert_eq!(before[..start], after[..start]);
                    assert_eq!(
                        before[start + removed..],
                        after[start + inserted..]
                    );
                }
            }
        }
    }

    #[test]
    fn line_breaks_of_every_kind_become_one() {
        let many = |text| with_breaks(text, Lines::Many);
        assert_eq!(many("a\r\nb\rc\nd\u{2028}e"), "a\nb\nc\nd\ne");
        assert_eq!(many("\r\r\n\n"), "\n\n\n");
        assert!(matches!(many("a\nb\tc"), Cow::Borrowed(_)));
        let one = |text| with_breaks(text, Lines::One);
        assert_eq!(one("a\r\nb\nc"), "a b c");
        assert!(matches!(one("a b\tc"), Cow::Borrowed(_)));
    }
}
