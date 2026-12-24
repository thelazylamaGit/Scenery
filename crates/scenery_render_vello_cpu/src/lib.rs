//! Draws `scenery_render` frames on the CPU with `vello_cpu`, into RGBA
//! pixel buffers, with no GPU: a [`Renderer`] is a [`Sink`] you paint into,
//! then render.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{Affine, BezPath, Circle, Line, PathEl, Rect, Stroke};
use peniko::{BlendMode, Color, FontData};
use vello_cpu::{
    CpuGlyphRunBackend, GlyphRunBuilder, PaintType, Pixmap,
    PixmapMut, RasterizerSettings, RenderContext, ResetOptions,
    Resources, TargetInit,
};

use scenery_render::{
    ClipShape, Glyph, GlyphRun, Mask, Paint, RoundedBox, Shadow,
    Sink, StrokePaint,
};
use scenery_render_vello_common::{Canvas, Context};

/// Draws frames into pixel buffers on the CPU, with no GPU at all: paint a
/// frame into it as a [`Sink`], then [`render`](Self::render) it.
///
/// Create one per output size and keep it: it reuses its buffers and its
/// glyph caches between frames. With the `multithreading` feature it
/// rasterises on worker threads.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Rect};
/// use peniko::Color;
/// use scenery_render_vello_cpu::Renderer;
/// use scenery_render::{Paint, RoundedBox, Sink};
///
/// let mut renderer = Renderer::new(4, 4);
/// renderer.rect(
///     Affine::IDENTITY,
///     RoundedBox::new(Rect::new(0.0, 0.0, 2.0, 4.0), 0.0),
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
    canvas: Canvas<Cpu>,
}

/// A rectangle of whole pixels in a frame, from its top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    /// Its left edge, in pixels from the frame's.
    pub x: u16,
    /// Its top edge, in pixels from the frame's.
    pub y: u16,
    /// Its width in pixels.
    pub width: u16,
    /// Its height in pixels.
    pub height: u16,
}

/// `vello_cpu`'s render context and the glyph caches its glyph runs use.
#[derive(Debug)]
struct Cpu {
    context: RenderContext,
    resources: Resources,
}

impl Renderer {
    /// A renderer for frames `width` × `height` pixels.
    #[must_use]
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            canvas: Canvas::new(Cpu {
                context: RenderContext::new(width, height),
                resources: Resources::new(),
            }),
        }
    }

    /// The frame's width in pixels.
    #[must_use]
    pub fn width(&self) -> u16 {
        self.canvas.context().context.width()
    }

    /// The frame's height in pixels.
    #[must_use]
    pub fn height(&self) -> u16 {
        self.canvas.context().context.height()
    }

    /// Forgets the painted frame, to paint the next one.
    pub fn reset(&mut self) {
        self.canvas.reset(|cpu| cpu.context.reset());
    }

    /// Forgets the painted frame and changes the frame size.
    pub fn resize(&mut self, width: u16, height: u16) {
        // Keeps the memory grown for earlier frames, as frames of the new
        // size are likely to need as much.
        self.canvas.reset(|cpu| {
            cpu.context.reset_with(ResetOptions {
                size: Some((width, height)),
                shrink: false,
            });
        });
    }

    /// Draws the painted frame over `background` into `rgba`: premultiplied
    /// RGBA8, rows top to bottom, `width × height × 4` bytes.
    ///
    /// # Panics
    ///
    /// If `rgba` isn't exactly `width × height × 4` bytes long.
    pub fn render(&mut self, background: Color, rgba: &mut [u8]) {
        let whole = Area {
            x: 0,
            y: 0,
            width: self.width(),
            height: self.height(),
        };
        self.render_area(background, whole, rgba);
    }

    /// Draws only `area` of the painted frame over `background` into
    /// `rgba`, as [`render`](Self::render) does the whole frame: the
    /// pixels are the same as that part of a whole frame. `rgba` holds
    /// the area alone, `area.width × area.height × 4` bytes. A part of
    /// `area` outside the frame is left as `background`.
    ///
    /// Each call goes over the frame's drawing again, so several small
    /// areas cost about as much as one each.
    ///
    /// # Panics
    ///
    /// If `rgba` isn't exactly `area.width × area.height × 4` bytes long.
    pub fn render_area(
        &mut self,
        background: Color,
        area: Area,
        rgba: &mut [u8],
    ) {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let len = rgba.len();
        let target = PixmapMut::new(width, height, rgba).unwrap_or_else(|| {
            panic!(
                "a {width}×{height} area needs {} bytes, got {len}",
                usize::from(width) * usize::from(height) * 4
            )
        });
        let Cpu { context, resources } = self.canvas.context_mut();
        // Needed once a frame with worker threads, and then does nothing.
        context.flush();
        context.render_with(
            target,
            resources,
            RasterizerSettings {
                target_init: TargetInit::Clear(background),
                offset: (-i32::from(x), -i32::from(y)),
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
}

impl Context for Cpu {
    type GlyphBackend<'a> = CpuGlyphRunBackend<'a>;

    fn set_transform(&mut self, transform: Affine) {
        self.context.set_transform(transform);
    }

    fn set_paint(&mut self, paint: PaintType) {
        self.context.set_paint(paint);
    }

    fn set_paint_transform(&mut self, transform: Affine) {
        self.context.set_paint_transform(transform);
    }

    fn reset_paint_transform(&mut self) {
        self.context.reset_paint_transform();
    }

    fn set_stroke(&mut self, stroke: Stroke) {
        self.context.set_stroke(stroke);
    }

    fn fill_path(&mut self, path: &BezPath) {
        self.context.fill_path(path);
    }

    fn stroke_path(&mut self, path: &BezPath) {
        self.context.stroke_path(path);
    }

    fn fill_rect(&mut self, rect: &Rect) {
        self.context.fill_rect(rect);
    }

    fn stroke_rect(&mut self, rect: &Rect) {
        self.context.stroke_rect(rect);
    }

    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        rect: &Rect,
        radius: f32,
        std_dev: f32,
        invert: bool,
    ) {
        self.context.fill_blurred_rounded_rect_in(
            path, rect, radius, std_dev, invert,
        );
    }

    fn push_clip_path(&mut self, path: &BezPath) {
        self.context.push_clip_path(path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.context.push_clip_rect(rect);
    }

    fn pop_clip(&mut self) {
        self.context.pop_clip();
    }

    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
    ) {
        self.context.push_layer(clip, blend, opacity, None, None);
    }

    fn pop_layer(&mut self) {
        self.context.pop_layer();
    }

    fn glyph_run<'a>(
        &'a mut self,
        font: &FontData,
    ) -> GlyphRunBuilder<'a> {
        self.context.glyph_run(&mut self.resources, font)
    }
}

/// Paints into the canvas, which draws with `vello_cpu`.
impl Sink for Renderer {
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    ) {
        self.canvas.rect(transform, shape, paint);
    }

    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    ) {
        self.canvas.circle(transform, shape, paint);
    }

    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    ) {
        self.canvas.segment(transform, shape, stroke);
    }

    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    ) {
        self.canvas.outline(transform, elements, paint);
    }

    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    ) {
        self.canvas.path(transform, geometry, paint);
    }

    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        self.canvas.glyphs(run, glyphs);
    }

    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        shadow: Shadow,
    ) {
        self.canvas.box_shadow(transform, shape, shadow);
    }

    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>) {
        self.canvas.push_clip(transform, shape);
    }

    fn pop_clip(&mut self) {
        self.canvas.pop_clip();
    }

    fn push_mask(&mut self, transform: Affine, mask: Mask) {
        self.canvas.push_mask(transform, mask);
    }

    fn pop_mask(&mut self) {
        self.canvas.pop_mask();
    }
}

#[cfg(test)]
mod tests {
    use peniko::{Blob, FontData};

    use super::*;
    use scenery_render::GlyphMethod;
    use scenery_render::test_util::{
        Glyphs, frame, stacked_gradients, stacked_in_a_round_mask,
    };
    use scenery_render::{
        Feather, Fill, GlyphStyle, GlyphTransform, PlacedGradient,
    };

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
            RoundedBox::new(Rect::new(0.0, 0.0, 40.0, 40.0), 0.0),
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

    /// The first is on top, and what is under it shows as far as it lets
    /// it, in a box that is cut as a layer and in one that isn't.
    #[test]
    fn several_gradients_are_blended_the_first_on_top() {
        let placed = |a: Color, b: Color| {
            let gradient =
                peniko::Gradient::new_linear((0.0, 0.0), (0.0, 40.0))
                    .with_stops([a, b]);
            PlacedGradient::new(gradient, Affine::IDENTITY)
        };
        let red = Color::from_rgb8(255, 0, 0);
        let gradients = [
            placed(Color::BLACK.with_alpha(0.0), Color::BLACK),
            placed(red, red),
        ];
        for radius in [0.0, 6.0] {
            let mut renderer = Renderer::new(40, 40);
            renderer.rect(
                Affine::IDENTITY,
                RoundedBox::new(
                    Rect::new(0.0, 0.0, 40.0, 40.0),
                    radius,
                ),
                Paint {
                    fill: Some(Fill::Gradients(&gradients)),
                    stroke: None,
                },
            );
            let pixmap = renderer.render_to_pixmap(Color::WHITE);
            for y in [1, 10, 20, 30, 38] {
                let [r, g, b, a] =
                    pixel(pixmap.data_as_u8_slice(), 40, 20, y);
                let expected =
                    255.0 * (1.0 - (f64::from(y) + 0.5) / 40.0);
                assert!(
                    (f64::from(r) - expected).abs() <= 2.0,
                    "radius {radius}, row {y}: {r} not {expected}"
                );
                assert_eq!((g, b, a), (0, 0, 255));
            }
        }
    }

    #[test]
    fn a_shape_cuts_several_gradients_as_one() {
        let mut renderer = Renderer::new(160, 120);
        let area = Rect::new(20.0, 20.0, 140.0, 100.0);
        stacked_gradients(&mut renderer, area);
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let pixels = pixmap.data_as_u8_slice();
        let green = pixels.chunks(4).map(|p| p[1]).max();
        assert!(green <= Some(1), "green shows: {green:?}");
        assert_eq!(pixel(pixels, 160, 80, 24), [0, 0, 255, 255]);
    }

    #[test]
    fn a_clip_bounds_the_items_until_it_is_popped() {
        let mut renderer = Renderer::new(64, 64);
        let white = Paint {
            fill: Some(Color::WHITE.into()),
            stroke: None,
        };
        let square =
            RoundedBox::new(Rect::new(0.0, 0.0, 40.0, 40.0), 0.0);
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
        let square =
            RoundedBox::new(Rect::new(0.0, 0.0, 64.0, 64.0), 0.0);
        renderer.push_clip(
            Affine::IDENTITY,
            RoundedBox::new(Rect::new(0.0, 0.0, 30.0, 30.0), 12.0)
                .into(),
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
            RoundedBox::new(
                Rect::new(0.0, 0.0, f64::from(width), 40.0),
                0.0,
            ),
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
        let all =
            RoundedBox::new(Rect::new(0.0, 0.0, 100.0, 40.0), 0.0);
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
    fn a_round_mask_cuts_what_it_holds_as_one_picture() {
        let mut renderer = Renderer::new(64, 64);
        let area = Rect::new(8.0, 8.0, 56.0, 56.0);
        stacked_in_a_round_mask(&mut renderer, area);
        let pixmap = renderer.render_to_pixmap(Color::BLACK);
        let pixels = pixmap.data_as_u8_slice();
        assert!(pixels.chunks(4).all(|p| p[1] == 0), "green shows");
        assert_eq!(pixel(pixels, 64, 32, 32), [0, 0, 255, 255]);
        assert_eq!(pixel(pixels, 64, 9, 9), [0, 0, 0, 255]);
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

    #[test]
    fn an_area_is_drawn_as_that_part_of_the_whole_frame() {
        let font = FontData::new(Blob::new(Arc::new([0u8; 4])), 0);
        let mut renderer = Renderer::new(64, 48);
        frame(&mut renderer, &font, Glyphs::Without);
        let [r, g, b, _] = BACKGROUND;
        let background = Color::from_rgb8(r, g, b);
        let mut whole = vec![0; 64 * 48 * 4];
        renderer.render(background, &mut whole);

        // Across the shapes' anti-aliased edges, and off the frame's right
        // edge.
        for area in [
            Area {
                x: 29,
                y: 17,
                width: 23,
                height: 19,
            },
            Area {
                x: 50,
                y: 40,
                width: 20,
                height: 8,
            },
        ] {
            let mut part = vec![
                0;
                usize::from(area.width)
                    * usize::from(area.height)
                    * 4
            ];
            renderer.render_area(background, area, &mut part);
            for y in 0..area.height {
                for x in 0..area.width {
                    let got = pixel(&part, area.width, x, y);
                    let (fx, fy) = (area.x + x, area.y + y);
                    let want = if fx < 64 {
                        pixel(&whole, 64, fx, fy)
                    } else {
                        BACKGROUND
                    };
                    assert_eq!(got, want, "{area:?} at ({x}, {y})");
                }
            }
        }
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
                    method: GlyphMethod::Vector,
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
