//! Draws `scenery_render` frames on the CPU with `vello_cpu`, into RGBA
//! pixel buffers, with no GPU: a [`Renderer`] is a [`Sink`] you paint into,
//! then render.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, Rect, RoundedRect, Shape,
};
use peniko::{BlendMode, Color, Compose, Mix};
use vello_cpu::{
    Pixmap, PixmapMut, RasterizerSettings, RenderContext,
    ResetOptions, Resources, TargetInit,
};

use scenery_render::{
    ClipShape, Fill, Glyph, GlyphRun, GlyphStyle, GlyphTransform,
    Mask, Paint, Shadow, Sink, StrokePaint,
};

/// Vello's tolerance for flattening curved shapes into path segments, used
/// here too so both backends draw the same outlines.
const SHAPE_TOLERANCE: f64 = 0.1;

/// Draws frames into pixel buffers on the CPU, with no GPU at all: paint a
/// frame into it as a [`Sink`], then [`render`](Self::render) it.
///
/// Create one per output size and keep it: it reuses its buffers and its
/// glyph caches between frames.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Rect};
/// use peniko::Color;
/// use scenery_render_vello_cpu::Renderer;
/// use scenery_render::{Paint, Sink};
///
/// let mut renderer = Renderer::new(4, 4);
/// renderer.rect(
///     Affine::IDENTITY,
///     Rect::new(0.0, 0.0, 2.0, 4.0).to_rounded_rect(0.0),
///     Paint {
///         fill: Some(Color::WHITE.into()),
///         stroke: None,
///     },
/// );
/// let mut pixels = vec![0; 4 * 4 * 4];
/// renderer.render(Color::BLACK, &mut pixels);
/// assert_eq!(pixels[..4], [255, 255, 255, 255]); // inside the rectangle
/// assert_eq!(pixels[12..16], [0, 0, 0, 255]); // outside it
/// ```
#[derive(Debug)]
pub struct Renderer {
    context: RenderContext,
    resources: Resources,
    /// Shapes that `vello_cpu` only takes as paths are built here, reusing
    /// its allocation frame after frame.
    path: BezPath,
    /// The masks pushed and not yet popped, innermost last: a mask is
    /// drawn after its content, when it's popped.
    masks: Vec<(Affine, Mask)>,
}

impl Renderer {
    /// A renderer for frames `width` × `height` pixels.
    #[must_use]
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            context: RenderContext::new(width, height),
            resources: Resources::new(),
            path: BezPath::new(),
            masks: Vec::new(),
        }
    }

    /// The frame's width in pixels.
    #[must_use]
    pub fn width(&self) -> u16 {
        self.context.width()
    }

    /// The frame's height in pixels.
    #[must_use]
    pub fn height(&self) -> u16 {
        self.context.height()
    }

    /// Forgets the painted frame, to paint the next one.
    pub fn reset(&mut self) {
        self.context.reset();
        self.masks.clear();
    }

    /// Forgets the painted frame and changes the frame size.
    pub fn resize(&mut self, width: u16, height: u16) {
        // Keeps the memory grown for earlier frames, as frames of the new
        // size are likely to need as much.
        self.context.reset_with(ResetOptions {
            size: Some((width, height)),
            shrink: false,
        });
        self.masks.clear();
    }

    /// Draws the painted frame over `background` into `rgba`: premultiplied
    /// RGBA8, rows top to bottom, `width × height × 4` bytes.
    ///
    /// # Panics
    ///
    /// If `rgba` isn't exactly `width × height × 4` bytes long.
    pub fn render(&mut self, background: Color, rgba: &mut [u8]) {
        let (width, height) = (self.width(), self.height());
        let len = rgba.len();
        let target = PixmapMut::new(width, height, rgba).unwrap_or_else(|| {
            panic!(
                "a {width}×{height} frame needs {} bytes, got {len}",
                usize::from(width) * usize::from(height) * 4
            )
        });
        self.context.flush();
        self.context.render_with(
            target,
            &mut self.resources,
            RasterizerSettings {
                target_init: TargetInit::Clear(background),
                ..RasterizerSettings::default()
            },
        );
    }

    /// Like [`render`](Self::render), into a new pixmap.
    pub fn render_to_pixmap(&mut self, background: Color) -> Pixmap {
        let mut pixmap = Pixmap::new(self.width(), self.height());
        self.render(background, pixmap.data_as_u8_slice_mut());
        pixmap
    }

    /// Fills, then strokes, the path in `self.path`.
    fn paint_path(&mut self, transform: Affine, paint: Paint<'_>) {
        self.context.set_transform(transform);
        if let Some(fill) = paint.fill {
            fill_with(&mut self.context, fill, |context| {
                context.fill_path(&self.path);
            });
        }
        if let Some(stroke) = paint.stroke {
            self.set_stroke(stroke);
            self.context.stroke_path(&self.path);
        }
    }

    fn set_stroke(&mut self, stroke: StrokePaint<'_>) {
        self.context.set_paint(stroke.color);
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

/// Runs `draw` with `fill` as the paint, leaving no paint transform
/// behind for later items.
fn fill_with(
    context: &mut RenderContext,
    fill: Fill<'_>,
    draw: impl FnOnce(&mut RenderContext),
) {
    match fill {
        Fill::Solid(color) => {
            context.set_paint(color);
            draw(context);
        }
        Fill::Gradient {
            gradient,
            transform: to_shape,
        } => {
            context.set_paint(gradient.clone());
            context.set_paint_transform(to_shape);
            draw(context);
            context.reset_paint_transform();
        }
    }
}

impl Sink for Renderer {
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedRect,
        paint: Paint<'_>,
    ) {
        if shape.radii().as_single_radius() == Some(0.0) {
            // `vello_cpu`'s rectangle fast path, without building a path.
            let rect = shape.rect();
            self.context.set_transform(transform);
            if let Some(fill) = paint.fill {
                fill_with(&mut self.context, fill, |context| {
                    context.fill_rect(&rect);
                });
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
            fill_with(&mut self.context, fill, |context| {
                context.fill_path(geometry);
            });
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
            self.context.set_paint(first.color);
            let mut builder = self
                .context
                .glyph_run(&mut self.resources, run.font)
                .font_size(run.font_size)
                .normalized_coords(run.normalized_coords)
                // Vello doesn't hint glyphs; matching it keeps both
                // backends' text the same shape.
                .hint(false);
            // Unlike Vello, this applies the glyph transform in the run's
            // space, after flipping the outline, so it is passed as is.
            if first.transform != GlyphTransform::IDENTITY {
                builder =
                    builder.glyph_transform(first.transform.affine());
            }
            let glyphs =
                stretch.take(len).map(|glyph| vello_cpu::Glyph {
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
        shape: RoundedRect,
        shadow: Shadow,
    ) {
        let cast = shadow.cast(shape);
        let inset = cast.inset;
        self.context.set_transform(transform);
        self.context.set_paint(cast.color);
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
        // `vello_cpu` inverts its blurred rectangle for inset shadows, so
        // each piece is one draw with no layer.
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
        // axis-aligned rectangle takes `vello_cpu`'s fast path.
        self.context.set_transform(transform);
        match shape {
            ClipShape::RoundedRect(rect)
                if rect.radii().as_single_radius() == Some(0.0) =>
            {
                self.context.push_clip_rect(&rect.rect());
            }
            ClipShape::RoundedRect(rect) => {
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
                ClipShape::RoundedRect(mask.edge()),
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
                None,
                None,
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
            None,
            None,
        );
        self.context.set_paint(Color::WHITE);
        match mask.soft_edge() {
            Some(soft) => {
                self.context
                    .set_transform(transform * soft.transform);
                self.build_rect(soft.covering(reach));
                self.context.fill_blurred_rounded_rect_in(
                    &self.path,
                    &soft.rect,
                    soft.radius as f32,
                    soft.std_dev as f32,
                    false,
                );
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

#[cfg(test)]
mod tests {
    use peniko::{Blob, FontData};

    use super::*;
    use scenery_render::Feather;
    use scenery_render::test_util::{Glyphs, frame};

    const BACKGROUND: [u8; 4] = [10, 20, 30, 255];

    fn pixel(pixels: &[u8], width: u16, x: u16, y: u16) -> [u8; 4] {
        let at = (usize::from(y) * usize::from(width)
            + usize::from(x))
            * 4;
        pixels[at..at + 4].try_into().expect("four bytes")
    }

    #[test]
    fn draws_the_test_frame_over_the_background() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut renderer = Renderer::new(64, 48);
        frame(&mut renderer, &font, Glyphs::Without);
        let mut pixels = vec![0; 64 * 48 * 4];
        let [r, g, b, _] = BACKGROUND;
        renderer.render(Color::from_rgb8(r, g, b), &mut pixels);

        // The rotated rectangle and circle are centred at (40, 30).
        assert_ne!(pixel(&pixels, 64, 40, 30), BACKGROUND);
        // Nothing is drawn in the bottom-left corner.
        assert_eq!(pixel(&pixels, 64, 1, 46), BACKGROUND);
        assert!(
            pixels.chunks(4).all(|p| p[3] == 255),
            "the frame is opaque"
        );
    }

    /// A gradient's point `p` is drawn at `transform * to_shape * p`.
    #[test]
    fn a_gradient_maps_through_its_transform_then_the_shapes() {
        let mut renderer = Renderer::new(64, 64);
        let fade =
            peniko::Gradient::new_linear((0.0, 0.0), (0.0, 1.0))
                .with_stops([Color::BLACK, Color::WHITE]);
        renderer.rect(
            Affine::translate((10.0, 10.0)),
            RoundedRect::new(0.0, 0.0, 40.0, 40.0, 0.0),
            Paint {
                fill: Some(Fill::Gradient {
                    gradient: &fade,
                    transform: Affine::scale(40.0),
                }),
                stroke: None,
            },
        );
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let red = |y| pixel(pixmap.data_as_u8_slice(), 64, 30, y)[0];
        // Black at the top edge (y = 10), white at the bottom (y = 50),
        // halfway between at the middle.
        assert!(red(11) < 16, "top: {}", red(11));
        assert!(red(49) > 239, "bottom: {}", red(49));
        assert!((100..156).contains(&red(30)), "middle: {}", red(30));
    }

    #[test]
    fn a_clip_bounds_the_items_until_it_is_popped() {
        let mut renderer = Renderer::new(64, 64);
        let white = Paint {
            fill: Some(Color::WHITE.into()),
            stroke: None,
        };
        let square = RoundedRect::new(0.0, 0.0, 40.0, 40.0, 0.0);
        // The clip's own transform places it: its left half of the
        // square, 20 wide.
        renderer.push_clip(
            Affine::translate((10.0, 0.0)),
            kurbo::Rect::new(-10.0, 0.0, 10.0, 40.0).into(),
        );
        renderer.rect(Affine::IDENTITY, square, white);
        renderer.pop_clip();
        renderer.rect(Affine::translate((0.0, 50.0)), square, white);
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let red =
            |x, y| pixel(pixmap.data_as_u8_slice(), 64, x, y)[0];
        assert_eq!((red(10, 20), red(30, 20)), (255, 0), "clipped");
        assert_eq!(
            (red(10, 55), red(30, 55)),
            (255, 255),
            "after the pop"
        );
    }

    #[test]
    fn a_clip_can_have_round_corners_or_any_shape() {
        let mut renderer = Renderer::new(64, 64);
        let white = Paint {
            fill: Some(Color::WHITE.into()),
            stroke: None,
        };
        let square = RoundedRect::new(0.0, 0.0, 64.0, 64.0, 0.0);
        renderer.push_clip(
            Affine::IDENTITY,
            RoundedRect::new(0.0, 0.0, 30.0, 30.0, 12.0).into(),
        );
        renderer.rect(Affine::IDENTITY, square, white);
        renderer.pop_clip();
        let triangle = Arc::new(BezPath::from_vec(vec![
            PathEl::MoveTo((34.0, 34.0).into()),
            PathEl::LineTo((64.0, 34.0).into()),
            PathEl::LineTo((34.0, 64.0).into()),
            PathEl::ClosePath,
        ]));
        renderer
            .push_clip(Affine::IDENTITY, ClipShape::Path(&triangle));
        renderer.rect(Affine::IDENTITY, square, white);
        renderer.pop_clip();
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let red =
            |x, y| pixel(pixmap.data_as_u8_slice(), 64, x, y)[0];
        assert_eq!(red(15, 15), 255, "inside the rounded clip");
        assert_eq!(red(1, 1), 0, "cut off by its corner");
        assert_eq!(
            (red(38, 38), red(60, 60)),
            (255, 0),
            "the triangle"
        );
    }

    /// A renderer `width` × 40 with a white rectangle over all of it,
    /// faded by `mask` pushed through `transform`, drawn over black.
    fn masked(width: u16, transform: Affine, mask: Mask) -> Vec<u8> {
        let mut renderer = Renderer::new(width, 40);
        renderer.push_mask(transform, mask);
        renderer.rect(
            Affine::IDENTITY,
            RoundedRect::new(0.0, 0.0, f64::from(width), 40.0, 0.0),
            Paint {
                fill: Some(Color::WHITE.into()),
                stroke: None,
            },
        );
        renderer.pop_mask();
        renderer
            .render_to_pixmap(Color::BLACK)
            .data_as_u8_slice()
            .to_vec()
    }

    #[test]
    fn a_feathered_edge_fades_across_its_width_centred_on_the_edge() {
        let pixels = masked(
            100,
            Affine::IDENTITY,
            Mask::rect(kurbo::Rect::new(30.0, 0.0, 70.0, 40.0))
                .feather(20.0),
        );
        let red = |x| pixel(&pixels, 100, x, 20)[0];
        // Half shown on the edge at x = 30 (between the pixels either side
        // of it), gone half the feather out, whole half the feather in,
        // rising all the way.
        let edge = (u16::from(red(29)) + u16::from(red(30))) / 2;
        assert!((120..136).contains(&edge), "edge: {edge}");
        assert!(red(19) < 3, "outside: {}", red(19));
        assert!(red(40) > 252, "inside: {}", red(40));
        let ramp: Vec<u8> = (18..42).map(red).collect();
        assert!(ramp.windows(2).all(|w| w[0] <= w[1]), "{ramp:?}");
        // The right edge mirrors the left.
        assert!(red(29).abs_diff(red(70)) < 3);
    }

    #[test]
    fn an_unfeathered_mask_has_a_hard_edge() {
        // Faded, so it's drawn by layers rather than as a clip.
        let pixels = masked(
            100,
            Affine::IDENTITY,
            Mask::rect(kurbo::Rect::new(30.0, 0.0, 70.0, 40.0))
                .expansion(5.0)
                .opacity(0.5),
        );
        let red = |x| pixel(&pixels, 100, x, 20)[0];
        assert_eq!((red(24), red(25)), (0, 128), "the expanded edge");
        assert_eq!((red(74), red(75)), (128, 0));
    }

    #[test]
    fn an_inverted_mask_shows_what_is_outside_it() {
        let pixels = masked(
            100,
            Affine::IDENTITY,
            Mask::rect(kurbo::Rect::new(30.0, 0.0, 70.0, 40.0))
                .feather(20.0)
                .inverted(),
        );
        let red = |x| pixel(&pixels, 100, x, 20)[0];
        assert!(red(10) > 252, "outside: {}", red(10));
        assert!(red(50) < 3, "inside: {}", red(50));
        let edge = (u16::from(red(29)) + u16::from(red(30))) / 2;
        assert!((120..136).contains(&edge), "edge: {edge}");
    }

    #[test]
    fn a_feather_along_one_axis_leaves_the_other_hard() {
        // Soft left and right, hard top and bottom, through a transform.
        let pixels = masked(
            100,
            Affine::translate((50.0, 20.0)),
            Mask::rect(kurbo::Rect::new(-20.0, -10.0, 20.0, 10.0))
                .feather(Feather::xy(20.0, 0.0)),
        );
        let red = |x, y| pixel(&pixels, 100, x, y)[0];
        assert_eq!((red(50, 9), red(50, 10)), (0, 255), "top");
        assert_eq!((red(50, 29), red(50, 30)), (255, 0), "bottom");
        let left =
            (u16::from(red(29, 20)) + u16::from(red(30, 20))) / 2;
        assert!((120..136).contains(&left), "left: {left}");
        // The soft edge's fade holds right up to the hard edge.
        assert!(red(29, 10).abs_diff(red(29, 20)) < 3);
    }

    #[test]
    fn masks_fade_only_their_content_and_nest_with_clips() {
        let mut renderer = Renderer::new(100, 40);
        let fill = |color: Color| Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        let all = RoundedRect::new(0.0, 0.0, 100.0, 40.0, 0.0);
        renderer.rect(
            Affine::IDENTITY,
            all,
            fill(Color::from_rgb8(0, 0, 255)),
        );
        renderer.push_clip(
            Affine::IDENTITY,
            kurbo::Rect::new(0.0, 0.0, 100.0, 20.0).into(),
        );
        renderer.push_mask(
            Affine::IDENTITY,
            Mask::rect(kurbo::Rect::new(30.0, 0.0, 70.0, 40.0))
                .opacity(0.5),
        );
        renderer.rect(
            Affine::IDENTITY,
            all,
            fill(Color::from_rgb8(255, 0, 0)),
        );
        renderer.pop_mask();
        renderer.pop_clip();
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let at = |x, y| pixel(pixmap.data_as_u8_slice(), 100, x, y);
        // Outside the mask, what's under it still shows.
        assert_eq!(at(10, 10), [0, 0, 255, 255]);
        // Inside it and the clip, half the red over the blue.
        assert_eq!(at(50, 10), [128, 0, 127, 255]);
        // Inside the mask but outside the clip, only the blue.
        assert_eq!(at(50, 30), [0, 0, 255, 255]);
    }

    #[test]
    fn a_reset_renderer_draws_only_the_background() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut renderer = Renderer::new(64, 48);
        frame(&mut renderer, &font, Glyphs::Without);
        renderer.reset();
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        assert!(
            pixmap
                .data_as_u8_slice()
                .chunks(4)
                .all(|p| p == [0, 0, 0, 255])
        );
    }

    /// The centre of the ink in `pixels`, by coverage over `BACKGROUND`.
    fn ink_centre(pixels: &[u8], width: u16) -> (f64, f64) {
        let (mut sum, mut x, mut y) = (0.0, 0.0, 0.0);
        for (index, px) in pixels.chunks(4).enumerate() {
            let ink = f64::from(px[0].abs_diff(BACKGROUND[0]));
            sum += ink;
            x += ink * ((index % usize::from(width)) as f64 + 0.5);
            y += ink * ((index / usize::from(width)) as f64 + 0.5);
        }
        assert!(sum > 0.0, "nothing was drawn");
        (x / sum, y / sum)
    }

    /// A glyph's transform turns it about its origin in the run's space
    /// (y down), as `GlyphTransform` documents.
    #[test]
    fn a_glyph_turns_about_its_origin() {
        let font = FontData::new(
            Blob::new(Arc::new(
                include_bytes!(
                    "../../scenery_text/fonts/FiraSans-Regular.ttf"
                )
                .to_vec(),
            )),
            0,
        );
        let origin = (40.0, 40.0);
        let centre = |transform: Affine| {
            let mut renderer = Renderer::new(80, 80);
            renderer.glyphs(
                GlyphRun {
                    transform: Affine::translate(origin),
                    font: &font,
                    font_size: 30.0,
                    normalized_coords: &[],
                    style: GlyphStyle::Fill,
                },
                [Glyph {
                    transform: GlyphTransform::from_affine(transform),
                    ..Glyph::new(36, 0.0, 0.0, Color::WHITE)
                }]
                .into_iter(),
            );
            let pixmap = renderer
                .render_to_pixmap(Color::from_rgba8(10, 20, 30, 255));
            let (x, y) = ink_centre(pixmap.data_as_u8_slice(), 80);
            (x - origin.0, y - origin.1)
        };
        let (x, y) = centre(Affine::IDENTITY);
        let (tx, ty) =
            centre(Affine::rotate(std::f64::consts::FRAC_PI_2));
        assert!(y < -3.0, "an upright glyph sits above its baseline");
        assert!(
            (tx + y).abs() < 1.0 && (ty - x).abs() < 1.0,
            "({x}, {y}) turned to ({tx}, {ty})"
        );
    }
}
