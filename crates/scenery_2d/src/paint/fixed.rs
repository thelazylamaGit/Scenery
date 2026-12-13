//! [`FixedStrokes`]: a sink adapter that keeps stroke widths in canvas
//! units, whatever transform they are drawn through.

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, RoundedRect, Stroke,
};
use scenery_render::{
    ClipShape, Glyph, GlyphRun, GlyphStyle, Mask, Paint, Shadow,
    Sink, StrokePaint,
};

/// The stroke a fixed object's outlines are rewritten into, kept between
/// objects so a dashed stroke allocates once.
#[derive(Debug, Default)]
pub(super) struct FixedScratch {
    stroke: Stroke,
}

/// Passes everything on to `sink`, with each stroke's width and dashes
/// divided by how much its transform scales, then times `units`, pixels
/// per canvas unit: as wide on screen as on an unscaled object.
pub(super) struct FixedStrokes<'a, S> {
    sink: &'a mut S,
    scratch: &'a mut FixedScratch,
    units: f64,
}

impl<'a, S: Sink> FixedStrokes<'a, S> {
    pub(super) fn new(
        sink: &'a mut S,
        scratch: &'a mut FixedScratch,
        units: f64,
    ) -> Self {
        Self {
            sink,
            scratch,
            units,
        }
    }
}

/// `style` with its lengths times `factor`, written into `scratch`.
fn rescaled<'s>(
    scratch: &'s mut FixedScratch,
    style: &Stroke,
    transform: Affine,
    units: f64,
) -> &'s Stroke {
    // A non-uniform scale widens strokes by its geometric mean.
    let factor = units / transform.determinant().abs().sqrt();
    let stroke = &mut scratch.stroke;
    stroke.clone_from(style);
    // A collapsed transform draws nothing visible either way.
    if factor.is_finite() {
        stroke.width *= factor;
        stroke.dash_offset *= factor;
        for length in &mut stroke.dash_pattern {
            *length *= factor;
        }
    }
    stroke
}

impl<S: Sink> FixedStrokes<'_, S> {
    fn paint<'p>(
        &'p mut self,
        transform: Affine,
        paint: Paint<'p>,
    ) -> (&'p mut S, Paint<'p>)
    where
        Self: 'p,
    {
        let stroke = paint.stroke.map(|stroke| StrokePaint {
            style: rescaled(
                self.scratch,
                stroke.style,
                transform,
                self.units,
            ),
            color: stroke.color,
        });
        (
            self.sink,
            Paint {
                fill: paint.fill,
                stroke,
            },
        )
    }
}

impl<S: Sink> Sink for FixedStrokes<'_, S> {
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedRect,
        paint: Paint<'_>,
    ) {
        let (sink, paint) = self.paint(transform, paint);
        sink.rect(transform, shape, paint);
    }

    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        let (sink, paint) = self.paint(transform, paint);
        sink.circle(transform, shape, paint);
    }

    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        let style = rescaled(
            self.scratch,
            stroke.style,
            transform,
            self.units,
        );
        self.sink.segment(
            transform,
            shape,
            StrokePaint {
                style,
                color: stroke.color,
            },
        );
    }

    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        let (sink, paint) = self.paint(transform, paint);
        sink.outline(transform, elements, paint);
    }

    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        let (sink, paint) = self.paint(transform, paint);
        sink.path(transform, geometry, paint);
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let style = match run.style {
            GlyphStyle::Fill => GlyphStyle::Fill,
            GlyphStyle::Stroke(style) => {
                GlyphStyle::Stroke(rescaled(
                    self.scratch,
                    style,
                    run.transform,
                    self.units,
                ))
            }
        };
        self.sink.glyphs(GlyphRun { style, ..run }, glyphs);
    }

    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedRect,
        shadow: Shadow,
        inset: bool,
    ) {
        self.sink.box_shadow(transform, shape, shadow, inset);
    }

    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        self.sink.push_clip(transform, shape);
    }

    fn pop_clip(&mut self) {
        self.sink.pop_clip();
    }

    fn push_mask(&mut self, transform: Affine, mask: Mask) {
        self.sink.push_mask(transform, mask);
    }

    fn pop_mask(&mut self) {
        self.sink.pop_mask();
    }
}
