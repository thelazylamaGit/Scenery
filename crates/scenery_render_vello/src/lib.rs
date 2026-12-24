//! Records `scenery_render` frames into a `vello::Scene`: a [`Recorder`]
//! is a [`Sink`] that writes each item as it arrives.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{Affine, BezPath, Circle, Line, PathEl, Rect, Shape};
use peniko::{
    BlendMode, BrushRef, Color, Compose, Fill as FillRule, Mix,
    StyleRef,
};

use scenery_render::{
    ClipShape, Fill, Glyph, GlyphRun, GlyphStyle, GlyphTransform,
    Mask, Paint, PlacedGradient, RoundedBox, Shadow, Sink,
    StrokePaint, layer_area,
};

/// A [`Sink`] that records each item into a `vello::Scene` as it arrives,
/// after what the scene already holds.
///
/// Vello flattens curves and dashes with tolerances that depend on the
/// shape's type, so each item is passed on as the kurbo shape it arrived
/// as, never converted to another.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Circle, Point};
/// use peniko::Color;
/// use scenery_render::{Paint, Sink};
/// use scenery_render_vello::Recorder;
///
/// let mut scene = vello::Scene::new();
/// Recorder::new(&mut scene).circle(
///     Affine::translate((50.0, 50.0)),
///     Circle::new(Point::ZERO, 10.0),
///     Paint {
///         fill: Some(Color::WHITE.into()),
///         stroke: None,
///     },
/// );
/// assert_eq!(scene.encoding().n_paths, 1);
/// ```
pub struct Recorder<'scene> {
    scene: &'scene mut vello::Scene,
    /// The masks pushed and not yet popped, innermost last: a mask is
    /// drawn after its content, when it's popped.
    masks: Vec<(Affine, Mask)>,
}

impl<'scene> Recorder<'scene> {
    /// A recorder appending to `scene`.
    pub fn new(scene: &'scene mut vello::Scene) -> Self {
        Self {
            scene,
            masks: Vec::new(),
        }
    }

    /// Fills, then strokes, `shape`.
    fn paint(
        &mut self,
        transform: Affine,
        paint: Paint<'_>,
        shape: &impl Shape,
    ) {
        if let Some(fill) = paint.fill {
            self.fill(transform, fill, shape);
        }
        if let Some(stroke) = paint.stroke {
            self.scene.stroke(
                stroke.style,
                transform,
                stroke.color,
                None,
                shape,
            );
        }
    }
}

impl Recorder<'_> {
    fn fill(
        &mut self,
        transform: Affine,
        fill: Fill<'_>,
        shape: &impl Shape,
    ) {
        let (brush, brush_transform) = match fill {
            Fill::Solid(color) => (BrushRef::Solid(color), None),
            Fill::Gradient {
                gradient,
                transform: to_shape,
            } => (BrushRef::Gradient(gradient), Some(to_shape)),
            Fill::Gradients(gradients) => {
                let fits_pixels = shape.as_rect().is_some_and(|r| {
                    RoundedBox::sharp(r).fits_pixels(transform)
                });
                if gradients.len() < 2 || fits_pixels {
                    self.fill_each(transform, gradients, shape);
                    return;
                }
                // Blended in a layer that the shape cuts once.
                self.scene.push_layer(
                    FillRule::NonZero,
                    Mix::Normal,
                    1.0,
                    transform,
                    shape,
                );
                let area =
                    layer_area(shape.bounding_box(), transform);
                self.fill_each(transform, gradients, &area);
                self.scene.pop_layer();
                return;
            }
        };
        self.scene.fill(
            FillRule::NonZero,
            transform,
            brush,
            brush_transform,
            shape,
        );
    }

    /// Fills `shape` with each of `gradients`, the first last.
    fn fill_each(
        &mut self,
        transform: Affine,
        gradients: &[PlacedGradient],
        shape: &impl Shape,
    ) {
        for placed in gradients.iter().rev() {
            self.scene.fill(
                FillRule::NonZero,
                transform,
                &placed.gradient,
                Some(placed.transform),
                shape,
            );
        }
    }
}

impl std::fmt::Debug for Recorder<'_> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("Recorder").finish_non_exhaustive()
    }
}

impl Sink for Recorder<'_> {
    #[inline]
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &shape);
    }

    #[inline]
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &shape);
    }

    #[inline]
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        self.scene.stroke(
            stroke.style,
            transform,
            stroke.color,
            None,
            &shape,
        );
    }

    #[inline]
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &elements);
    }

    #[inline]
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        self.paint(transform, paint, &**geometry);
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let style: StyleRef<'_> = match run.style {
            GlyphStyle::Fill => FillRule::NonZero.into(),
            GlyphStyle::Stroke(stroke) => stroke.into(),
        };
        // Vello takes one colour and glyph transform per draw, so the run
        // is drawn in stretches of glyphs that share both.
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
            self.scene
                .draw_glyphs(run.font)
                .font_size(run.font_size)
                .normalized_coords(run.normalized_coords)
                .transform(run.transform)
                .glyph_transform(glyph_transform(first.transform))
                .brush(first.color)
                .draw(
                    style,
                    stretch.take(len).map(|glyph| vello::Glyph {
                        id: glyph.id,
                        x: glyph.x,
                        y: glyph.y,
                    }),
                );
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
        let scene = &mut *self.scene;
        if cast.std_dev == 0.0 {
            // A hard shadow is its shape filled, cut to its side of the
            // box. An outer one that doesn't reach the box needs no cut.
            let cut_out = cast.cut_out();
            let cut_out = cut_out.elements();
            if inset {
                scene.push_clip_layer(
                    FillRule::NonZero,
                    transform,
                    &cast.caster,
                );
                scene.fill(
                    FillRule::NonZero,
                    transform,
                    cast.color,
                    None,
                    &cut_out,
                );
                scene.pop_layer();
            } else if cast.shape.rect().overlaps(cast.caster.rect()) {
                scene.push_clip_layer(
                    FillRule::NonZero,
                    transform,
                    &cut_out,
                );
                scene.fill(
                    FillRule::NonZero,
                    transform,
                    cast.color,
                    None,
                    &cast.shape,
                );
                scene.pop_layer();
            } else {
                scene.fill(
                    FillRule::NonZero,
                    transform,
                    cast.color,
                    None,
                    &cast.shape,
                );
            }
            return;
        }
        if inset {
            // Vello's blurred rectangle can't be inverted, so the hole's
            // blur is erased from the colour: a `DestOut` layer within a
            // layer of the box's shape. That one must isolate the colour,
            // as a clip layer doesn't, or the hole would erase what's
            // under the shadow too.
            let bounds = cast.caster.rect();
            scene.push_layer(
                FillRule::NonZero,
                Mix::Normal,
                1.0,
                transform,
                &cast.caster,
            );
            scene.fill(
                FillRule::NonZero,
                transform,
                cast.color,
                None,
                &bounds,
            );
            scene.push_layer(
                FillRule::NonZero,
                BlendMode::new(Mix::Normal, Compose::DestOut),
                1.0,
                transform,
                &bounds,
            );
        }
        let color = if inset { Color::BLACK } else { cast.color };
        for piece in cast.pieces() {
            scene.draw_blurred_rounded_rect_in(
                &piece.area.elements(),
                transform,
                piece.rect,
                color,
                piece.radius,
                cast.std_dev,
            );
        }
        if inset {
            scene.pop_layer();
            scene.pop_layer();
        }
    }

    #[inline]
    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        match shape {
            // A plain rectangle as itself, for Vello's rectangle handling.
            ClipShape::RoundedBox(rect) if rect.is_sharp() => {
                self.scene.push_clip_layer(
                    FillRule::NonZero,
                    transform,
                    &rect.rect(),
                );
            }
            ClipShape::RoundedBox(rect) => self
                .scene
                .push_clip_layer(FillRule::NonZero, transform, &rect),
            ClipShape::Path(path) => self.scene.push_clip_layer(
                FillRule::NonZero,
                transform,
                path.as_ref(),
            ),
        }
    }

    #[inline]
    fn pop_clip(&mut self) {
        self.scene.pop_layer();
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
            let (clip, clip_transform) = if mask.inverted {
                (EVERYWHERE, Affine::IDENTITY)
            } else {
                (mask.bounds(), transform)
            };
            self.scene.push_layer(
                FillRule::NonZero,
                Mix::Normal,
                mask.opacity as f32,
                clip_transform,
                &clip,
            );
        }
        self.masks.push((transform, mask));
    }

    fn pop_mask(&mut self) {
        let Some((transform, mask)) = self.masks.pop() else {
            return;
        };
        if !mask.is_clip() {
            // Multiplies the content by the mask's coverage, or by what it
            // leaves when inverted.
            let compose = if mask.inverted {
                Compose::DestOut
            } else {
                Compose::DestIn
            };
            let reach = mask.layer_bounds(transform);
            self.scene.push_layer(
                FillRule::NonZero,
                BlendMode::new(Mix::Normal, compose),
                1.0,
                transform,
                &reach,
            );
            match mask.soft_edge() {
                Some(soft) => {
                    for piece in soft.pieces(soft.covering(reach)) {
                        self.scene.draw_blurred_rounded_rect_in(
                            &piece.area,
                            transform * soft.transform,
                            soft.rect,
                            Color::WHITE,
                            piece.radius,
                            soft.std_dev,
                        );
                    }
                }
                None => self.scene.fill(
                    FillRule::NonZero,
                    transform,
                    Color::WHITE,
                    None,
                    &mask.edge(),
                ),
            }
            self.scene.pop_layer();
        }
        self.scene.pop_layer();
    }
}

/// A rectangle past any target, for a layer that bounds nothing.
const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 1e9, 1e9);

/// `transform` as Vello applies it: to the outline in the font's own
/// space, y up, before flipping it into the run's.
fn glyph_transform(transform: GlyphTransform) -> Option<Affine> {
    (transform != GlyphTransform::IDENTITY).then(|| {
        let flip = Affine::FLIP_Y;
        flip * transform.affine() * flip
    })
}

#[cfg(test)]
mod tests {
    use peniko::{Blob, FontData};

    use super::*;
    use scenery_render::DisplayList;
    use scenery_render::GlyphMethod;
    use scenery_render::test_util::{Glyphs, frame};

    /// Recording a frame into a list and replaying it into Vello encodes
    /// exactly what recording it straight into Vello does. Glyph runs are
    /// left out: Vello parses their font while encoding, and the list's
    /// replay of them is checked without Vello in `display_list`.
    #[test]
    fn replaying_a_list_encodes_what_recording_directly_does() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut direct = vello::Scene::new();
        frame(
            &mut Recorder::new(&mut direct),
            &font,
            Glyphs::Without,
        );

        let mut list = DisplayList::new();
        frame(&mut list, &font, Glyphs::Without);
        let mut replayed = vello::Scene::new();
        list.replay(&mut Recorder::new(&mut replayed));

        let (a, b) = (direct.encoding(), replayed.encoding());
        assert!(a.n_paths > 0);
        // Vello's tag types implement no `Debug`.
        assert!(a.path_tags == b.path_tags, "path tags differ");
        assert_eq!(a.path_data, b.path_data);
        assert!(a.draw_tags == b.draw_tags, "draw tags differ");
        assert_eq!(a.draw_data, b.draw_data);
        assert_eq!(a.transforms, b.transforms);
        assert_eq!(a.styles, b.styles);
    }

    /// A run is drawn in one Vello glyph run per stretch of glyphs that
    /// share a colour and transform, and the transform is flipped into
    /// the font's space.
    #[test]
    fn runs_split_where_colour_or_transform_changes() {
        let font = FontData::new(
            Blob::new(Arc::new(
                include_bytes!(
                    "../../scenery_text/fonts/FiraSans-Regular.ttf"
                )
                .to_vec(),
            )),
            0,
        );
        let orange = peniko::Color::from_rgb8(255, 134, 47);
        let white = peniko::Color::WHITE;
        let turned = Glyph {
            transform: GlyphTransform::from_affine(Affine::rotate(
                0.5,
            )),
            ..Glyph::new(36, 30.0, 0.0, white)
        };
        let glyphs = [
            Glyph::new(36, 0.0, 0.0, white),
            Glyph::new(37, 10.0, 0.0, white),
            Glyph::new(38, 20.0, 0.0, orange),
            turned,
            turned,
        ];
        let mut scene = vello::Scene::new();
        Recorder::new(&mut scene).glyphs(
            GlyphRun {
                transform: Affine::IDENTITY,
                font: &font,
                font_size: 16.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method: GlyphMethod::Vector,
            },
            glyphs.into_iter(),
        );
        let runs = &scene.encoding().resources.glyph_runs;
        let lengths: Vec<_> =
            runs.iter().map(|run| run.glyphs.len()).collect();
        assert_eq!(lengths, [2, 1, 2]);
        let expected =
            Affine::FLIP_Y * Affine::rotate(0.5) * Affine::FLIP_Y;
        let actual = runs[2]
            .glyph_transform
            .expect("the turned glyphs have a transform")
            .to_kurbo();
        for (a, e) in
            actual.as_coeffs().iter().zip(expected.as_coeffs())
        {
            assert!(
                (a - e).abs() < 1e-6,
                "{actual:?} != {expected:?}"
            );
        }
        assert!(runs[0].glyph_transform.is_none());
    }
}
