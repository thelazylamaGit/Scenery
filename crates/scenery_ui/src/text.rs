//! Text nodes' data: their text, their resolved style, and the shaped text
//! measuring and painting share.

use std::ops::Range;
use std::sync::Arc;

#[cfg(feature = "text-input")]
use kurbo::Point;
use kurbo::{Affine, Rect, Size, Vec2};
use peniko::Color;
use scenery_render::{
    Glyph, GlyphMethod, GlyphRun, GlyphStyle, Paint, Sink,
};
#[cfg(feature = "text-input")]
use scenery_text::TextPosition;
use scenery_text::{FontStyle, FontSystem, LayoutStyle, Paragraph};

use crate::style::{
    TextAlign, TextBoxEdge, TextBoxTrim, TextStyle, WhiteSpace,
};

/// How much wider than the box a line may be and still count as
/// fitting: layout works in `f32`, so a box sized to the text can come
/// back a hair narrower than it.
const FIT_TOLERANCE: f64 = 0.01;

/// The wrap width that breaks at every opportunity, for the min-content
/// width.
const NARROWEST: f64 = 0.001;

/// What a text node holds.
pub(crate) struct TextData {
    pub(crate) content: Arc<str>,
    pub(crate) style: Arc<TextStyle>,
    /// `style` as scenery_text reads it, unwrapped.
    layout: LayoutStyle,
    /// Whether one line that doesn't fit ends with an ellipsis.
    ellipsis: bool,
    /// Which space above and below it its box leaves out.
    trim: TextBoxTrim,
    /// `content` in that style, once it has been needed.
    shaped: Option<Shaped>,
    /// The width it was last painted in.
    drawn_width: Option<f64>,
}

/// Text shaped once, for every width it is measured and painted at.
struct Shaped {
    /// Broken to the last width asked for.
    text: Paragraph,
    /// The fonts it was shaped with.
    revision: u64,
    /// Its size on one line: the max-content size.
    one_line: Size,
    /// Its size with a line for each word, once asked for.
    min_content: Option<Size>,
    /// What shows of it in a box too narrow for it, if it is cut short.
    cut: Option<Box<Cut>>,
}

/// The start of a text and an ellipsis, to fit a width.
struct Cut {
    width: f64,
    /// How many bytes of the text it starts with.
    kept: usize,
    text: Paragraph,
}

impl TextData {
    /// `content` in the default style, until it is first styled.
    pub(crate) fn new(content: Arc<str>) -> Self {
        let style = Arc::<TextStyle>::default();
        let layout = layout_style(&style);
        Self {
            content,
            style,
            layout,
            ellipsis: false,
            trim: TextBoxTrim::None,
            shaped: None,
            drawn_width: None,
        }
    }

    /// The width it was last [painted](Self::paint) in, if it was.
    pub(crate) fn drawn_width(&self) -> Option<f64> {
        self.drawn_width
    }

    /// Shows `content`, shaped when it is next needed.
    pub(crate) fn set_content(&mut self, content: Arc<str>) {
        self.content = content;
        self.shaped = None;
    }

    /// Sets the style. Returns what changed: whether layout must measure
    /// again (`true`), or only paint differs (`false`); `None` if nothing
    /// changed.
    pub(crate) fn set_style(
        &mut self,
        style: &Arc<TextStyle>,
    ) -> Option<bool> {
        if Arc::ptr_eq(style, &self.style) {
            return None;
        }
        if *style == self.style {
            // Shared again, so the next comparison ends at the pointer.
            self.style = Arc::clone(style);
            return None;
        }
        let layout = layout_style(style);
        let reshape = layout != self.layout;
        let relayout = reshape
            || style.white_space != self.style.white_space
            || (self.trim != TextBoxTrim::None
                && style.text_box_edge != self.style.text_box_edge);
        self.style = Arc::clone(style);
        if reshape {
            self.layout = layout;
            self.shaped = None;
        }
        Some(relayout)
    }

    /// Sets whether one line that doesn't fit ends with an ellipsis.
    /// Returns whether that is new.
    pub(crate) fn set_ellipsis(&mut self, ellipsis: bool) -> bool {
        std::mem::replace(&mut self.ellipsis, ellipsis) != ellipsis
    }

    /// Sets which space above and below it its box leaves out. Returns
    /// whether that is new.
    pub(crate) fn set_trim(&mut self, trim: TextBoxTrim) -> bool {
        std::mem::replace(&mut self.trim, trim) != trim
    }

    fn wraps(&self) -> bool {
        self.style.white_space == WhiteSpace::Normal
    }

    /// The size of the text's box: on one line if it fits `width` (or
    /// nothing bounds it), else wrapped to `width`.
    pub(crate) fn measure(
        &mut self,
        fonts: &mut FontSystem,
        width: Width,
    ) -> Size {
        let wraps = self.wraps();
        let (trim, edge) = (self.trim, self.style.text_box_edge);
        let shaped = Shaped::keep(
            &mut self.shaped,
            fonts,
            &self.content,
            &self.layout,
        );
        let mut size = match width {
            Width::MinContent if wraps => shaped.min_content(),
            Width::Definite(width)
                if wraps && !shaped.fits_one_line(width) =>
            {
                shaped.wrapped_to(Some(width)).size()
            }
            _ => shaped.one_line,
        };
        if trim != TextBoxTrim::None {
            // Any line is as far from its own top and bottom, so however
            // it is wrapped now will do.
            let (over, under) = trimmed(&shaped.text, trim, edge);
            size.height = (size.height - over - under).max(0.0);
        }
        size
    }

    /// Paints the text in its content box, in the node's space, with
    /// `selected` highlighted. Returns the area its lines take.
    pub(crate) fn paint(
        &mut self,
        fonts: &mut FontSystem,
        content: Rect,
        selected: Range<usize>,
        sink: &mut impl Sink,
    ) -> Rect {
        self.drawn_width = Some(content.width());
        let color = self.style.color;
        let (text, at, kept) = self.shown(fonts, content);
        let selected =
            selected.start.min(kept)..selected.end.min(kept);
        if !selected.is_empty() {
            let paint = Paint {
                fill: Some(highlighted(color).into()),
                stroke: None,
            };
            text.highlight(selected, |part| {
                sink.rect(Affine::translate(at), part.into(), paint);
            });
        }
        paint_glyphs(text, Affine::translate(at), color, sink);
        text.bounds() + at
    }

    /// The place in the text nearest `point`, shown in a `content` box of
    /// the same space.
    #[cfg(feature = "text-input")]
    pub(crate) fn hit(
        &mut self,
        fonts: &mut FontSystem,
        content: Rect,
        point: Point,
    ) -> TextPosition {
        let (text, at, kept) = self.shown(fonts, content);
        let hit = text.hit(point - at);
        if hit.offset > kept {
            // On the ellipsis, which stands for the rest.
            return TextPosition::after(self.content.len());
        }
        hit
    }

    /// Whether `point` is over the text itself, shown in a `content` box
    /// of the same space, rather than the room left beside it.
    #[cfg(feature = "text-input")]
    pub(crate) fn contains(
        &mut self,
        fonts: &mut FontSystem,
        content: Rect,
        point: Point,
    ) -> bool {
        let (text, at, _) = self.shown(fonts, content);
        text.contains(point - at)
    }

    /// The text as it shows in a `content` box, where that starts, and how
    /// many bytes of it show if it is cut short, or else its length.
    fn shown(
        &mut self,
        fonts: &mut FontSystem,
        content: Rect,
    ) -> (&Paragraph, Vec2, usize) {
        let width = content.width();
        let align = self.style.text_align;
        let (wraps, ellipsis) = (self.wraps(), self.ellipsis);
        let (trim, edge) = (self.trim, self.style.text_box_edge);
        let shaped = Shaped::keep(
            &mut self.shaped,
            fonts,
            &self.content,
            &self.layout,
        );
        let one_line = shaped.fits_one_line(width);
        // Wrapped lines are lined up in the width they are wrapped to.
        // Others only with each other, so their block is, in the box.
        let whole = self.content.len();
        let (text, spare, kept) = if wraps && !one_line {
            (shaped.wrapped_to(Some(width)), 0.0, whole)
        } else {
            let (text, kept) = if ellipsis && !one_line {
                shaped.cut_to(
                    fonts,
                    &self.content,
                    &self.layout,
                    width,
                )
            } else {
                (shaped.wrapped_to(None), whole)
            };
            let spare = (width - text.size().width).max(0.0);
            (text, spare, kept)
        };
        let shift = match align {
            TextAlign::Start => 0.0,
            TextAlign::Center => spare / 2.0,
            TextAlign::End => spare,
        };
        let over = match trim {
            TextBoxTrim::None => 0.0,
            _ => trimmed(text, trim, edge).0,
        };
        let at = content.origin().to_vec2() + Vec2::new(shift, -over);
        (text, at, kept)
    }
}

/// How much `trim` takes off `text` above its first line and below its last,
/// down to `edge` of their letters.
fn trimmed(
    text: &Paragraph,
    trim: TextBoxTrim,
    edge: TextBoxEdge,
) -> (f64, f64) {
    use TextBoxEdge as E;
    let over = || {
        text.letter_lines(0).map(|line| match edge {
            E::Auto | E::TextAlphabetic => line.ascent,
            E::Cap | E::CapAlphabetic => line.capitals,
            E::Ex | E::ExAlphabetic => line.x,
        })
    };
    let under = || {
        let last = text.line_count().checked_sub(1)?;
        let line = text.letter_lines(last)?;
        let to = match edge {
            E::Auto | E::Cap | E::Ex => line.descent,
            E::TextAlphabetic
            | E::CapAlphabetic
            | E::ExAlphabetic => line.baseline,
        };
        Some(text.size().height - to)
    };
    let (start, end) = match trim {
        TextBoxTrim::None => (false, false),
        TextBoxTrim::TrimStart => (true, false),
        TextBoxTrim::TrimEnd => (false, true),
        TextBoxTrim::TrimBoth => (true, true),
    };
    (
        start.then(over).flatten().unwrap_or(0.0),
        end.then(under).flatten().unwrap_or(0.0),
    )
}

/// Paints `text`'s glyphs in `color`.
pub(crate) fn paint_glyphs(
    text: &Paragraph,
    transform: Affine,
    color: Color,
    sink: &mut impl Sink,
) {
    for run in text.runs() {
        let glyphs = run.glyphs();
        if glyphs.clone().next().is_none() {
            continue;
        }
        sink.glyphs(
            GlyphRun {
                transform,
                font: run.font(),
                font_size: run.font_size(),
                normalized_coords: run.normalized_coords(),
                style: GlyphStyle::Fill,
                method: GlyphMethod::Atlas,
            },
            glyphs.map(|g| Glyph::new(g.id, g.x, g.y, color)),
        );
    }
}

/// What is behind selected text of `color`: its own colour, faint, which
/// stands out wherever the text does (zgui's).
pub(crate) fn highlighted(color: Color) -> Color {
    color.multiply_alpha(0.3)
}

impl Shaped {
    /// What `kept` holds, or `content` in `style` shaped again if that was
    /// with other fonts, or there is nothing.
    fn keep<'a>(
        kept: &'a mut Option<Self>,
        fonts: &mut FontSystem,
        content: &str,
        style: &LayoutStyle,
    ) -> &'a mut Self {
        let revision = fonts.revision();
        if kept.as_ref().is_some_and(|it| it.revision != revision) {
            *kept = None;
        }
        kept.get_or_insert_with(|| {
            let text = fonts.paragraph(content, style);
            Self {
                one_line: text.size(),
                text,
                revision,
                min_content: None,
                cut: None,
            }
        })
    }

    /// Whether all of it fits a box `width` wide without wrapping.
    fn fits_one_line(&self, width: f64) -> bool {
        self.one_line.width <= width + FIT_TOLERANCE
    }

    /// The text broken to `width`, or only at its own line breaks if that
    /// is `None`.
    fn wrapped_to(&mut self, width: Option<f64>) -> &Paragraph {
        // scenery_text reads zero as unbounded.
        self.text
            .wrap(width.map_or(0.0, |width| width.max(NARROWEST)));
        &self.text
    }

    /// The width of the longest word, and the height with a line for
    /// each.
    fn min_content(&mut self) -> Size {
        if let Some(size) = self.min_content {
            return size;
        }
        let size = self.wrapped_to(Some(NARROWEST)).size();
        self.min_content = Some(size);
        size
    }

    /// As much of the one line as fits `width` with an ellipsis after it,
    /// but at least its first letter, as in CSS, and how many bytes that
    /// is. It is `content` in
    /// `style` that was shaped.
    fn cut_to(
        &mut self,
        fonts: &mut FontSystem,
        content: &str,
        style: &LayoutStyle,
        width: f64,
    ) -> (&Paragraph, usize) {
        const ELLIPSIS: &str = "\u{2026}";
        let cut = match self.cut.take() {
            Some(cut) if cut.width == width => cut,
            last => {
                let ellipsis =
                    fonts.paragraph(ELLIPSIS, style).size();
                let spare = width + FIT_TOLERANCE - ellipsis.width;
                let kept = self.wrapped_to(None).fitting(spare);
                let mut cut = last
                    .filter(|last| last.kept == kept)
                    .unwrap_or_else(|| {
                        let shown =
                            [&content[..kept], ELLIPSIS].concat();
                        let text = fonts.paragraph(&shown, style);
                        Box::new(Cut { width, kept, text })
                    });
                cut.width = width;
                cut
            }
        };
        let cut = self.cut.insert(cut);
        (&cut.text, cut.kept)
    }
}

/// The width a text is measured against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Width {
    /// As narrow as its longest word.
    MinContent,
    /// On one line.
    MaxContent,
    /// This many logical pixels.
    Definite(f64),
}

/// `style` as scenery_text lays it out, on one line.
pub(crate) fn layout_style(style: &TextStyle) -> LayoutStyle {
    LayoutStyle {
        family: style.font_family.clone().into(),
        size: style.font_size,
        weight: style.font_weight.into(),
        style: if style.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        line_height: style.line_height,
        letter_spacing: style.letter_spacing,
        tabular_numbers: style.tabular_nums,
        wrap_width: 0.0,
        break_words: false,
        // In the width wrapped to; on one line, painting does it.
        align: match style.text_align {
            TextAlign::Start => scenery_text::TextAlign::Left,
            TextAlign::Center => scenery_text::TextAlign::Center,
            TextAlign::End => scenery_text::TextAlign::Right,
        },
    }
}

#[cfg(test)]
mod tests {
    use scenery_text::FIRA_SANS;

    use super::*;

    fn data(content: &str) -> TextData {
        TextData::new(content.into())
    }

    /// UI text is small and upright, so it asks for the atlas.
    #[test]
    fn text_asks_for_the_atlas() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut list = scenery_render::DisplayList::new();
        let content = Rect::new(0.0, 0.0, 100.0, 100.0);
        data("Play").paint(&mut fonts, content, 0..0, &mut list);
        let methods: Vec<GlyphMethod> = list
            .items()
            .filter_map(|item| match item {
                scenery_render::Item::Glyphs { run, .. } => {
                    Some(run.method)
                }
                _ => None,
            })
            .collect();
        assert!(!methods.is_empty());
        assert!(
            methods
                .iter()
                .all(|&method| method == GlyphMethod::Atlas)
        );
    }

    #[test]
    fn text_that_fits_stays_on_one_line() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("Play from the start");
        let one_line = text.measure(&mut fonts, Width::MaxContent);
        assert!(one_line.width > 50.0);
        let roomy = Width::Definite(one_line.width + 100.0);
        assert_eq!(text.measure(&mut fonts, roomy), one_line);
    }

    #[test]
    fn narrow_boxes_wrap_and_min_content_is_the_longest_word() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("Play from the start");
        let one_line = text.measure(&mut fonts, Width::MaxContent);
        let min = text.measure(&mut fonts, Width::MinContent);
        assert!(min.width < one_line.width / 2.0, "{min:?}");
        assert!(min.height > one_line.height * 3.5, "four lines");

        let half = text.measure(
            &mut fonts,
            Width::Definite(one_line.width / 2.0),
        );
        assert!(half.width <= one_line.width / 2.0 + FIT_TOLERANCE);
        assert!(half.height > one_line.height * 1.5);
    }

    #[test]
    fn no_wrap_keeps_one_line() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("Play from the start");
        text.set_style(&Arc::new(TextStyle {
            white_space: WhiteSpace::NoWrap,
            ..TextStyle::default()
        }));
        let one_line = text.measure(&mut fonts, Width::MaxContent);
        assert_eq!(
            text.measure(&mut fonts, Width::MinContent),
            one_line
        );
        assert_eq!(
            text.measure(&mut fonts, Width::Definite(10.0)),
            one_line
        );
    }

    /// How many bytes come before the ellipsis, if there is one, and the
    /// width painted, in a box `width` wide.
    fn shown(
        text: &mut TextData,
        fonts: &mut FontSystem,
        width: f64,
    ) -> (Option<usize>, f64) {
        let mut list = scenery_render::DisplayList::new();
        let content = Rect::new(0.0, 0.0, width, 100.0);
        let painted = text.paint(fonts, content, 0..0, &mut list);
        let shaped = text.shaped.as_ref().expect("it was painted");
        let cut = (text.ellipsis && !shaped.fits_one_line(width))
            .then(|| shaped.cut.as_ref().expect("it was cut").kept);
        (cut, painted.width())
    }

    #[test]
    fn a_line_cut_short_keeps_what_fits_before_the_ellipsis() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("Play from the start");
        text.set_style(&Arc::new(TextStyle {
            white_space: WhiteSpace::NoWrap,
            ..TextStyle::default()
        }));
        let full = text.measure(&mut fonts, Width::MaxContent).width;
        let (kept, width) = shown(&mut text, &mut fonts, full / 2.0);
        assert_eq!(kept, None, "not unless asked to");
        assert!((width - full).abs() < 0.01);

        assert!(text.set_ellipsis(true));
        assert!(!text.set_ellipsis(true));
        let (kept, _) = shown(&mut text, &mut fonts, full);
        assert_eq!(kept, None);
        let mut last = usize::MAX;
        for tenth in (2..10).rev() {
            let room = full * f64::from(tenth) / 10.0;
            let (kept, width) = shown(&mut text, &mut fonts, room);
            let kept = kept.expect("it doesn't fit");
            assert!(width <= room + 0.5, "{kept}: {width} in {room}");
            assert!(kept < last, "{kept} in {room}");
            last = kept;
        }
        let (least, _) = shown(&mut text, &mut fonts, 0.0);
        assert_eq!(least, Some(1));
        // Wide enough again.
        let (kept, width) = shown(&mut text, &mut fonts, full);
        assert_eq!(kept, None);
        assert!((width - full).abs() < 0.01);
    }

    #[test]
    fn a_cut_never_splits_a_letter() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        // An e and a combining accent, over and over.
        let mut text = data(&"e\u{301}".repeat(12));
        text.set_style(&Arc::new(TextStyle {
            white_space: WhiteSpace::NoWrap,
            ..TextStyle::default()
        }));
        text.set_ellipsis(true);
        for width in 0..60 {
            let (kept, _) =
                shown(&mut text, &mut fonts, f64::from(width));
            assert_eq!(kept.expect("it doesn't fit") % 3, 0);
        }
    }

    /// Where each line's first glyph is drawn in a box `width` wide.
    fn line_starts(
        text: &mut TextData,
        fonts: &mut FontSystem,
        width: f64,
    ) -> Vec<f64> {
        let mut list = scenery_render::DisplayList::new();
        let content = Rect::new(0.0, 0.0, width, 100.0);
        text.paint(fonts, content, 0..0, &mut list);
        list.items()
            .filter_map(|item| match item {
                scenery_render::Item::Glyphs { run, glyphs } => {
                    let at = run.transform.translation().x;
                    glyphs.first().map(|g| at + f64::from(g.x))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn wrapped_lines_are_aligned_in_the_box_once() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("wide wide wide tiny");
        text.set_style(&Arc::new(TextStyle {
            text_align: TextAlign::End,
            ..TextStyle::default()
        }));
        // As wide as three words and half of the space after them.
        let width = data("wide wide wide")
            .measure(&mut fonts, Width::MaxContent)
            .width
            + 20.0;
        let starts = line_starts(&mut text, &mut fonts, width);
        assert_eq!(starts.len(), 2, "{starts:?}");
        assert!((starts[0] - 20.0).abs() < 1.0, "{starts:?}");
    }

    #[test]
    fn new_fonts_and_new_styles_shape_the_text_again() {
        let mut fonts = FontSystem::bundled(FIRA_SANS);
        let mut text = data("Play from the start");
        let small = text.measure(&mut fonts, Width::MaxContent);
        let revision = |text: &TextData| {
            text.shaped.as_ref().map(|shaped| shaped.revision)
        };
        let before = revision(&text);
        assert!(before.is_some());
        let bold = include_bytes!(
            "../../scenery_text/fonts/FiraSans-Bold.ttf"
        );
        assert!(fonts.register_font(bold));
        text.measure(&mut fonts, Width::MaxContent);
        assert!(revision(&text) > before);

        let big = TextStyle {
            font_size: text.style.font_size * 2.0,
            ..TextStyle::default()
        };
        text.set_style(&Arc::new(big));
        let big = text.measure(&mut fonts, Width::MaxContent);
        assert!(big.width > small.width * 1.8);
    }

    #[test]
    fn colour_changes_need_no_new_layout() {
        let mut text = data("a");
        let red = TextStyle {
            color: peniko::Color::from_rgb8(255, 0, 0),
            ..TextStyle::default()
        };
        let shared = Arc::new(red.clone());
        assert_eq!(text.set_style(&shared), Some(false));
        assert_eq!(text.set_style(&shared), None);
        let big = TextStyle {
            font_size: 20.0,
            ..red
        };
        assert_eq!(text.set_style(&Arc::new(big)), Some(true));
    }
}
