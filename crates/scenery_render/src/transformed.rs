//! [`Transformed`]: a sink seen through a transform.

use std::sync::Arc;

use kurbo::{Affine, BezPath, Circle, Line, PathEl};

use crate::{
    ClipShape, Glyph, GlyphRun, Mask, Paint, RoundedBox, Shadow,
    Sink, StrokePaint,
};

/// Sends every item to another sink with `transform` applied first, so
/// something recorded in its own space can be drawn anywhere: a UI node's
/// recording at its place in the window, or a movie in the box that
/// shows it.
///
/// Only the items' transforms change; gradient transforms are relative
/// to their shapes, and glyph transforms to their glyphs, so they stay.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Rect};
/// use peniko::Color;
/// use scenery_render::{DisplayList, Item, Paint, RoundedBox, Sink, Transformed};
///
/// let mut list = DisplayList::new();
/// let shift = Affine::translate((10.0, 20.0));
/// Transformed::new(&mut list, shift).rect(
///     Affine::IDENTITY,
///     RoundedBox::sharp(Rect::new(0.0, 0.0, 4.0, 4.0)),
///     Paint { fill: Some(Color::WHITE.into()), stroke: None },
/// );
/// let Some(Item::Rect { transform, .. }) = list.get(0) else { panic!() };
/// assert_eq!(transform, shift);
/// ```
#[derive(Debug)]
pub struct Transformed<'a, S> {
    sink: &'a mut S,
    transform: Affine,
}

impl<'a, S: Sink> Transformed<'a, S> {
    /// `sink`, with `transform` applied before each item's own.
    pub fn new(sink: &'a mut S, transform: Affine) -> Self {
        Self { sink, transform }
    }

    /// The transform applied to every item.
    #[must_use]
    pub fn transform(&self) -> Affine {
        self.transform
    }
}

impl<S: Sink> Sink for Transformed<'_, S> {
    #[inline]
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    ) {
        self.sink.rect(self.transform * transform, shape, paint);
    }

    #[inline]
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        self.sink.circle(self.transform * transform, shape, paint);
    }

    #[inline]
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        self.sink.segment(self.transform * transform, shape, stroke);
    }

    #[inline]
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        self.sink.outline(
            self.transform * transform,
            elements,
            paint,
        );
    }

    #[inline]
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        self.sink.path(self.transform * transform, geometry, paint);
    }

    #[inline]
    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let run = GlyphRun {
            transform: self.transform * run.transform,
            ..run
        };
        self.sink.glyphs(run, glyphs);
    }

    #[inline]
    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        shadow: Shadow,
    ) {
        self.sink.box_shadow(
            self.transform * transform,
            shape,
            shadow,
        );
    }

    #[inline]
    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        self.sink.push_clip(self.transform * transform, shape);
    }

    #[inline]
    fn pop_clip(&mut self) {
        self.sink.pop_clip();
    }

    #[inline]
    fn push_mask(&mut self, transform: Affine, mask: Mask) {
        self.sink.push_mask(self.transform * transform, mask);
    }

    #[inline]
    fn pop_mask(&mut self) {
        self.sink.pop_mask();
    }

    #[inline]
    fn section(&mut self) {
        self.sink.section();
    }
}

#[cfg(test)]
mod tests {
    use peniko::{Blob, FontData};

    use super::*;
    use crate::DisplayList;
    use crate::test_util::{Glyphs, frame};

    /// Every kind of item comes out with the outer transform first, and
    /// otherwise as it went in.
    #[test]
    fn every_item_gets_the_transform_first() {
        let font = FontData::new(Blob::new(Arc::new([1u8, 2, 3])), 0);
        let mut source = DisplayList::new();
        frame(&mut source, &font, Glyphs::With);
        let outer =
            Affine::translate((3.0, -7.0)) * Affine::scale(2.0);
        let mut through = DisplayList::new();
        source.replay(&mut Transformed::new(&mut through, outer));

        let mut expected = DisplayList::new();
        for item in source.items() {
            let mut one = DisplayList::new();
            item.replay(&mut one);
            expected_item(&one, outer, &mut expected);
        }
        assert_eq!(format!("{through:?}"), format!("{expected:?}"));
    }

    /// Replays `one` (a single item) into `out`, its transform
    /// premultiplied by `outer` by hand.
    fn expected_item(
        one: &DisplayList,
        outer: Affine,
        out: &mut DisplayList,
    ) {
        use crate::Item;
        let item = one.get(0).expect("one item");
        match item {
            Item::Rect {
                transform,
                shape,
                paint,
            } => out.rect(outer * transform, *shape, paint),
            Item::Circle {
                transform,
                shape,
                paint,
            } => out.circle(outer * transform, *shape, paint),
            Item::Segment {
                transform,
                shape,
                stroke,
            } => out.segment(outer * transform, *shape, stroke),
            Item::Outline {
                transform,
                elements,
                paint,
            } => out.outline(outer * transform, elements, paint),
            Item::Path {
                transform,
                geometry,
                paint,
            } => out.path(outer * transform, geometry, paint),
            Item::Glyphs { run, glyphs } => out.glyphs(
                GlyphRun {
                    transform: outer * run.transform,
                    ..run
                },
                glyphs.iter().copied(),
            ),
            Item::BoxShadow {
                transform,
                shape,
                shadow,
            } => out.box_shadow(outer * transform, *shape, *shadow),
            Item::PushClip { transform, shape } => {
                out.push_clip(outer * transform, shape);
            }
            Item::PopClip => out.pop_clip(),
            Item::PushMask { transform, mask } => {
                out.push_mask(outer * transform, *mask);
            }
            Item::PopMask => out.pop_mask(),
            Item::Section => out.section(),
        }
    }
}
