//! Text drawing: shaped layouts are cached per text object and rebuilt only
//! when content, font or layout settings change; colour, opacity and
//! position are applied each frame.
use std::ops::Range;

use kurbo::Affine;
use peniko::Color;
use scenery_render::{Glyph, GlyphRun, GlyphStyle, Sink};
use scenery_text::{FontSystem, LayoutCache, LayoutStyle};

use crate::{Text, TextAlign, TextSelection};

#[derive(Default)]
pub(crate) struct TextLayout {
    selection_keys: Vec<(usize, scenery_text::TextRange)>,
    spans: Vec<Vec<PaintSpan>>,
    mapped_layout: usize,
    #[cfg(test)]
    pub(crate) mappings: usize,
    pub(crate) fonts: LayoutCache,
}
fn anchor(align: TextAlign, width: f64) -> f64 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => width / 2.0,
        TextAlign::Right => width,
    }
}
struct PaintSpan {
    glyphs: Range<usize>,
    selection: Option<usize>,
}
fn paint(
    text: &Text,
    selection: Option<usize>,
    selections: &[TextSelection],
) -> Color {
    let (color, opacity) = match selection {
        Some(id) => (
            selections[id].fill,
            selections[id].opacity.clamp(0.0, 1.0),
        ),
        None => (text.fill, 1.0),
    };
    color.with_alpha(
        color.components[3]
            * (text.opacity.clamp(0.0, 1.0) * opacity) as f32,
    )
}
impl TextLayout {
    pub(crate) fn paint(
        &mut self,
        text: &Text,
        sink: &mut impl Sink,
        screen: Affine,
        fonts: &mut Option<FontSystem>,
        selections: &[TextSelection],
    ) {
        if text.transform.scale == 0.0 || text.opacity <= 0.0 {
            return;
        }
        let transform = screen
            * Affine::translate((
                text.transform.position.x,
                -text.transform.position.y,
            ))
            * Affine::rotate(-text.transform.rotation)
            * Affine::scale(text.transform.scale);
        self.fonts.get(
            fonts.get_or_insert_with(FontSystem::default),
            &text.content,
            &LayoutStyle {
                family: text.font_family.clone(),
                size: text.font_size,
                weight: text.font_weight,
                style: text.font_style,
                line_height: text.line_height,
                letter_spacing: text.letter_spacing,
                tabular_numbers: text.tabular_numbers,
                wrap_width: text.wrap_width,
                // `align` places the whole block (see `anchor`); lines
                // keep to its left edge.
                align: scenery_text::TextAlign::Left,
            },
        );

        let layout =
            self.fonts.prepared().expect("layout was just prepared");
        let selections_changed = self.selection_keys.len()
            != text.selections().len()
            || self.selection_keys.iter().zip(text.selections()).any(
                |((index, range), id)| {
                    *index != id.index()
                        || *range != selections[id.index()].range
                },
            );
        if self.mapped_layout != self.fonts.builds()
            || selections_changed
        {
            self.selection_keys.clear();
            self.selection_keys.extend(text.selections().iter().map(
                |id| {
                    (id.index(), selections[id.index()].range.clone())
                },
            ));
            self.spans.clear();
            self.spans.extend(layout.runs.iter().map(|run| {
                let mut spans: Vec<PaintSpan> = Vec::new();
                for (index, glyph) in run.glyphs.iter().enumerate() {
                    let selection = self
                        .selection_keys
                        .iter()
                        .rev()
                        .find(|(_, range)| {
                            range.overlaps(
                                &layout.source,
                                &glyph.source,
                            )
                        })
                        .map(|(id, _)| *id);
                    if let Some(last) = spans.last_mut()
                        && last.selection == selection
                    {
                        last.glyphs.end = index + 1;
                    } else {
                        spans.push(PaintSpan {
                            glyphs: index..index + 1,
                            selection,
                        });
                    }
                }
                spans
            }));
            self.mapped_layout = self.fonts.builds();
            #[cfg(test)]
            {
                self.mappings += 1;
            }
        }
        let transform = transform
            * Affine::translate((
                -anchor(text.align, layout.size.width),
                0.0,
            ));

        for (run, spans) in layout.runs.iter().zip(&self.spans) {
            // Colours are resolved per span, without repeating source-range
            // matching; glyphs a selection hides entirely are left out.
            let glyphs = spans.iter().flat_map(|span| {
                let color = paint(text, span.selection, selections);
                run.glyphs[span.glyphs.clone()]
                    .iter()
                    .filter(move |_| color.components[3] > 0.0)
                    .map(move |g| Glyph::new(g.id, g.x, g.y, color))
            });
            if glyphs.clone().next().is_some() {
                sink.glyphs(
                    GlyphRun {
                        transform,
                        font: &run.font,
                        font_size: run.font_size,
                        normalized_coords: &run.normalized_coords,
                        style: GlyphStyle::Fill,
                    },
                    glyphs,
                );
            }
        }
    }
}
