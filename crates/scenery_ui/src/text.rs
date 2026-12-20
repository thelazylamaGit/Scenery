//! Text nodes' data: their text, their resolved style, and the layouts
//! measuring and painting reuse.

use std::sync::Arc;

use kurbo::{Affine, Size};
use scenery_render::{Glyph, GlyphRun, GlyphStyle, Sink};
use scenery_text::{
    FontStyle, FontSystem, LayoutCache, LayoutStyle, PreparedText,
};

use crate::style::{TextAlign, TextStyle, WhiteSpace};

/// How much wider than the box a line may be and still count as
/// fitting: layout works in `f32`, so a box sized to the text can come
/// back a hair narrower than it.
const FIT_TOLERANCE: f64 = 0.01;

/// The wrap width that breaks at every opportunity, for the min-content
/// width. scenery_text reads zero as unbounded.
const NARROWEST: f64 = 0.001;

/// What a text node holds.
pub(crate) struct TextData {
    pub(crate) content: Arc<str>,
    pub(crate) style: Arc<TextStyle>,
    /// `style` as scenery_text reads it, unwrapped.
    layout: LayoutStyle,
    /// On one line: the max-content size, and what paints when it fits.
    unwrapped: LayoutCache,
    /// Wrapped to the last width asked for narrower than one line.
    wrapped: LayoutCache,
    /// The min-content size and the font revision it was measured with.
    min_content: Option<(u64, Size)>,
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
            unwrapped: LayoutCache::default(),
            wrapped: LayoutCache::default(),
            min_content: None,
        }
    }

    /// Shows `content`; the caches notice on their next use.
    pub(crate) fn set_content(&mut self, content: Arc<str>) {
        self.content = content;
        self.min_content = None;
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
        let relayout = layout != self.layout
            || style.white_space != self.style.white_space;
        self.style = Arc::clone(style);
        if relayout {
            self.layout = layout;
            self.min_content = None;
        }
        Some(relayout)
    }

    fn wraps(&self) -> bool {
        self.style.white_space == WhiteSpace::Normal
    }

    /// The text on one line.
    fn one_line(&mut self, fonts: &mut FontSystem) -> &PreparedText {
        self.unwrapped.get(fonts, &self.content, &self.layout)
    }

    /// The text wrapped to `width`.
    fn wrapped_to(
        &mut self,
        fonts: &mut FontSystem,
        width: f64,
    ) -> &PreparedText {
        let style = LayoutStyle {
            wrap_width: width.max(NARROWEST),
            ..self.layout.clone()
        };
        self.wrapped.get(fonts, &self.content, &style)
    }

    /// The size of the text's box: on one line if it fits `width` (or
    /// nothing bounds it), else wrapped to `width`.
    pub(crate) fn measure(
        &mut self,
        fonts: &mut FontSystem,
        width: Width,
    ) -> Size {
        let one_line = self.one_line(fonts).size;
        let width = match width {
            Width::MaxContent => return one_line,
            Width::MinContent if !self.wraps() => return one_line,
            Width::MinContent => return self.min_content(fonts),
            Width::Definite(width) => width,
        };
        if !self.wraps() || one_line.width <= width + FIT_TOLERANCE {
            return one_line;
        }
        self.wrapped_to(fonts, width).size
    }

    /// The width of the longest word, and the height with a line for
    /// each.
    fn min_content(&mut self, fonts: &mut FontSystem) -> Size {
        let revision = fonts.revision();
        if let Some((at, size)) = self.min_content
            && at == revision
        {
            return size;
        }
        let style = LayoutStyle {
            wrap_width: NARROWEST,
            ..self.layout.clone()
        };
        let size =
            fonts.layout(Arc::clone(&self.content), &style).size;
        self.min_content = Some((revision, size));
        size
    }

    /// The layout that fills a content box `width` wide, as measured.
    fn laid_out(
        &mut self,
        fonts: &mut FontSystem,
        width: f64,
    ) -> &PreparedText {
        let one_line = self.one_line(fonts).size;
        if !self.wraps() || one_line.width <= width + FIT_TOLERANCE {
            return self.one_line(fonts);
        }
        self.wrapped_to(fonts, width)
    }

    /// Paints the text in a content box of `width` whose top-left is at
    /// `origin`, in the node's space. Returns the area its lines take.
    pub(crate) fn paint(
        &mut self,
        fonts: &mut FontSystem,
        origin: kurbo::Point,
        width: f64,
        sink: &mut impl Sink,
    ) -> kurbo::Rect {
        let color = self.style.color;
        let align = self.style.text_align;
        let prepared = self.laid_out(fonts, width);
        // Lines line up with each other in the block; the block lines up
        // in the box.
        let spare = (width - prepared.size.width).max(0.0);
        let x = origin.x
            + match align {
                TextAlign::Start => 0.0,
                TextAlign::Center => spare / 2.0,
                TextAlign::End => spare,
            };
        let transform = Affine::translate((x, origin.y));
        for run in &prepared.runs {
            if run.glyphs.is_empty() {
                continue;
            }
            sink.glyphs(
                GlyphRun {
                    transform,
                    font: &run.font,
                    font_size: run.font_size,
                    normalized_coords: &run.normalized_coords,
                    style: GlyphStyle::Fill,
                },
                run.glyphs
                    .iter()
                    .map(|g| Glyph::new(g.id, g.x, g.y, color)),
            );
        }
        kurbo::Rect::from_origin_size((x, origin.y), prepared.size)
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
fn layout_style(style: &TextStyle) -> LayoutStyle {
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
        // The block's lines line up with each other here; the block is
        // placed in its box when painted.
        align: match style.text_align {
            TextAlign::Start => scenery_text::TextAlign::Left,
            TextAlign::Center => scenery_text::TextAlign::Center,
            TextAlign::End => scenery_text::TextAlign::Right,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(content: &str) -> TextData {
        TextData::new(content.into())
    }

    #[test]
    fn text_that_fits_stays_on_one_line() {
        let mut fonts = FontSystem::default();
        let mut text = data("Play from the start");
        let one_line = text.measure(&mut fonts, Width::MaxContent);
        assert!(one_line.width > 50.0);
        let roomy = Width::Definite(one_line.width + 100.0);
        assert_eq!(text.measure(&mut fonts, roomy), one_line);
    }

    #[test]
    fn narrow_boxes_wrap_and_min_content_is_the_longest_word() {
        let mut fonts = FontSystem::default();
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
        let mut fonts = FontSystem::default();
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
