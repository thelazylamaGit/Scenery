//! A text field's data: what is typed, and what shows while nothing is.

use std::ops::Range;

use kurbo::{Affine, Rect, Size};
use peniko::Color;
use scenery_render::{Paint, Sink};
use scenery_text::{FontSystem, LayoutStyle, TextPosition};

use crate::edit::{Editor, Lines, Shown, WordStop};
use crate::node::NodeId;
use crate::style::{BoxStyle, Overflow, TextStyle};
use crate::text::{highlighted, layout_style, paint_glyphs};

/// How many font sizes wide a field is where nothing else says: about 20
/// letters, as HTML's.
const WIDTH: f64 = 12.0;

/// scenery_text reads a width of zero as none.
const NARROWEST: f64 = 0.001;

/// How much of the text's colour a placeholder has.
const PLACEHOLDER_ALPHA: f32 = 0.5;

/// How far letters may reach out of their line, in font sizes, as accents
/// and descenders do where lines are close.
const OVERHANG: f64 = 0.25;

/// How wide a selected line break shows, in heights of its line.
const BREAK_WIDTH: f64 = 0.25;

/// How far above its bottom a line of composed text is underlined, in
/// heights of the line.
const UNDERLINE: f64 = 0.15;

/// What a field node holds.
#[derive(Debug)]
pub(crate) struct Field {
    /// The node it is; `None` until that is made.
    pub(crate) node: Option<NodeId>,
    pub(crate) editor: Editor,
    /// Shown while there is no text.
    placeholder: Option<Box<Editor>>,
    font_size: f64,
    /// The size of all that shows, in or out of view.
    pub(crate) size: Size,
    /// Where the caret is, from the top left of the text.
    pub(crate) caret: Rect,
}

/// How a field is painted.
pub(crate) struct FieldPaint {
    /// From the text's own space to pixels.
    pub(crate) transform: Affine,
    /// Where drawing is asked for, in the text's own space.
    pub(crate) wanted: Rect,
    pub(crate) color: Color,
    /// Whether it has the keyboard, so that what is selected shows.
    pub(crate) focused: bool,
    /// The caret, if it shows: snapped to pixels.
    pub(crate) caret: Option<Rect>,
}

impl Field {
    pub(crate) fn new(lines: Lines, placeholder: &str) -> Self {
        let editor = || Editor::new(lines, WordStop::CURRENT);
        let mut field = Self {
            node: None,
            editor: editor(),
            placeholder: (!placeholder.is_empty()).then(|| {
                let mut shown = Box::new(editor());
                shown.set_text(placeholder);
                shown
            }),
            font_size: 0.0,
            size: Size::ZERO,
            caret: Rect::ZERO,
        };
        // What it inherits is told only once it differs from this.
        field.set_style(&TextStyle::default());
        field
    }

    /// How far above and below its lines a letter may be drawn.
    pub(crate) fn overhang(&self) -> f64 {
        self.font_size * OVERHANG
    }

    /// What shows while there is no text, if anything.
    pub(crate) fn placeholder(&self) -> Option<String> {
        self.placeholder.as_ref().map(|shown| shown.text())
    }

    /// The editors that show something: the text, and what stands for it.
    fn editors(&mut self) -> impl Iterator<Item = &mut Editor> {
        std::iter::once(&mut self.editor)
            .chain(self.placeholder.as_deref_mut())
    }

    /// Sets what its text is set in. Returns whether that lays it out
    /// anew.
    pub(crate) fn set_style(&mut self, style: &TextStyle) -> bool {
        self.font_size = style.font_size;
        let style = LayoutStyle {
            break_words: true,
            ..layout_style(style)
        };
        let mut changed = false;
        for editor in self.editors() {
            changed |= editor.set_style(style.clone());
        }
        changed
    }

    /// Has `style` keep its text inside: what doesn't fit is scrolled to,
    /// by hand too if there are several lines.
    pub(crate) fn keep_inside(&self, style: &mut BoxStyle) {
        style.overflow_x = Overflow::Hidden;
        style.overflow_y = match self.editor.lines() {
            Lines::One => Overflow::Hidden,
            Lines::Many if style.overflow_y.scrolls() => {
                style.overflow_y
            }
            Lines::Many => Overflow::Auto,
        };
    }

    /// The size of its content in a box `width` wide, or as wide as fields
    /// are by default but no wider than `available`.
    pub(crate) fn measure(
        &mut self,
        fonts: &mut FontSystem,
        width: Option<f64>,
        available: f64,
    ) -> Size {
        let width = width.unwrap_or_else(|| {
            (self.font_size * WIDTH).min(available)
        });
        self.wrap(width);
        Size::new(width, self.text_size(fonts).height)
    }

    fn wrap(&mut self, width: f64) {
        for editor in self.editors() {
            editor.wrap(match editor.lines() {
                Lines::One => 0.0,
                Lines::Many => width.max(NARROWEST),
            });
        }
    }

    fn text_size(&mut self, fonts: &mut FontSystem) -> Size {
        let size = self.editor.size(fonts);
        match &mut self.placeholder {
            Some(shown) if self.editor.is_empty() => {
                let shown = shown.size(fonts);
                Size::new(size.width, size.height.max(shown.height))
            }
            _ => size,
        }
    }

    /// Lays its text out in a box `width` wide, ready to paint, and finds
    /// its caret.
    pub(crate) fn settle(
        &mut self,
        fonts: &mut FontSystem,
        width: f64,
    ) {
        self.wrap(width);
        self.update(fonts);
    }

    /// Lays out what changed, in the width it has.
    pub(crate) fn update(&mut self, fonts: &mut FontSystem) {
        self.size = self.text_size(fonts);
        self.caret = self.editor.caret(fonts);
    }

    /// Paints what is wanted of it: what is selected, the text over it,
    /// then the caret. Only as it was last laid out.
    pub(crate) fn paint(
        &self,
        how: &FieldPaint,
        sink: &mut impl Sink,
    ) {
        let (shown, color) = match &self.placeholder {
            Some(shown) if self.editor.is_empty() => {
                let faint =
                    how.color.multiply_alpha(PLACEHOLDER_ALPHA);
                (&**shown, faint)
            }
            _ => (&self.editor, how.color),
        };
        let selected = if how.focused {
            shown.selection().range()
        } else {
            0..0
        };
        let composing = shown.composing().unwrap_or_default();
        let reach = self.overhang();
        let (from, to) =
            (how.wanted.y0 - reach, how.wanted.y1 + reach);
        let parts = shown
            .paragraphs()
            .skip_while(|part| part.top + part.size.height < from)
            .take_while(|part| part.top <= to);
        for part in parts {
            let at =
                how.transform * Affine::translate((0.0, part.top));
            paint_selected(&part, &selected, at, color, sink);
            paint_glyphs(part.paragraph, at, color, sink);
            if let Some(range) = within(&part, &composing) {
                part.paragraph.highlight(range, |line| {
                    let y0 = line.y1 - line.height() * UNDERLINE;
                    let y1 = y0 + 1.0;
                    let under = Rect { y0, y1, ..line };
                    sink.rect(at, under.into(), filled(color));
                });
            }
        }
        if let Some(caret) = how.caret {
            let color = filled(how.color);
            sink.rect(how.transform, caret.into(), color);
        }
    }
}

/// The part of `range` of the whole text that is in `part`, from its
/// start.
fn within(
    part: &Shown<'_>,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let from = range.start.max(part.start);
    let to = range.end.min(part.start + part.text.len());
    (from < to).then(|| from - part.start..to - part.start)
}

/// Paints what is behind the letters of `part` that are `selected`, and
/// after them if the line break there is too.
fn paint_selected(
    part: &Shown<'_>,
    selected: &Range<usize>,
    at: Affine,
    color: Color,
    sink: &mut impl Sink,
) {
    let behind = filled(highlighted(color));
    if let Some(range) = within(part, selected) {
        part.paragraph.highlight(range, |line| {
            sink.rect(at, line.into(), behind);
        });
    }
    let end = part.text.len();
    if selected.contains(&(part.start + end)) {
        let caret = part.paragraph.caret(TextPosition::after(end));
        let x1 = caret.x0 + caret.height() * BREAK_WIDTH;
        sink.rect(at, Rect { x1, ..caret }.into(), behind);
    }
}

fn filled(color: Color) -> Paint<'static> {
    Paint {
        fill: Some(color.into()),
        stroke: None,
    }
}
