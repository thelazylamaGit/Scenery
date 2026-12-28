//! Text kept as the shaper left it, to break again and to ask where
//! things are.

use kurbo::{Point, Rect, Size};
use parley::editing::{Cursor, Selection};
use parley::{AlignmentOptions, BreakReason, Cluster, Layout};
use std::ops::Range;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

pub use parley::Affinity;

use crate::{FontData, Glyph, GlyphRun, PreparedText, TextAlign};

/// How wide a highlighted line break is, in heights of its line's text.
const BREAK_WIDTH: f32 = 0.25;

/// A place between two letters of a text, where a caret can be.
///
/// Where a line wraps, and where the direction of writing changes, one
/// offset is drawn in two places: beside the letter before it and beside
/// the one after. The affinity says which.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextPosition {
    /// The bytes of the text before it.
    pub offset: usize,
    /// Which letter it is beside: the one after it
    /// ([`Downstream`](Affinity::Downstream)) or before it.
    pub affinity: Affinity,
}

impl TextPosition {
    /// The place at `offset`, beside the letter after it.
    #[must_use]
    pub const fn before(offset: usize) -> Self {
        Self {
            offset,
            affinity: Affinity::Downstream,
        }
    }

    /// The place at `offset`, beside the letter before it.
    #[must_use]
    pub const fn after(offset: usize) -> Self {
        Self {
            offset,
            affinity: Affinity::Upstream,
        }
    }
}

impl From<Cursor> for TextPosition {
    fn from(cursor: Cursor) -> Self {
        Self {
            offset: cursor.index(),
            affinity: cursor.affinity(),
        }
    }
}

/// Shaped text that can be broken into lines of another width without
/// shaping it again, and asked where its letters are.
///
/// Made by [`FontSystem::paragraph`](crate::FontSystem::paragraph).
/// Coordinates are from its top-left corner, y down. It doesn't hold its
/// text.
///
/// A letter is what a reader takes for one (a grapheme cluster), such as
/// an "e" and its combining accent. The offsets it gives are never inside
/// one, and those given to it are rounded down to the start of one.
///
/// ```
/// use scenery_text::{FIRA_SANS, FontSystem, LayoutStyle, TextPosition};
///
/// let mut fonts = FontSystem::bundled(FIRA_SANS);
/// let mut text =
///     fonts.paragraph("two words", &LayoutStyle::default());
/// let caret = text.caret(TextPosition::before(4));
/// assert_eq!(text.hit(caret.center()).offset, 4);
///
/// let one_line = text.size();
/// text.wrap(one_line.width * 0.75);
/// assert_eq!(text.line_count(), 2);
/// ```
#[derive(Clone, Debug)]
pub struct Paragraph {
    layout: Layout<()>,
    align: TextAlign,
    /// What it is broken to, as [`wrap`](Self::wrap) takes it.
    width: f64,
    /// Its letters of more than one `char`, in order. The shaper may stop
    /// inside these, if the font has no one glyph for them.
    compound: Vec<Range<usize>>,
}

/// Where the parts of a line's letters are, down from the top of the text:
/// from [`Paragraph::letter_lines`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LetterLines {
    /// The top of the font's tallest letters.
    pub ascent: f64,
    /// The top of its capitals; the ascent if the font doesn't say.
    pub capitals: f64,
    /// The top of its "x"; the ascent if the font doesn't say.
    pub x: f64,
    /// What letters stand on.
    pub baseline: f64,
    /// The bottom of those that go below that.
    pub descent: f64,
}

impl Paragraph {
    /// Breaks `layout`, just shaped from `source`, to `width`.
    pub(crate) fn new(
        layout: Layout<()>,
        source: &str,
        align: TextAlign,
        width: f64,
    ) -> Self {
        let mut paragraph = Self {
            layout,
            align,
            width,
            compound: compound_letters(source),
        };
        paragraph.break_lines();
        paragraph
    }

    /// Text with no lines, for a style that can't be laid out.
    pub(crate) fn empty() -> Self {
        Self {
            layout: Layout::default(),
            align: TextAlign::Left,
            width: 0.0,
            compound: Vec::new(),
        }
    }

    /// Its runs as shaped, for what they were shaped with.
    #[cfg(debug_assertions)]
    pub(crate) fn shaped_runs(
        &self,
    ) -> impl Iterator<Item = parley::layout::Run<'_, ()>> {
        self.layout.lines().flat_map(|line| line.runs())
    }

    /// Breaks it into lines at most `width` wide, or only at its own line
    /// breaks if `width` is zero. Does nothing if it is already so.
    pub fn wrap(&mut self, width: f64) {
        // Without lines it couldn't be laid out, at any width.
        if width != self.width && !self.layout.is_empty() {
            self.width = width;
            self.break_lines();
        }
    }

    fn break_lines(&mut self) {
        let width = (self.width > 0.0).then_some(self.width as f32);
        self.layout.break_all_lines(width);
        self.layout.align(
            match self.align {
                TextAlign::Left => parley::Alignment::Left,
                TextAlign::Center => parley::Alignment::Center,
                TextAlign::Right => parley::Alignment::Right,
            },
            AlignmentOptions::default(),
        );
    }

    /// The width of its longest line and the height of them all.
    #[must_use]
    pub fn size(&self) -> Size {
        Size::new(
            f64::from(self.layout.width()),
            f64::from(self.layout.height()),
        )
    }

    /// Where its lines are. They line up in the width it is wrapped to,
    /// so centred lines may start to the right of zero.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.line_boxes()
            .reduce(|all, line| all.union(line))
            .unwrap_or_default()
    }

    /// Whether `point` is over one of its lines, rather than beside a
    /// short one.
    #[must_use]
    pub fn contains(&self, point: Point) -> bool {
        self.line_boxes().any(|line| line.contains(point))
    }

    /// Where each line is, without the spaces it ends with.
    fn line_boxes(&self) -> impl Iterator<Item = Rect> {
        self.layout.lines().map(|line| {
            let at = line.metrics();
            let width = at.advance - at.trailing_whitespace;
            Rect::new(
                f64::from(at.offset),
                f64::from(at.block_min_coord),
                f64::from(at.offset + width),
                f64::from(at.block_max_coord),
            )
        })
    }

    /// Where the parts of line `line`'s letters are, down from the top of
    /// the text, going by the font the line starts in. `None` past the
    /// last line.
    #[must_use]
    pub fn letter_lines(&self, line: usize) -> Option<LetterLines> {
        let line = self.layout.get(line)?;
        let at = line.metrics();
        let font = line.runs().next().map(|run| *run.metrics());
        let above = |height: Option<f32>| {
            f64::from(at.baseline - height.unwrap_or(at.ascent))
        };
        Some(LetterLines {
            ascent: above(font.map(|font| font.ascent)),
            capitals: above(font.and_then(|font| font.cap_height)),
            x: above(font.and_then(|font| font.x_height)),
            baseline: at.baseline.into(),
            descent: f64::from(
                at.baseline
                    + font.map_or(at.descent, |font| font.descent),
            ),
        })
    }

    /// How many lines it has. Empty text has one.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.layout.len()
    }

    /// Whether it reads from right to left, as its first letter with a
    /// direction does.
    #[must_use]
    pub fn is_rtl(&self) -> bool {
        self.layout.is_rtl()
    }

    /// The letter `offset` is inside, if it isn't between two.
    fn letter_around(&self, offset: usize) -> Option<&Range<usize>> {
        let next = self
            .compound
            .partition_point(|letter| letter.end <= offset);
        self.compound.get(next).filter(|it| it.start < offset)
    }

    fn cursor(&self, at: TextPosition) -> Cursor {
        let offset = self
            .letter_around(at.offset)
            .map_or(at.offset, |letter| letter.start);
        Cursor::from_byte_index(&self.layout, offset, at.affinity)
    }

    /// The place nearest `point`: on the first line if it is above it
    /// all, and on the last if it is below.
    #[must_use]
    pub fn hit(&self, point: Point) -> TextPosition {
        let line = self
            .layout
            .lines()
            .position(|line| {
                point.y < f64::from(line.metrics().block_max_coord)
            })
            .unwrap_or(self.line_count().saturating_sub(1));
        self.hit_line(line, point.x)
    }

    /// The place on line `line` nearest `x`. The last line stands for any
    /// after it.
    #[must_use]
    pub fn hit_line(&self, line: usize, x: f64) -> TextPosition {
        let last = self.line_count().saturating_sub(1);
        let Some(line) = self.layout.get(line.min(last)) else {
            return TextPosition::default();
        };
        let at = line.metrics();
        let middle = (at.block_min_coord + at.block_max_coord) / 2.0;
        let hit: TextPosition =
            Cursor::from_point(&self.layout, x as f32, middle).into();
        let Some(letter) = self.letter_around(hit.offset) else {
            return hit;
        };
        let sides = [
            TextPosition::before(letter.start),
            TextPosition::after(letter.end),
        ];
        let [start, end] =
            sides.map(|side| (self.caret(side).x0 - x).abs());
        sides[usize::from(end < start)]
    }

    /// Where a caret at `at` is drawn: as tall as its line, and of no
    /// width. Beside a space that hangs past the end of a wrapped line, it
    /// is kept within the width wrapped to.
    #[must_use]
    pub fn caret(&self, at: TextPosition) -> Rect {
        let cursor = self.cursor(at);
        let at = self.beside_letter(cursor).unwrap_or_else(|| {
            let at = cursor.geometry(&self.layout, 0.0);
            Rect::new(at.x0, at.y0, at.x1, at.y1)
        });
        let mut x = at.x0;
        if self.width > 0.0 {
            // A letter wider than the width may reach past it.
            x = x.clamp(0.0, self.width.max(self.size().width));
        }
        Rect::new(x, at.y0, x, at.y1)
    }

    /// Where `cursor` is drawn, if a letter is beside it on its line. Asked
    /// this, parley goes by the letter drawn to its left, which at the
    /// start of a line is one on the line above, unless both lines are
    /// read left to right.
    fn beside_letter(&self, cursor: Cursor) -> Option<Rect> {
        let letter = |at| Cluster::from_byte_index(&self.layout, at);
        let index = cursor.index();
        let after = letter(index).map(|letter| {
            let right = letter.is_rtl();
            (letter, right)
        });
        let before = || {
            let letter = letter(index.checked_sub(1)?)?;
            let right = !letter.is_rtl();
            (!letter.is_hard_line_break()).then_some((letter, right))
        };
        let (letter, right) = match cursor.affinity() {
            Affinity::Upstream => before().or(after)?,
            Affinity::Downstream => after.or_else(before)?,
        };
        let mut x = letter.visual_offset()?;
        if right {
            x += letter.advance();
        }
        let line = letter.line();
        let at = line.metrics();
        Some(Rect::new(
            x.into(),
            at.block_min_coord.into(),
            x.into(),
            at.block_max_coord.into(),
        ))
    }

    /// The line a caret at `at` is on.
    #[must_use]
    pub fn line_of(&self, at: TextPosition) -> usize {
        let caret = self.caret(at);
        let middle = caret.center().y;
        self.layout
            .lines()
            .position(|line| {
                middle < f64::from(line.metrics().block_max_coord)
            })
            .unwrap_or(self.line_count().saturating_sub(1))
    }

    /// The start of the line `at` is on.
    #[must_use]
    pub fn line_start(&self, at: TextPosition) -> TextPosition {
        Selection::from(self.cursor(at))
            .line_start(&self.layout, false)
            .focus()
            .into()
    }

    /// The end of the line `at` is on.
    #[must_use]
    pub fn line_end(&self, at: TextPosition) -> TextPosition {
        Selection::from(self.cursor(at))
            .line_end(&self.layout, false)
            .focus()
            .into()
    }

    /// The place one letter to the left of `at` as it is drawn, or `None`
    /// at the left end of the first line (the last, read right to left).
    #[must_use]
    pub fn left_of(&self, at: TextPosition) -> Option<TextPosition> {
        self.beside(at, Cursor::previous_visual)
    }

    /// The place one letter to the right of `at` as it is drawn, or `None`
    /// at the right end of the last line (the first, read right to left).
    #[must_use]
    pub fn right_of(&self, at: TextPosition) -> Option<TextPosition> {
        self.beside(at, Cursor::next_visual)
    }

    fn beside(
        &self,
        at: TextPosition,
        step: fn(&Cursor, &Layout<()>) -> Cursor,
    ) -> Option<TextPosition> {
        let start = self.cursor(at);
        let mut cursor = start;
        // Where a line wraps, parley stops at both places the one offset
        // is drawn. That is no step to someone reading, so take another.
        while cursor.index() == start.index()
            || self.letter_around(cursor.index()).is_some()
        {
            let next = step(&cursor, &self.layout);
            if next == cursor {
                return None;
            }
            cursor = next;
        }
        // Past a wrapped line's last letter is the start of the next.
        let to = TextPosition::from(cursor);
        let below = TextPosition::before(to.offset);
        let wraps = to.affinity == Affinity::Upstream
            && self.line_of(below) != self.line_of(to);
        Some(if wraps { below } else { to })
    }

    /// Calls `f` with the boxes that highlight `range`: one for each line
    /// it is on, or more where the direction of writing changes.
    ///
    /// A line break in it shows as a space after its line.
    pub fn highlight(
        &self,
        range: Range<usize>,
        mut f: impl FnMut(Rect),
    ) {
        let whole = |offset| {
            self.letter_around(offset)
                .map_or(offset, |letter| letter.start)
        };
        let range = whole(range.start)..whole(range.end);
        for line in self.layout.lines() {
            let text = line.text_range();
            if text.end <= range.start {
                continue;
            }
            if text.start >= range.end {
                break;
            }
            let at = line.metrics();
            let mut highlight = |from: f32, to: f32| {
                if to > from {
                    f(Rect::new(
                        from.into(),
                        at.block_min_coord.into(),
                        to.into(),
                        at.block_max_coord.into(),
                    ));
                }
            };
            let (mut from, mut x) = (at.offset, at.offset);
            if range.start <= text.start && text.end <= range.end {
                x += at.advance;
            } else {
                for run in line.runs() {
                    for part in run.visual_clusters() {
                        let start = part.text_range().start;
                        if range.contains(&start) {
                            x += part.advance();
                        } else {
                            highlight(from, x);
                            x += part.advance();
                            from = x;
                        }
                    }
                }
            }
            if line.break_reason() == BreakReason::Explicit
                && text.end <= range.end
            {
                x += (at.ascent + at.descent) * BREAK_WIDTH;
            }
            highlight(from, x);
        }
    }

    /// The letters on line `line`, in the order they are read: the bytes
    /// of each, and the box it is drawn in, as tall as the line. There are
    /// none on a line past the last.
    pub fn letters(
        &self,
        line: usize,
    ) -> impl Iterator<Item = (Range<usize>, Rect)> {
        let mut letters: Vec<(Range<usize>, Rect)> = Vec::new();
        if let Some(line) = self.layout.get(line) {
            let at = line.metrics();
            let (top, bottom) = (
                f64::from(at.block_min_coord),
                f64::from(at.block_max_coord),
            );
            let mut left = f64::from(at.offset);
            for run in line.runs() {
                let right = left + f64::from(run.advance());
                // Read from whichever side it is written from.
                let mut from =
                    if run.is_rtl() { right } else { left };
                for part in run.clusters() {
                    let advance = f64::from(part.advance());
                    let to = if run.is_rtl() {
                        from - advance
                    } else {
                        from + advance
                    };
                    let place =
                        Rect::new(from, top, to, bottom).abs();
                    let range = part.text_range();
                    from = to;
                    match letters.last_mut() {
                        Some((whole, all))
                            if self
                                .letter_around(range.start)
                                .is_some() =>
                        {
                            whole.end = range.end;
                            *all = all.union(place);
                        }
                        _ => letters.push((range, place)),
                    }
                }
                left = right;
            }
            // Runs are in the order they are drawn.
            letters.sort_by_key(|(range, _)| range.start);
        }
        letters.into_iter()
    }

    /// How many bytes of its text fit in `width` when it is on one line,
    /// in whole letters: at least the first.
    #[must_use]
    pub fn fitting(&self, width: f64) -> usize {
        // Lines, and the runs on them, are in the order they are drawn;
        // what is kept is the start of what is read.
        let mut letters: Vec<(Range<usize>, f32)> = Vec::new();
        let runs = self.layout.lines().flat_map(|line| line.runs());
        for run in runs {
            for part in run.clusters() {
                let range = part.text_range();
                match letters.last_mut() {
                    // parley splits a ligature, which is drawn whole.
                    Some((whole, advance))
                        if part.is_ligature_continuation()
                            || self
                                .letter_around(range.start)
                                .is_some() =>
                    {
                        whole.end = range.end;
                        *advance += part.advance();
                    }
                    _ => letters.push((range, part.advance())),
                }
            }
        }
        letters.sort_unstable_by_key(|(range, _)| range.start);
        let first = letters.first().map_or(0, |(range, _)| range.end);
        letters
            .iter()
            .scan(0.0, |taken, (range, advance)| {
                *taken += f64::from(*advance);
                (*taken <= width).then_some(range.end)
            })
            .last()
            .unwrap_or(first)
    }

    /// Its glyphs, in runs of one font, line by line as they are drawn.
    pub fn runs(&self) -> impl Iterator<Item = ParagraphRun<'_>> {
        self.layout.lines().flat_map(|line| {
            let baseline = line.metrics().baseline;
            line.runs().scan(line.metrics().offset, move |x, run| {
                let start = *x;
                *x += run.advance();
                Some(ParagraphRun {
                    run,
                    x: start,
                    baseline,
                })
            })
        })
    }

    /// The glyphs alone, each with the part of `source` it draws.
    pub(crate) fn prepared(&self, source: Arc<str>) -> PreparedText {
        let mut runs = Vec::new();
        for line in self.layout.lines() {
            let at = line.metrics();
            let (top, bottom) =
                (at.baseline - at.ascent, at.baseline + at.descent);
            let mut x = at.offset;
            for run in line.runs() {
                runs.push(prepared_run(
                    &run,
                    x,
                    at.baseline,
                    top,
                    bottom,
                ));
                x += run.advance();
            }
        }
        PreparedText {
            source,
            runs,
            size: self.size(),
        }
    }
}

/// The letters of `source` that are more than one `char`.
fn compound_letters(source: &str) -> Vec<Range<usize>> {
    // Most text is ASCII, where a Windows line break is the only one.
    if source.bytes().all(|byte| byte.is_ascii() && byte != b'\r') {
        return Vec::new();
    }
    source
        .grapheme_indices(true)
        .filter(|(_, letter)| letter.chars().nth(1).is_some())
        .map(|(at, letter)| at..at + letter.len())
        .collect()
}

/// `run`'s glyphs, drawn from `x`, on a line from `top` to `bottom`.
fn prepared_run(
    run: &parley::Run<'_, ()>,
    mut x: f32,
    baseline: f32,
    top: f32,
    bottom: f32,
) -> GlyphRun {
    let clusters: Vec<Cluster<'_, ()>> = run.clusters().collect();
    let mut ranges: Vec<Range<usize>> =
        clusters.iter().map(Cluster::text_range).collect();
    // Parley may split a ligature into logical caret components.
    // Keep all components associated with its drawable glyph(s).
    let mut start = 0;
    while start < clusters.len() {
        let mut end = start + 1;
        while end < clusters.len()
            && clusters[end].is_ligature_continuation()
        {
            end += 1;
        }
        let range = ranges[start].start..ranges[end - 1].end;
        ranges[start..end].fill(range);
        start = end;
    }
    let mut glyphs = Vec::new();
    for (visual_index, cluster) in run.visual_clusters().enumerate() {
        let logical = run
            .visual_to_logical(visual_index)
            .expect("every visual cluster has a logical one");
        let range = &ranges[logical];
        let advance: f32 = cluster.glyphs().map(|g| g.advance).sum();
        let bounds = Rect::new(
            f64::from(x),
            f64::from(top),
            f64::from(x + advance.max(cluster.advance())),
            f64::from(bottom),
        );
        for glyph in cluster.glyphs() {
            glyphs.push(Glyph {
                id: glyph.id,
                x: x + glyph.x,
                y: baseline + glyph.y,
                source: range.clone(),
                bounds,
            });
            x += glyph.advance;
        }
    }
    GlyphRun {
        font: run.font().clone(),
        font_size: run.font_size(),
        normalized_coords: run.normalized_coords().to_vec(),
        glyphs,
    }
}

/// Glyphs of a [`Paragraph`] beside each other in one font.
#[derive(Clone)]
pub struct ParagraphRun<'a> {
    run: parley::Run<'a, ()>,
    x: f32,
    baseline: f32,
}

impl ParagraphRun<'_> {
    /// The font its glyphs are from.
    #[must_use]
    pub fn font(&self) -> &FontData {
        self.run.font()
    }

    /// The font size, in layout units per em.
    #[must_use]
    pub fn font_size(&self) -> f32 {
        self.run.font_size()
    }

    /// The font's variation coordinates, normalised (empty for a font
    /// without variations).
    #[must_use]
    pub fn normalized_coords(&self) -> &[i16] {
        self.run.normalized_coords()
    }

    /// Its glyphs from left to right.
    pub fn glyphs(
        &self,
    ) -> impl Iterator<Item = ParagraphGlyph> + Clone {
        let (mut x, baseline) = (self.x, self.baseline);
        self.run
            .visual_clusters()
            .flat_map(|cluster| cluster.glyphs())
            .map(move |glyph| {
                let at = ParagraphGlyph {
                    id: glyph.id,
                    x: x + glyph.x,
                    y: baseline + glyph.y,
                };
                x += glyph.advance;
                at
            })
    }
}

impl std::fmt::Debug for ParagraphRun<'_> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("ParagraphRun")
            .field("text", &self.run.text_range())
            .field("font_size", &self.font_size())
            .field("x", &self.x)
            .field("baseline", &self.baseline)
            .finish_non_exhaustive()
    }
}

/// One glyph of a [`ParagraphRun`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParagraphGlyph {
    /// Its ID in the run's font.
    pub id: u32,
    /// Where its origin is, horizontally.
    pub x: f32,
    /// Where its baseline is.
    pub y: f32,
}
