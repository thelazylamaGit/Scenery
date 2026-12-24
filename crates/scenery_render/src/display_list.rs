//! [`DisplayList`]: a recorded frame, for backends that need all of it
//! before drawing.

use std::sync::Arc;

use kurbo::{Affine, BezPath, Circle, Line, PathEl, Stroke};
use peniko::{Color, ColorStops, FontData, Gradient};
use smallvec::SmallVec;

use crate::{
    ClipShape, Fill, Glyph, GlyphMethod, GlyphRun, GlyphStyle, Mask,
    Paint, PlacedGradient, RoundedBox, Shadow, Sink, StrokePaint,
};

/// A frame recorded as one vector per primitive kind, plus side tables for
/// data whose size varies (stroke styles, gradients, clips, masks, outline path
/// elements, shared path geometry, fonts, glyphs). Clear and refill it
/// each frame; it keeps its allocations. Two lists are equal if the same
/// items were recorded in the same order.
///
/// # Panics
///
/// Recording panics if a table would exceed `u32::MAX` entries in one
/// frame.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Circle, Point};
/// use peniko::Color;
/// use scenery_render::{DisplayList, Paint, Sink};
///
/// let mut list = DisplayList::new();
/// list.circle(
///     Affine::IDENTITY,
///     Circle::new(Point::ZERO, 10.0),
///     Paint {
///         fill: Some(Color::WHITE.into()),
///         stroke: None,
///     },
/// );
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayList {
    order: Vec<Entry>,
    rects: Vec<RectItem>,
    circles: Vec<CircleItem>,
    segments: Vec<SegmentItem>,
    outlines: Vec<OutlineItem>,
    paths: Vec<PathItem>,
    glyph_runs: Vec<GlyphsItem>,
    shadows: Vec<ShadowItem>,
    strokes: Vec<(Stroke, Color)>,
    gradients: Vec<PlacedGradient>,
    clips: Vec<(Affine, StoredClip)>,
    masks: Vec<(Affine, Mask)>,
    glyph_strokes: Vec<Stroke>,
    elements: Vec<PathEl>,
    geometries: Vec<Geometry>,
    fonts: Vec<FontData>,
    coords: Vec<i16>,
    glyphs: Vec<Glyph>,
}

/// One recorded item, as a backend reads it back from a [`DisplayList`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum Item<'a> {
    /// A rectangle, possibly with rounded corners.
    Rect {
        /// From the shape's space to the target's pixels.
        transform: Affine,
        /// The rectangle.
        shape: &'a RoundedBox,
        /// Its fill and outline.
        paint: Paint<'a>,
    },
    /// A circle.
    Circle {
        /// From the shape's space to the target's pixels.
        transform: Affine,
        /// The circle.
        shape: &'a Circle,
        /// Its fill and outline.
        paint: Paint<'a>,
    },
    /// A straight stroked segment.
    Segment {
        /// From the shape's space to the target's pixels.
        transform: Affine,
        /// The segment.
        shape: &'a Line,
        /// Its stroke.
        stroke: StrokePaint<'a>,
    },
    /// A short outline given by its path elements.
    Outline {
        /// From the shape's space to the target's pixels.
        transform: Affine,
        /// The outline's path elements.
        elements: &'a [PathEl],
        /// Its fill and outline.
        paint: Paint<'a>,
    },
    /// A path with shared geometry.
    Path {
        /// From the shape's space to the target's pixels.
        transform: Affine,
        /// The path.
        geometry: &'a Arc<BezPath>,
        /// Its fill and outline.
        paint: Paint<'a>,
    },
    /// A run of glyphs.
    Glyphs {
        /// The settings the glyphs share.
        run: GlyphRun<'a>,
        /// The glyphs.
        glyphs: &'a [Glyph],
    },
    /// A box's shadow.
    BoxShadow {
        /// From the box's space to the target's pixels.
        transform: Affine,
        /// The box casting it.
        shape: &'a RoundedBox,
        /// The shadow.
        shadow: &'a Shadow,
    },
    /// The start of a clip: the items up to the matching
    /// [`PopClip`](Self::PopClip) are drawn only within `shape`.
    PushClip {
        /// From the clip's space to the target's pixels.
        transform: Affine,
        /// The clip.
        shape: ClipShape<'a>,
    },
    /// The end of the clip pushed last.
    PopClip,
    /// The start of a mask: the items up to the matching
    /// [`PopMask`](Self::PopMask) are faded by `mask`, as one group.
    PushMask {
        /// From the mask's space to the target's pixels.
        transform: Affine,
        /// The mask.
        mask: &'a Mask,
    },
    /// The end of the mask pushed last.
    PopMask,
    /// The start of a [section](Sink::section), which draws nothing.
    Section,
}

impl Item<'_> {
    /// Sends this item to `sink`.
    pub fn replay(self, sink: &mut impl Sink) {
        match self {
            Item::Rect {
                transform,
                shape,
                paint,
            } => sink.rect(transform, *shape, paint),
            Item::Circle {
                transform,
                shape,
                paint,
            } => sink.circle(transform, *shape, paint),
            Item::Segment {
                transform,
                shape,
                stroke,
            } => sink.segment(transform, *shape, stroke),
            Item::Outline {
                transform,
                elements,
                paint,
            } => sink.outline(transform, elements, paint),
            Item::Path {
                transform,
                geometry,
                paint,
            } => sink.path(transform, geometry, paint),
            Item::Glyphs { run, glyphs } => {
                sink.glyphs(run, glyphs.iter().copied());
            }
            Item::BoxShadow {
                transform,
                shape,
                shadow,
            } => sink.box_shadow(transform, *shape, *shadow),
            Item::PushClip { transform, shape } => {
                sink.push_clip(transform, shape);
            }
            Item::PopClip => sink.pop_clip(),
            Item::PushMask { transform, mask } => {
                sink.push_mask(transform, *mask);
            }
            Item::PopMask => sink.pop_mask(),
            Item::Section => sink.section(),
        }
    }
}

/// A shared path, compared by pointer first: one drawn again is usually
/// the same path, however long.
#[derive(Debug, Clone)]
struct Geometry(Arc<BezPath>);

impl PartialEq for Geometry {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// A clip's shape as the list keeps it: a path shared, not copied.
#[derive(Debug, Clone, PartialEq)]
enum StoredClip {
    RoundedBox(RoundedBox),
    Path(Geometry),
}

/// Which kind an entry of the paint order is, and its index in that kind's
/// vector.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Entry {
    Rect(u32),
    Circle(u32),
    Segment(u32),
    Outline(u32),
    Path(u32),
    Glyphs(u32),
    BoxShadow(u32),
    PushClip(u32),
    PopClip,
    PushMask(u32),
    PopMask,
    Section,
}

/// A [`Paint`] with its gradient and stroke stored in the list's tables.
#[derive(Debug, Clone, Copy, PartialEq)]
struct StoredPaint {
    fill: Option<StoredFill>,
    stroke: Option<u32>,
}

/// A [`Fill`], its gradients by where they are in the list's gradient
/// table.
#[derive(Debug, Clone, Copy, PartialEq)]
enum StoredFill {
    Solid(Color),
    Gradient(u32),
    Gradients(Span),
}

/// A range of one of the list's tables.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    start: u32,
    end: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RectItem {
    transform: Affine,
    shape: RoundedBox,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CircleItem {
    transform: Affine,
    shape: Circle,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SegmentItem {
    transform: Affine,
    shape: Line,
    stroke: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct OutlineItem {
    transform: Affine,
    elements: Span,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PathItem {
    transform: Affine,
    geometry: u32,
    paint: StoredPaint,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ShadowItem {
    transform: Affine,
    shape: RoundedBox,
    shadow: Shadow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct GlyphsItem {
    transform: Affine,
    font_size: f32,
    /// Into `glyph_strokes`, or [`FILLED`] if the run is filled: an
    /// `Option` would take four more bytes, and the method eight.
    stroke: u32,
    font: u32,
    coords: Span,
    glyphs: Span,
    method: GlyphMethod,
}

/// [`GlyphsItem::stroke`] for a filled run.
const FILLED: u32 = u32::MAX;

const _: () = assert!(size_of::<GlyphsItem>() == 80);
const _: () = assert!(size_of::<StoredPaint>() == 28);

/// The index the next entry of a table gets.
fn next_index<T>(table: &[T]) -> u32 {
    u32::try_from(table.len())
        .expect("a display list table holds under 2^32 entries")
}

/// Appends `items` to `table`, returning where they landed.
fn extend<T: Copy>(table: &mut Vec<T>, items: &[T]) -> Span {
    let start = next_index(table);
    table.extend_from_slice(items);
    Span {
        start,
        end: next_index(table),
    }
}

fn slice<T>(table: &[T], span: Span) -> &[T] {
    &table[span.start as usize..span.end as usize]
}

/// `gradient`, its stops copied as memory, where cloning them goes through
/// each: a frame copies every gradient it draws.
#[inline]
fn copied(gradient: &Gradient) -> Gradient {
    Gradient {
        stops: ColorStops(SmallVec::from_slice(&gradient.stops)),
        ..*gradient
    }
}

impl DisplayList {
    /// An empty list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of items recorded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Whether nothing is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Removes every item, keeping the allocations for the next frame.
    pub fn clear(&mut self) {
        let Self {
            order,
            rects,
            circles,
            segments,
            outlines,
            paths,
            glyph_runs,
            shadows,
            strokes,
            gradients,
            clips,
            masks,
            glyph_strokes,
            elements,
            geometries,
            fonts,
            coords,
            glyphs,
        } = self;
        order.clear();
        rects.clear();
        circles.clear();
        segments.clear();
        outlines.clear();
        paths.clear();
        glyph_runs.clear();
        shadows.clear();
        strokes.clear();
        gradients.clear();
        clips.clear();
        masks.clear();
        glyph_strokes.clear();
        elements.clear();
        geometries.clear();
        fonts.clear();
        coords.clear();
        glyphs.clear();
    }

    /// Sends every item to `sink`, in paint order.
    pub fn replay(&self, sink: &mut impl Sink) {
        for item in self.items() {
            item.replay(sink);
        }
    }

    /// Every item, in paint order.
    pub fn items(
        &self,
    ) -> impl ExactSizeIterator<Item = Item<'_>> + '_ {
        self.order.iter().map(|entry| self.item(*entry))
    }

    /// The item at `index` of the paint order, or `None` past the end.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<Item<'_>> {
        self.order.get(index).map(|entry| self.item(*entry))
    }

    /// The items at `range` of the paint order.
    ///
    /// # Panics
    ///
    /// If `range` reaches past the list's [`len`](Self::len).
    pub fn items_in(
        &self,
        range: std::ops::Range<usize>,
    ) -> impl ExactSizeIterator<Item = Item<'_>> + '_ {
        self.order[range].iter().map(|entry| self.item(*entry))
    }

    fn item(&self, entry: Entry) -> Item<'_> {
        match entry {
            Entry::Rect(i) => {
                let item = &self.rects[i as usize];
                Item::Rect {
                    transform: item.transform,
                    shape: &item.shape,
                    paint: self.paint(item.paint),
                }
            }
            Entry::Circle(i) => {
                let item = &self.circles[i as usize];
                Item::Circle {
                    transform: item.transform,
                    shape: &item.shape,
                    paint: self.paint(item.paint),
                }
            }
            Entry::Segment(i) => {
                let item = &self.segments[i as usize];
                Item::Segment {
                    transform: item.transform,
                    shape: &item.shape,
                    stroke: self.stroke_paint(item.stroke),
                }
            }
            Entry::Outline(i) => {
                let item = &self.outlines[i as usize];
                Item::Outline {
                    transform: item.transform,
                    elements: slice(&self.elements, item.elements),
                    paint: self.paint(item.paint),
                }
            }
            Entry::Path(i) => {
                let item = &self.paths[i as usize];
                Item::Path {
                    transform: item.transform,
                    geometry: &self.geometries
                        [item.geometry as usize]
                        .0,
                    paint: self.paint(item.paint),
                }
            }
            Entry::Glyphs(i) => {
                let item = &self.glyph_runs[i as usize];
                Item::Glyphs {
                    run: GlyphRun {
                        transform: item.transform,
                        font: &self.fonts[item.font as usize],
                        font_size: item.font_size,
                        normalized_coords: slice(
                            &self.coords,
                            item.coords,
                        ),
                        style: match item.stroke {
                            FILLED => GlyphStyle::Fill,
                            i => GlyphStyle::Stroke(
                                &self.glyph_strokes[i as usize],
                            ),
                        },
                        method: item.method,
                    },
                    glyphs: slice(&self.glyphs, item.glyphs),
                }
            }
            Entry::BoxShadow(i) => {
                let item = &self.shadows[i as usize];
                Item::BoxShadow {
                    transform: item.transform,
                    shape: &item.shape,
                    shadow: &item.shadow,
                }
            }
            Entry::PushClip(i) => {
                let (transform, shape) = &self.clips[i as usize];
                Item::PushClip {
                    transform: *transform,
                    shape: match shape {
                        StoredClip::RoundedBox(rect) => {
                            ClipShape::RoundedBox(*rect)
                        }
                        StoredClip::Path(path) => {
                            ClipShape::Path(&path.0)
                        }
                    },
                }
            }
            Entry::PopClip => Item::PopClip,
            Entry::PushMask(i) => {
                let (transform, mask) = &self.masks[i as usize];
                Item::PushMask {
                    transform: *transform,
                    mask,
                }
            }
            Entry::PopMask => Item::PopMask,
            Entry::Section => Item::Section,
        }
    }

    fn store(&mut self, paint: Paint<'_>) -> StoredPaint {
        StoredPaint {
            fill: paint.fill.map(|fill| self.store_fill(fill)),
            stroke: paint
                .stroke
                .map(|stroke| self.store_stroke(stroke)),
        }
    }

    fn store_fill(&mut self, fill: Fill<'_>) -> StoredFill {
        match fill {
            Fill::Solid(color) => StoredFill::Solid(color),
            Fill::Gradient {
                gradient,
                transform,
            } => {
                let index = next_index(&self.gradients);
                self.gradients.push(PlacedGradient {
                    gradient: copied(gradient),
                    transform,
                });
                StoredFill::Gradient(index)
            }
            Fill::Gradients(gradients) => {
                self.store_gradients(gradients)
            }
        }
    }

    // Apart, as it would keep storing the common fills from being inlined.
    #[inline(never)]
    fn store_gradients(
        &mut self,
        gradients: &[PlacedGradient],
    ) -> StoredFill {
        let start = next_index(&self.gradients);
        self.gradients.extend(gradients.iter().map(|placed| {
            PlacedGradient {
                gradient: copied(&placed.gradient),
                transform: placed.transform,
            }
        }));
        StoredFill::Gradients(Span {
            start,
            end: next_index(&self.gradients),
        })
    }

    fn store_stroke(&mut self, stroke: StrokePaint<'_>) -> u32 {
        let index = next_index(&self.strokes);
        self.strokes.push((stroke.style.clone(), stroke.color));
        index
    }

    fn paint(&self, paint: StoredPaint) -> Paint<'_> {
        Paint {
            fill: paint.fill.map(|fill| match fill {
                StoredFill::Solid(color) => Fill::Solid(color),
                StoredFill::Gradient(index) => {
                    let placed = &self.gradients[index as usize];
                    Fill::Gradient {
                        gradient: &placed.gradient,
                        transform: placed.transform,
                    }
                }
                StoredFill::Gradients(span) => {
                    Fill::Gradients(slice(&self.gradients, span))
                }
            }),
            stroke: paint
                .stroke
                .map(|stroke| self.stroke_paint(stroke)),
        }
    }

    fn stroke_paint(&self, index: u32) -> StrokePaint<'_> {
        let (style, color) = &self.strokes[index as usize];
        StrokePaint {
            style,
            color: *color,
        }
    }
}

impl Sink for DisplayList {
    #[inline]
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        self.order.push(Entry::Rect(next_index(&self.rects)));
        self.rects.push(RectItem {
            transform,
            shape,
            paint,
        });
    }

    #[inline]
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        self.order.push(Entry::Circle(next_index(&self.circles)));
        self.circles.push(CircleItem {
            transform,
            shape,
            paint,
        });
    }

    #[inline]
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        let stroke = self.store_stroke(stroke);
        self.order.push(Entry::Segment(next_index(&self.segments)));
        self.segments.push(SegmentItem {
            transform,
            shape,
            stroke,
        });
    }

    #[inline]
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        let elements = extend(&mut self.elements, elements);
        self.order.push(Entry::Outline(next_index(&self.outlines)));
        self.outlines.push(OutlineItem {
            transform,
            elements,
            paint,
        });
    }

    #[inline]
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        let paint = self.store(paint);
        let index = next_index(&self.geometries);
        self.geometries.push(Geometry(Arc::clone(geometry)));
        self.order.push(Entry::Path(next_index(&self.paths)));
        self.paths.push(PathItem {
            transform,
            geometry: index,
            paint,
        });
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let font = next_index(&self.fonts);
        self.fonts.push(run.font.clone());
        let coords = extend(&mut self.coords, run.normalized_coords);
        let stroke = match run.style {
            GlyphStyle::Fill => FILLED,
            GlyphStyle::Stroke(style) => {
                let index = next_index(&self.glyph_strokes);
                self.glyph_strokes.push(style.clone());
                index
            }
        };
        let start = next_index(&self.glyphs);
        self.glyphs.extend(glyphs);
        let glyphs = Span {
            start,
            end: next_index(&self.glyphs),
        };
        self.order.push(Entry::Glyphs(next_index(&self.glyph_runs)));
        self.glyph_runs.push(GlyphsItem {
            transform: run.transform,
            font_size: run.font_size,
            stroke,
            font,
            coords,
            glyphs,
            method: run.method,
        });
    }

    #[inline]
    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        shadow: Shadow,
    ) {
        self.order.push(Entry::BoxShadow(next_index(&self.shadows)));
        self.shadows.push(ShadowItem {
            transform,
            shape,
            shadow,
        });
    }

    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        self.order.push(Entry::PushClip(next_index(&self.clips)));
        let shape = match shape {
            ClipShape::RoundedBox(rect) => {
                StoredClip::RoundedBox(rect)
            }
            ClipShape::Path(path) => {
                StoredClip::Path(Geometry(Arc::clone(path)))
            }
        };
        self.clips.push((transform, shape));
    }

    fn pop_clip(&mut self) {
        self.order.push(Entry::PopClip);
    }

    fn push_mask(&mut self, transform: Affine, mask: Mask) {
        self.order.push(Entry::PushMask(next_index(&self.masks)));
        self.masks.push((transform, mask));
    }

    fn pop_mask(&mut self) {
        self.order.push(Entry::PopMask);
    }

    fn section(&mut self) {
        self.order.push(Entry::Section);
    }
}

#[cfg(test)]
mod tests {
    use peniko::Blob;

    use super::*;
    use crate::test_util::{Glyphs, frame, several_gradients};

    /// Writes down every call it receives, so two ways of painting a frame
    /// can be compared call by call.
    #[derive(Default)]
    struct Log(Vec<String>);

    impl Sink for Log {
        fn rect(&mut self, t: Affine, s: RoundedBox, p: Paint<'_>) {
            self.0.push(format!("rect {t:?} {s:?} {p:?}"));
        }
        fn circle(&mut self, t: Affine, s: Circle, p: Paint<'_>) {
            self.0.push(format!("circle {t:?} {s:?} {p:?}"));
        }
        fn segment(
            &mut self,
            t: Affine,
            s: Line,
            p: StrokePaint<'_>,
        ) {
            self.0.push(format!("segment {t:?} {s:?} {p:?}"));
        }
        fn outline(&mut self, t: Affine, e: &[PathEl], p: Paint<'_>) {
            self.0.push(format!("outline {t:?} {e:?} {p:?}"));
        }
        fn path(
            &mut self,
            t: Affine,
            g: &Arc<BezPath>,
            p: Paint<'_>,
        ) {
            self.0.push(format!("path {t:?} {g:?} {p:?}"));
        }
        fn glyphs(
            &mut self,
            run: GlyphRun<'_>,
            glyphs: impl Iterator<Item = Glyph> + Clone,
        ) {
            let glyphs: Vec<Glyph> = glyphs.collect();
            self.0.push(format!("glyphs {run:?} {glyphs:?}"));
        }
        fn box_shadow(
            &mut self,
            t: Affine,
            s: RoundedBox,
            shadow: Shadow,
        ) {
            self.0.push(format!("box_shadow {t:?} {s:?} {shadow:?}"));
        }
        fn push_clip(&mut self, t: Affine, s: ClipShape<'_>) {
            self.0.push(format!("push_clip {t:?} {s:?}"));
        }
        fn pop_clip(&mut self) {
            self.0.push("pop_clip".to_owned());
        }
        fn push_mask(&mut self, t: Affine, m: Mask) {
            self.0.push(format!("push_mask {t:?} {m:?}"));
        }
        fn pop_mask(&mut self) {
            self.0.push("pop_mask".to_owned());
        }
        fn section(&mut self) {
            self.0.push("section".to_owned());
        }
    }

    #[test]
    fn replay_sends_exactly_what_was_recorded() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut direct = Log::default();
        frame(&mut direct, &font, Glyphs::With);

        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        assert_eq!(list.len(), direct.0.len());
        let mut replayed = Log::default();
        list.replay(&mut replayed);
        assert_eq!(replayed.0, direct.0);
    }

    #[test]
    fn several_gradients_are_read_back_as_they_were() {
        let mut direct = Log::default();
        several_gradients(&mut direct);
        let mut list = DisplayList::new();
        several_gradients(&mut list);
        let mut replayed = Log::default();
        list.replay(&mut replayed);
        assert_eq!(replayed.0, direct.0);
        let several =
            |item: &String| item.contains("fill: Some(Gradients([");
        assert!(replayed.0.iter().all(several));
    }

    #[test]
    fn replaying_a_range_sends_just_those_items() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut direct = Log::default();
        frame(&mut direct, &font, Glyphs::With);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        let mut part = Log::default();
        for item in list.items_in(2..5) {
            item.replay(&mut part);
        }
        assert_eq!(part.0, direct.0[2..5]);
    }

    #[test]
    fn lists_are_equal_when_the_same_items_were_recorded() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        // Its paths are equal, but not the same allocations.
        let mut again = DisplayList::new();
        frame(&mut again, &font, Glyphs::With);
        assert_eq!(list, again);

        let mut shorter = DisplayList::new();
        for item in list.items_in(0..list.len() - 1) {
            item.replay(&mut shorter);
        }
        assert_ne!(list, shorter);
    }

    #[test]
    fn lists_differ_when_any_item_moved() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        for moved in 0..list.len() {
            let mut other = DisplayList::new();
            let mut pops = false;
            for (index, mut item) in list.items().enumerate() {
                if index == moved {
                    match &mut item {
                        Item::Rect { transform, .. }
                        | Item::Circle { transform, .. }
                        | Item::Segment { transform, .. }
                        | Item::Outline { transform, .. }
                        | Item::Path { transform, .. }
                        | Item::BoxShadow { transform, .. }
                        | Item::PushClip { transform, .. }
                        | Item::PushMask { transform, .. }
                        | Item::Glyphs {
                            run: GlyphRun { transform, .. },
                            ..
                        } => {
                            *transform =
                                Affine::translate((1.0, 0.0))
                                    * *transform;
                        }
                        Item::PopClip
                        | Item::PopMask
                        | Item::Section => pops = true,
                    }
                }
                item.replay(&mut other);
            }
            assert_eq!(list == other, pops, "item {moved}");
        }
    }

    #[test]
    fn a_cleared_list_replays_nothing() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::With);
        list.clear();
        assert!(list.is_empty());
        let mut replayed = Log::default();
        list.replay(&mut replayed);
        assert!(replayed.0.is_empty(), "replayed {:?}", replayed.0);
    }
}
