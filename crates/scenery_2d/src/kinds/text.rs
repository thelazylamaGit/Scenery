//! [`Text`]: shaped text whose parts can be coloured, faded and moved on
//! their own.

use std::sync::Arc;

use kurbo::{Point, Size};
use peniko::Color;
use scenery_text::{
    FontFamily, FontSystem, FontWeight, LayoutCache, LayoutStyle,
    PreparedText, TextAlign, TextRange, fonts,
};

use crate::Transform;

/// A block of text, placed by its node's transform: the position marks
/// the top of the block, on its left edge, centre or right edge as
/// [`align`](Self::align) says. Scale also scales the outline.
///
/// The text is laid out by [`World::update`](crate::World::update), and
/// again only when its content or layout style changes; colours,
/// opacity and transforms never lay it out again.
///
/// Parts of it can be [selected](Self::select) and given their own
/// colour, opacity and transform, for highlighting a word or animating
/// letter by letter.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Text, World};
/// use scenery_text::TextRange;
///
/// let mut world = World::new();
/// let title = world.add(Text::new("Make words move.").font_size(72.0));
/// let words = world[title].select(TextRange::find("Make words move.", "words", 0)?);
/// world[title].selection_mut(words).opacity = 0.5;
/// world.update();
/// assert!(world[title].size().width > 0.0);
/// # Ok::<(), scenery_text::SelectionError>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// Prepared display equation, when this text uses mathematical layout.
    #[cfg(feature = "math")]
    pub math: Option<crate::math::Equation>,
    /// Timeline properties indexed by the active display equation.
    #[cfg(feature = "math")]
    pub math_edits: Vec<crate::math::Presentation>,
    /// The text shown.
    pub content: Arc<str>,
    /// Font, size, weight, spacing, wrapping and alignment.
    pub layout: LayoutStyle,
    /// Fill colour.
    pub fill: Color,
    /// Outline colour.
    pub stroke_color: Color,
    /// Outline width in canvas units. The outline is drawn behind the
    /// fill, so half of it shows outside each letter and thin letters
    /// keep their shape.
    pub stroke_width: f64,
    selections: Vec<Selection>,
    shaped: Uncompared<Shaped>,
}

/// Part of a [`Text`], painted with its own colour, opacity and
/// transform.
///
/// Where selections overlap (a word and its letters), opacities
/// multiply and transforms nest, the longer selection outside the
/// shorter; the latest selection with an explicit fill supplies the colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    #[cfg(feature = "math")]
    pub(crate) primitives: Vec<usize>,
    range: TextRange,
    // Readers reserve a stable index without claiming paint precedence.
    order: u32,
    /// Override the underlying colour. Leave unset to inherit it as it changes.
    pub fill: Option<Color>,
    /// Opacity, multiplied by the text's own.
    pub opacity: f64,
    /// Moves, turns and scales the selected part about its own centre,
    /// in the text's space (y up).
    pub transform: Transform,
}

impl Selection {
    // Coverage is ordered by range length for transforms. Paint precedence
    // follows selection order instead, and only explicit colours compete.
    pub(crate) fn apply_paint(
        &self,
        latest: &mut u32,
        color: &mut Color,
        opacity: &mut f64,
    ) {
        if let Some(fill) = self.fill
            && self.order > *latest
        {
            *color = fill;
            *latest = self.order;
        }
        *opacity *= self.opacity.clamp(0., 1.);
    }

    pub(crate) fn movement(
        &self,
        centre: Point,
    ) -> (kurbo::Affine, kurbo::Affine) {
        use kurbo::{Affine, Vec2};
        let turn = Affine::rotate(-self.transform.rotation)
            * Affine::scale(self.transform.scale);
        let moved_to = centre.to_vec2()
            + Vec2::new(
                self.transform.position.x,
                -self.transform.position.y,
            );
        (
            Affine::translate(moved_to)
                * turn
                * Affine::translate(-centre.to_vec2()),
            turn,
        )
    }
    /// The part of the text selected. It applies only while the text's
    /// content is the one it was made from.
    #[must_use]
    pub fn range(&self) -> &TextRange {
        &self.range
    }
}

/// What layout gives a text, kept with it and brought up to date by
/// [`Text::shape`].
#[derive(Clone, Debug, Default)]
struct Shaped {
    layout: LayoutCache,
    // Consecutive letters or words in source order cannot overlap or
    // duplicate an earlier range. Keep that prefix cheap to append and read.
    disjoint_prefix: usize,
    active_count: u32,
    #[cfg(feature = "math")]
    order: Vec<usize>,
    /// The layout build and selection count `covering` was made for.
    mapped: Option<(usize, usize)>,
    /// Per run, adjacent glyphs sharing the same selections.
    spans: Vec<Vec<PaintSpan>>,
    /// The selections covering each span, longest first.
    covering: Vec<u32>,
    /// Each selection's centre in layout space (y down); `None` if it
    /// selects nothing of the current content.
    centres: Vec<Option<Point>>,
}

#[derive(Clone, Debug)]
pub(crate) struct PaintSpan {
    pub(crate) glyphs: std::ops::Range<usize>,
    covering: std::ops::Range<usize>,
}

/// The fonts a world starts with: the application's.
pub(crate) fn world_fonts() -> Box<FontSystem> {
    Box::new(fonts::snapshot())
}

impl Text {
    /// White 24-unit text, in the world's font.
    #[must_use]
    pub fn new(content: impl Into<Arc<str>>) -> Self {
        Self {
            #[cfg(feature = "math")]
            math: None,
            #[cfg(feature = "math")]
            math_edits: Vec::new(),
            content: content.into(),
            layout: LayoutStyle::default(),
            fill: Color::WHITE,
            stroke_color: Color::TRANSPARENT,
            stroke_width: 0.0,
            selections: Vec::new(),
            shaped: Uncompared::default(),
        }
    }

    /// With font size `size`, in canvas units.
    #[must_use]
    pub fn font_size(mut self, size: f64) -> Self {
        self.layout.size = size;
        self
    }

    /// With font weight `weight`, such as [`FontWeight::BOLD`].
    #[must_use]
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.layout.weight = weight;
        self
    }

    /// In `family`: one font's name, or an array of them, of which each
    /// letter is in the first that has it. They are names of the
    /// [application's](scenery_text::fonts) fonts; the world's font is
    /// used for what none has.
    #[must_use]
    pub fn family(mut self, family: impl Into<FontFamily>) -> Self {
        self.layout.family = family.into();
        self
    }

    /// Aligned `align`: which side of the block the position marks, and
    /// how its lines line up.
    #[must_use]
    pub fn align(mut self, align: TextAlign) -> Self {
        self.layout.align = align;
        self
    }

    /// Wrapped to lines at most `width` canvas units long.
    #[must_use]
    pub fn wrap_width(mut self, width: f64) -> Self {
        self.layout.wrap_width = width;
        self
    }

    /// With fill colour `fill`.
    #[must_use]
    pub fn fill(self, fill: Color) -> Self {
        Self { fill, ..self }
    }

    /// With an outline of `color`, `width` canvas units wide, behind the
    /// fill.
    #[must_use]
    pub fn stroke(self, color: Color, width: f64) -> Self {
        Self {
            stroke_color: color,
            stroke_width: width,
            ..self
        }
    }

    /// Selects `range`, returning its index among
    /// [`selections`](Self::selections). Selecting a range again returns
    /// the existing selection. A new one inherits its colour and has
    /// full opacity and no transform.
    pub fn select(&mut self, range: TextRange) -> usize {
        let index = self.reserve_selection(range);
        if self.selections[index].order == 0 {
            self.shaped.active_count += 1;
            self.selections[index].order = self.shaped.active_count;
        }
        index
    }

    /// Reserve a selection for a reactive reader without affecting paint
    /// precedence. Call [`Self::select`] on the same range before writing.
    pub fn reserve_selection(&mut self, range: TextRange) -> usize {
        let extends_prefix = self.shaped.disjoint_prefix
            == self.selections.len()
            && !range.range().is_empty()
            && self.selections.last().is_none_or(|s| {
                s.range.range().end <= range.range().start
            });
        if extends_prefix {
            self.shaped.disjoint_prefix += 1;
        } else if let Some(index) =
            self.selections.iter().position(|s| s.range == range)
        {
            return index;
        }
        self.selections.push(Selection {
            #[cfg(feature = "math")]
            primitives: self
                .math
                .as_ref()
                .map_or_else(Vec::new, |m| m.select(range.range())),
            range,
            order: 0,
            fill: None,
            opacity: 1.0,
            transform: Transform::IDENTITY,
        });
        self.selections.len() - 1
    }

    /// The single colour from which to animate this selection. A partial
    /// overlap can colour some glyphs but cannot supply a range-wide value.
    pub fn selection_fill(&self, index: usize) -> Option<&Color> {
        let selection = self.selections.get(index)?;
        if let Some(fill) = &selection.fill {
            return Some(fill);
        }
        let inherited = self
            .selection_parents(index)
            .filter_map(|i| {
                self.selections[i]
                    .fill
                    .as_ref()
                    .map(|fill| (self.selections[i].order, fill))
            })
            .max_by_key(|(order, _)| *order);
        Some(inherited.map_or(&self.fill, |(_, fill)| fill))
    }

    /// Containing paint owners in descending precedence, for dependency planning.
    ///
    /// # Panics
    /// Panics for an unknown selection index.
    pub fn ordered_selection_parents(
        &self,
        index: usize,
    ) -> impl Iterator<Item = usize> {
        let mut parents: Vec<_> =
            self.selection_parents(index).collect();
        parents.sort_unstable_by_key(|&i| {
            std::cmp::Reverse(self.selections[i].order)
        });
        parents.into_iter()
    }

    /// Earlier paint owners whose colour can apply to the entire selection.
    /// A read-only selection can inherit from any containing owner.
    ///
    /// # Panics
    /// Panics for an unknown selection index.
    fn selection_parents(
        &self,
        index: usize,
    ) -> impl Iterator<Item = usize> + '_ {
        let selection = &self.selections[index];
        let range = selection.range.range();
        let start = if index < self.shaped.disjoint_prefix {
            self.shaped.disjoint_prefix
        } else {
            0
        };
        (start..self.selections.len()).filter(move |&i| {
            let s = &self.selections[i];
            if s.order == 0
                || (selection.order != 0
                    && s.order >= selection.order)
            {
                return false;
            }
            let outer = s.range.range();
            outer.start <= range.start
                && outer.end >= range.end
                && s.range.source() == selection.range.source()
        })
    }

    /// Every selection, in the order they were made.
    #[must_use]
    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    /// Selection `index`, to change.
    ///
    /// # Panics
    ///
    /// If there is no selection `index`.
    #[track_caller]
    #[inline]
    pub fn selection_mut(&mut self, index: usize) -> &mut Selection {
        let count = self.selections.len();
        self.selections.get_mut(index).unwrap_or_else(|| {
            panic!("selection {index} of a text with {count}")
        })
    }

    /// The laid-out block's size in canvas units (before the node's
    /// scale), as of the last [`World::update`](crate::World::update).
    #[must_use]
    pub fn size(&self) -> Size {
        #[cfg(feature = "math")]
        if let Some(m) = &self.math {
            return m.size(self);
        }
        self.prepared().map_or(Size::ZERO, |layout| layout.size)
    }

    /// The layout as of the last update.
    pub(crate) fn prepared(&self) -> Option<&PreparedText> {
        self.shaped.layout.prepared()
    }

    /// The selections covering a span, longest first.
    pub(crate) fn covering(&self, span: &PaintSpan) -> &[u32] {
        &self.shaped.covering[span.covering.clone()]
    }

    /// Adjacent glyphs of a layout run that share their selections.
    pub(crate) fn spans(&self, run: usize) -> &[PaintSpan] {
        &self.shaped.spans[run]
    }

    /// Selection `index` and its centre in layout space, if it selects
    /// part of the current content.
    pub(crate) fn selection_at(
        &self,
        index: u32,
    ) -> (&Selection, Option<Point>) {
        (
            &self.selections[index as usize],
            self.shaped.centres[index as usize],
        )
    }

    #[cfg(feature = "math")]
    pub(crate) fn math_selections(
        &self,
    ) -> impl Iterator<Item = (usize, &Selection, Point)> {
        self.shaped.order.iter().filter_map(|&i| {
            Some((i, &self.selections[i], self.shaped.centres[i]?))
        })
    }

    /// Whether it is laid out with fonts, as all but equations are.
    pub(crate) fn needs_fonts(&self) -> bool {
        #[cfg(feature = "math")]
        return self.math.is_none();
        #[cfg(not(feature = "math"))]
        true
    }

    /// Lays the text out again if its content, style or `fonts` changed,
    /// and maps its glyphs to its selections again if either changed.
    pub(crate) fn shape(
        &mut self,
        fonts: &mut Option<Box<FontSystem>>,
    ) {
        #[cfg(feature = "math")]
        if let Some(math) = &self.math {
            let shaped = &mut *self.shaped;
            shaped.centres.clear();
            shaped.centres.extend(self.selections.iter().map(|s| {
                math.centre(
                    &s.primitives,
                    self.layout.size,
                    &self.math_edits,
                )
            }));
            if shaped.order.len() != self.selections.len() {
                shaped.order = (0..self.selections.len()).collect();
                shaped.order.sort_by_key(|&i| {
                    std::cmp::Reverse(
                        self.selections[i].range.range().len(),
                    )
                });
            }
            return;
        }
        let Shaped {
            layout: cache,
            mapped,
            spans,
            covering,
            centres,
            ..
        } = &mut *self.shaped;
        cache.get(
            fonts.get_or_insert_with(world_fonts),
            &self.content,
            &self.layout,
        );
        let key = (cache.builds(), self.selections.len());
        if *mapped == Some(key) {
            return;
        }
        let layout = cache.prepared().expect("laid out just now");
        spans.resize_with(layout.runs.len(), Vec::new);
        covering.clear();
        centres.clear();
        centres.extend(self.selections.iter().map(|selection| {
            layout
                .selection_bounds(&selection.range)
                .map(|bounds| bounds.center())
        }));
        // Longest first, so painting nests the shorter inside; equal
        // lengths keep the order they were made in.
        let mut order: Vec<u32> = (0..self.selections.len())
            .map(|index| {
                u32::try_from(index).expect("under 2^32 selections")
            })
            .collect();
        order.sort_by_key(|&index| {
            std::cmp::Reverse(
                self.selections[index as usize].range.range().len(),
            )
        });
        for (run, run_spans) in layout.runs.iter().zip(spans) {
            run_spans.clear();
            for (index, glyph) in run.glyphs.iter().enumerate() {
                let start = covering.len();
                covering.extend(order.iter().copied().filter(
                    |&index| {
                        self.selections[index as usize]
                            .range
                            .overlaps(&layout.source, &glyph.source)
                    },
                ));
                if let Some(last) = run_spans.last_mut()
                    && covering[last.covering.clone()]
                        == covering[start..]
                {
                    last.glyphs.end = index + 1;
                    covering.truncate(start);
                } else {
                    run_spans.push(PaintSpan {
                        glyphs: index..index + 1,
                        covering: start..covering.len(),
                    });
                }
            }
        }
        *mapped = Some(key);
    }
}

/// A cache kept beside the fields it is derived from, equal to any other,
/// so two texts compare by what they show and not by their cached layout.
#[derive(Clone, Debug, Default)]
struct Uncompared<T>(T);

impl<T> PartialEq for Uncompared<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl<T> std::ops::Deref for Uncompared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> std::ops::DerefMut for Uncompared<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

super::stored_in!(Text, texts, shaped);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equality_ignores_the_cached_layout_but_not_what_is_shown() {
        let fresh = Text::new("Hi");
        let mut shaped = fresh.clone();
        shaped.shape(&mut None);
        assert!(shaped.prepared().is_some());
        assert_eq!(shaped, fresh);
        assert_ne!(shaped, fresh.fill(Color::BLACK));
    }
}
