//! Draws `scenery_render` frames with Vello's sparse-strip renderers:
//! [`Canvas`] is a [`Sink`] over any [`Context`], the drawing API that
//! `vello_cpu` and `vello_gpu` share, so both backends draw the same way.
//!
//! The backends (`scenery_render_vello_cpu`, `scenery_render_vello_gpu`)
//! implement [`Context`] for their renderer and its glyph caches, and keep
//! a [`Canvas`] to paint into.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, Rect, Shape, Stroke,
};
use peniko::{BlendMode, Color, Compose, FontData, Gradient, Mix};
use vello_common::paint::PaintType;

use scenery_render::{
    ClipShape, Fill, Glyph, GlyphRun, GlyphStyle, GlyphTransform,
    Mask, Paint, PlacedGradient, RoundedBox, Shadow, Sink,
    StrokePaint, layer_area,
};

/// Vello's tolerance for flattening curved shapes into path segments, used
/// here too so every backend draws the same outlines.
const SHAPE_TOLERANCE: f64 = 0.1;

/// The drawing API `vello_cpu`'s `RenderContext` and `vello_gpu`'s `Scene`
/// share: a transform, paint and stroke that later draws use, and the
/// draws, clips and layers. Each method does what the method of the same
/// name does in both.
pub trait Context {
    /// What draws a glyph run: the renderer's glyph-run backend, borrowing
    /// the renderer and its glyph caches.
    type GlyphBackend<'a>: glifo::GlyphRunBackend<'a>
    where
        Self: 'a;

    /// Sets the transform later draws, clips and layers use.
    fn set_transform(&mut self, transform: Affine);
    /// Sets the paint later draws use.
    fn set_paint(&mut self, paint: PaintType);
    /// Sets the transform from the paint's space to the shape's.
    fn set_paint_transform(&mut self, transform: Affine);
    /// Removes the paint transform.
    fn reset_paint_transform(&mut self);
    /// Sets the stroke later strokes use.
    fn set_stroke(&mut self, stroke: Stroke);
    /// Fills `path` with the paint.
    fn fill_path(&mut self, path: &BezPath);
    /// Strokes `path` with the paint and stroke.
    fn stroke_path(&mut self, path: &BezPath);
    /// Fills `rect` with the paint.
    fn fill_rect(&mut self, rect: &Rect);
    /// Strokes `rect` with the paint and stroke.
    fn stroke_rect(&mut self, rect: &Rect);
    /// Fills `path` with a blurred rounded rectangle in the paint's colour,
    /// or with what the blur leaves when `invert` is set.
    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        rect: &Rect,
        radius: f32,
        std_dev: f32,
        invert: bool,
    );
    /// Clips later draws to `path`.
    fn push_clip_path(&mut self, path: &BezPath);
    /// Clips later draws to `rect`.
    fn push_clip_rect(&mut self, rect: &Rect);
    /// Removes the clip pushed last.
    fn pop_clip(&mut self);
    /// Draws later content into a layer, composited when it's popped:
    /// clipped to `clip`, with `blend` and faded to `opacity`.
    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
    );
    /// Composites the layer pushed last.
    fn pop_layer(&mut self);
    /// A glyph run in `font`, drawn with the transform and paint.
    fn glyph_run<'a>(
        &'a mut self,
        font: &FontData,
    ) -> glifo::GlyphRunBuilder<'a, Self::GlyphBackend<'a>>;
}

/// A [`Sink`] drawing into a [`Context`]: rectangles, circles and segments
/// are built into one reused path at Vello's tolerance, sharp rectangles
/// take the rectangle fast path, and glyph hinting is off to match Vello.
///
/// Keep one per renderer: it reuses its path between frames.
#[derive(Debug)]
pub struct Canvas<C> {
    context: C,
    /// Shapes the context only takes as paths are built here, reusing its
    /// allocation frame after frame.
    path: BezPath,
    /// The masks pushed and not yet popped, innermost last: a mask is
    /// drawn after its content, when it's popped.
    masks: Vec<(Affine, Mask)>,
}

impl<C: Context> Canvas<C> {
    /// A canvas drawing into `context`.
    #[must_use]
    pub fn new(context: C) -> Self {
        Self {
            context,
            path: BezPath::new(),
            masks: Vec::new(),
        }
    }

    /// The context drawn into.
    #[must_use]
    pub fn context(&self) -> &C {
        &self.context
    }

    /// The context drawn into, to render or reset it.
    pub fn context_mut(&mut self) -> &mut C {
        &mut self.context
    }

    /// Forgets the painted frame: resets the context with `reset`, and
    /// forgets masks left open.
    pub fn reset(&mut self, reset: impl FnOnce(&mut C)) {
        reset(&mut self.context);
        self.masks.clear();
    }

    /// Fills, then strokes, the path in `self.path`.
    fn paint_path(&mut self, transform: Affine, paint: Paint<'_>) {
        self.context.set_transform(transform);
        if let Some(fill) = paint.fill {
            fill_path(&mut self.context, transform, fill, &self.path);
        }
        if let Some(stroke) = paint.stroke {
            self.set_stroke(stroke);
            self.context.stroke_path(&self.path);
        }
    }

    fn set_stroke(&mut self, stroke: StrokePaint<'_>) {
        self.context.set_paint(stroke.color.into());
        self.context.set_stroke(stroke.style.clone());
    }

    /// Puts `rect`'s outline in `self.path`, replacing what it held.
    fn build_rect(&mut self, rect: Rect) {
        self.build_path(rect.path_elements(SHAPE_TOLERANCE));
    }

    /// Puts `elements` in `self.path`, replacing what it held.
    fn build_path(
        &mut self,
        elements: impl IntoIterator<Item = PathEl>,
    ) {
        self.path.truncate(0);
        self.path.extend(elements);
    }
}

/// Fills `path`, drawn through `transform`, which `context` has already.
fn fill_path<C: Context>(
    context: &mut C,
    transform: Affine,
    fill: Fill<'_>,
    path: &BezPath,
) {
    match fill {
        Fill::Solid(color) => {
            context.set_paint(color.into());
            context.fill_path(path);
        }
        Fill::Gradient {
            gradient,
            transform: to_shape,
        } => with_gradient(context, gradient, to_shape, |context| {
            context.fill_path(path);
        }),
        Fill::Gradients(gradients) => {
            fill_path_with_each(context, transform, gradients, path);
        }
    }
}

/// Fills `path` with `gradients`, the first on top. Several are blended in
/// a layer, which the path cuts once.
#[inline(never)]
fn fill_path_with_each<C: Context>(
    context: &mut C,
    transform: Affine,
    gradients: &[PlacedGradient],
    path: &BezPath,
) {
    if let [placed] = gradients {
        let to_shape = placed.transform;
        with_gradient(
            context,
            &placed.gradient,
            to_shape,
            |context| {
                context.fill_path(path);
            },
        );
        return;
    }
    let area = layer_area(path.control_box(), transform);
    context.push_layer(Some(path), None, None);
    fill_rect_with_each(context, gradients, &area);
    context.pop_layer();
}

/// Fills `rect` with each of `gradients`, the first last.
fn fill_rect_with_each<C: Context>(
    context: &mut C,
    gradients: &[PlacedGradient],
    rect: &Rect,
) {
    for placed in gradients.iter().rev() {
        let to_shape = placed.transform;
        with_gradient(
            context,
            &placed.gradient,
            to_shape,
            |context| {
                context.fill_rect(rect);
            },
        );
    }
}

/// Runs `draw` with `gradient` as the paint, leaving no paint transform
/// behind for later items.
#[inline]
fn with_gradient<C: Context>(
    context: &mut C,
    gradient: &Gradient,
    to_shape: Affine,
    draw: impl FnOnce(&mut C),
) {
    context.set_paint(gradient.clone().into());
    context.set_paint_transform(to_shape);
    draw(context);
    context.reset_paint_transform();
}

impl<C: Context> Sink for Canvas<C> {
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    ) {
        if shape.is_sharp() {
            // The rectangle fast path, without building a path.
            let rect = shape.rect();
            self.context.set_transform(transform);
            let context = &mut self.context;
            match paint.fill {
                None => {}
                Some(Fill::Solid(color)) => {
                    context.set_paint(color.into());
                    context.fill_rect(&rect);
                }
                Some(Fill::Gradient {
                    gradient,
                    transform: to_shape,
                }) => with_gradient(
                    context,
                    gradient,
                    to_shape,
                    |context| context.fill_rect(&rect),
                ),
                // Between pixels its edges are antialiased, so they must
                // cut the gradients as one.
                Some(Fill::Gradients([_, _, ..]))
                    if !shape.fits_pixels(transform) =>
                {
                    self.build_rect(rect);
                    self.paint_path(
                        transform,
                        Paint {
                            stroke: None,
                            ..paint
                        },
                    );
                }
                Some(Fill::Gradients(gradients)) => {
                    fill_rect_with_each(context, gradients, &rect);
                }
            }
            if let Some(stroke) = paint.stroke {
                self.set_stroke(stroke);
                self.context.stroke_rect(&rect);
            }
            return;
        }
        self.build_path(shape.path_elements(SHAPE_TOLERANCE));
        self.paint_path(transform, paint);
    }

    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        self.build_path(shape.path_elements(SHAPE_TOLERANCE));
        self.paint_path(transform, paint);
    }

    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        self.build_path(shape.path_elements(SHAPE_TOLERANCE));
        self.paint_path(
            transform,
            Paint {
                fill: None,
                stroke: Some(stroke),
            },
        );
    }

    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        self.build_path(elements.iter().copied());
        self.paint_path(transform, paint);
    }

    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        self.context.set_transform(transform);
        if let Some(fill) = paint.fill {
            fill_path(&mut self.context, transform, fill, geometry);
        }
        if let Some(stroke) = paint.stroke {
            self.set_stroke(stroke);
            self.context.stroke_path(geometry);
        }
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        if let GlyphStyle::Stroke(stroke) = run.style {
            self.context.set_stroke(stroke.clone());
        }
        self.context.set_transform(run.transform);
        // One colour and glyph transform per draw, so the run is drawn in
        // stretches of glyphs that share both.
        let mut rest = glyphs.peekable();
        loop {
            let stretch = rest.clone();
            let Some(first) = rest.next() else { break };
            let mut len = 1;
            while rest
                .next_if(|glyph| {
                    glyph.color == first.color
                        && glyph.transform == first.transform
                })
                .is_some()
            {
                len += 1;
            }
            self.context.set_paint(first.color.into());
            let mut builder = self
                .context
                .glyph_run(run.font)
                .font_size(run.font_size)
                .normalized_coords(run.normalized_coords)
                // Vello doesn't hint glyphs; matching it keeps every
                // backend's text the same shape.
                .hint(false);
            // Unlike Vello, this applies the glyph transform in the run's
            // space, after flipping the outline, so it is passed as is.
            if first.transform != GlyphTransform::IDENTITY {
                builder =
                    builder.glyph_transform(first.transform.affine());
            }
            let glyphs =
                stretch.take(len).map(|glyph| glifo::Glyph {
                    id: glyph.id,
                    x: glyph.x,
                    y: glyph.y,
                });
            // A glyph that fails to render (an unreadable outline) is
            // skipped, as Vello's GPU renderer skips it; the rest of the
            // run still draws.
            let _skipped = match run.style {
                GlyphStyle::Fill => builder.fill_glyphs(glyphs),
                GlyphStyle::Stroke(_) => {
                    builder.stroke_glyphs(glyphs)
                }
            };
        }
    }

    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        shadow: Shadow,
    ) {
        let cast = shadow.cast(shape);
        let inset = cast.inset;
        self.context.set_transform(transform);
        self.context.set_paint(cast.color.into());
        if cast.std_dev == 0.0 {
            // A hard shadow is its shape filled, clipped to its side of
            // the box: inside, the box clips the area around the hole;
            // outside, the area around the box clips the shape, unless
            // the shape doesn't reach the box.
            let cut_out = cast.cut_out();
            let clipped = inset
                || cast.shape.rect().overlaps(cast.caster.rect());
            if inset {
                self.build_path(
                    cast.caster.path_elements(SHAPE_TOLERANCE),
                );
                self.context.push_clip_path(&self.path);
                self.build_path(cut_out.elements().iter().copied());
            } else {
                if clipped {
                    self.build_path(
                        cut_out.elements().iter().copied(),
                    );
                    self.context.push_clip_path(&self.path);
                }
                self.build_path(
                    cast.shape.path_elements(SHAPE_TOLERANCE),
                );
            }
            self.context.fill_path(&self.path);
            if clipped {
                self.context.pop_clip();
            }
            return;
        }
        // The blurred rectangle can be inverted for inset shadows, so each
        // piece is one draw with no layer.
        for piece in cast.pieces() {
            self.build_path(piece.area.elements().iter().copied());
            self.context.fill_blurred_rounded_rect_in(
                &self.path,
                &piece.rect,
                piece.radius as f32,
                cast.std_dev as f32,
                inset,
            );
        }
    }

    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        // A clip rather than a clip layer: no layer to composite, and an
        // axis-aligned rectangle takes the rectangle fast path.
        self.context.set_transform(transform);
        match shape {
            ClipShape::RoundedBox(rect) if rect.is_sharp() => {
                self.context.push_clip_rect(&rect.rect());
            }
            ClipShape::RoundedBox(rect) => {
                self.build_path(rect.path_elements(SHAPE_TOLERANCE));
                self.context.push_clip_path(&self.path);
            }
            ClipShape::Path(path) => {
                self.context.push_clip_path(path)
            }
        }
    }

    fn pop_clip(&mut self) {
        self.context.pop_clip();
    }

    fn push_mask(&mut self, transform: Affine, mask: Mask) {
        if mask.is_clip() {
            self.push_clip(
                transform,
                ClipShape::RoundedBox(mask.edge()),
            );
        } else {
            // A layer of its own, so the mask fades only its content and
            // not what's under it. An inverted mask shows its content
            // everywhere outside its bounds, so its layer is unbounded.
            self.context.set_transform(transform);
            let clip = if mask.inverted {
                None
            } else {
                self.build_rect(mask.bounds());
                Some(&self.path)
            };
            self.context.push_layer(
                clip,
                None,
                Some(mask.opacity as f32),
            );
        }
        self.masks.push((transform, mask));
    }

    fn pop_mask(&mut self) {
        let Some((transform, mask)) = self.masks.pop() else {
            return;
        };
        if mask.is_clip() {
            self.context.pop_clip();
            return;
        }
        // Multiplies the content by the mask's coverage, or by what it
        // leaves when inverted.
        let compose = if mask.inverted {
            Compose::DestOut
        } else {
            Compose::DestIn
        };
        let reach = mask.layer_bounds(transform);
        self.context.set_transform(transform);
        self.build_rect(reach);
        self.context.push_layer(
            Some(&self.path),
            Some(BlendMode::new(Mix::Normal, compose)),
            None,
        );
        self.context.set_paint(Color::WHITE.into());
        match mask.soft_edge() {
            Some(soft) => {
                self.context
                    .set_transform(transform * soft.transform);
                for piece in soft.pieces(soft.covering(reach)) {
                    self.build_rect(piece.area);
                    self.context.fill_blurred_rounded_rect_in(
                        &self.path,
                        &soft.rect,
                        piece.radius as f32,
                        soft.std_dev as f32,
                        false,
                    );
                }
            }
            None => {
                self.build_path(
                    mask.edge().path_elements(SHAPE_TOLERANCE),
                );
                self.context.fill_path(&self.path);
            }
        }
        self.context.pop_layer();
        self.context.pop_layer();
    }
}
