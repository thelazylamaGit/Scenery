//! Draws `scenery_render` frames on the GPU with `vello_gpu`, into a wgpu
//! texture: a [`Renderer`] is a [`Sink`] you paint into, then render.
//!
//! `vello_gpu` renders with vertex and fragment shaders, no compute, and
//! records into the caller's command encoder, so a frame can be drawn over
//! what a texture already holds.
#![warn(missing_docs)]

use std::sync::Arc;

use kurbo::{Affine, BezPath, Circle, Line, PathEl, Rect, Stroke};
use peniko::{BlendMode, Color, FontData};
use vello_gpu::{
    ClearSettings, GlyphRunBuilder, GpuGlyphRunBackend, PaintType,
    RenderOptions, RenderSettings, RenderTarget, RenderTargetConfig,
    ResetOptions, Resources, Scene, TargetInit, TextureBindings,
};

use scenery_render::{
    ClipShape, Glyph, GlyphRun, Mask, Paint, RoundedBox, Shadow,
    Sink, StrokePaint,
};
use scenery_render_vello_common::{Canvas, Context};

pub use vello_gpu::RenderError;

/// Draws frames into wgpu textures with `vello_gpu`: paint a frame into it
/// as a [`Sink`], then [`render`](Self::render) it.
///
/// Create one per device, texture format and frame size, and keep it: it
/// keeps its pipelines, buffers and glyph caches between frames.
///
/// # Examples
///
/// ```no_run
/// use kurbo::{Affine, Rect};
/// use peniko::Color;
/// use scenery_render::{Paint, RoundedBox, Sink};
/// use scenery_render_vello_gpu::Renderer;
///
/// fn draw(
///     device: &wgpu::Device,
///     queue: &wgpu::Queue,
///     view: &wgpu::TextureView,
/// ) -> Result<(), scenery_render_vello_gpu::RenderError> {
///     let format = wgpu::TextureFormat::Rgba8Unorm;
///     let mut renderer =
///         Renderer::new(device, queue, format, 64, 48, None);
///     renderer.rect(
///         Affine::IDENTITY,
///         RoundedBox::new(Rect::new(8.0, 8.0, 32.0, 24.0), 4.0),
///         Paint {
///             fill: Some(Color::WHITE.into()),
///             stroke: None,
///         },
///     );
///     let mut encoder = device.create_command_encoder(
///         &wgpu::CommandEncoderDescriptor::default(),
///     );
///     renderer.render(&mut encoder, view, Some(Color::BLACK))?;
///     queue.submit([encoder.finish()]);
///     Ok(())
/// }
/// ```
#[derive(Debug)]
pub struct Renderer {
    canvas: Canvas<Gpu>,
    renderer: vello_gpu::Renderer,
}

/// `vello_gpu`'s scene and the glyph caches its glyph runs and renders
/// use, which belong to the renderer they were made with.
#[derive(Debug)]
struct Gpu {
    scene: Scene,
    resources: Resources,
}

/// A painted frame kept apart from its [`Renderer`], its paths prepared
/// for the GPU, to draw again without painting it again: swap it in with
/// [`Renderer::swap_painting`].
#[derive(Debug)]
pub struct Painting(Scene);

impl Painting {
    /// An empty painting for frames `width` × `height` pixels.
    #[must_use]
    pub fn new(width: u16, height: u16) -> Self {
        Self(Scene::new(width, height))
    }
}

impl Renderer {
    /// A renderer for frames `width` × `height` pixels, drawn into
    /// textures of `format` on `device`, building its pipelines with
    /// `cache` if given: the same [`wgpu::PipelineCache`] a host passes to
    /// its other renderers, so one cache on disk holds all their
    /// pipelines. A cache needs `wgpu::Features::PIPELINE_CACHE` on the
    /// device.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        width: u16,
        height: u16,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        let mut settings = RenderSettings::default();
        if let Some(cache) = cache {
            settings = settings.with_pipeline_cache(cache.clone());
        }
        let (renderer, resources) = vello_gpu::Renderer::new_with(
            device,
            queue,
            &RenderTargetConfig {
                format,
                width,
                height,
            },
            settings,
        );
        Self {
            canvas: Canvas::new(Gpu {
                scene: Scene::new(width, height),
                resources,
            }),
            renderer,
        }
    }

    /// The frame's width in pixels.
    #[must_use]
    pub fn width(&self) -> u16 {
        self.canvas.context().scene.width()
    }

    /// The frame's height in pixels.
    #[must_use]
    pub fn height(&self) -> u16 {
        self.canvas.context().scene.height()
    }

    /// Forgets the painted frame, to paint the next one.
    pub fn reset(&mut self) {
        self.canvas.reset(|gpu| gpu.scene.reset());
    }

    /// Forgets the painted frame and changes the frame size.
    pub fn resize(&mut self, width: u16, height: u16) {
        // Keeps the memory grown for earlier frames, as frames of the new
        // size are likely to need as much.
        self.canvas.reset(|gpu| {
            gpu.scene.reset_with(ResetOptions {
                size: Some((width, height)),
                shrink: false,
            });
        });
    }

    /// Exchanges the painted frame, and with it the frame size, for
    /// `painting`'s. A frame can be rendered any number of times before
    /// it's reset, so one that hasn't changed can be swapped in and
    /// rendered without the cost of painting it.
    ///
    /// Swap whole frames: not between pushing a clip or mask and popping
    /// it.
    pub fn swap_painting(&mut self, painting: &mut Painting) {
        // A scene holds its glyphs as paths, not as places in the
        // renderer's atlas, which forgets unused glyphs: the atlas cache
        // is off (`vello_gpu`'s default). With it on, a kept painting
        // could show glyphs that are gone.
        std::mem::swap(
            &mut self.canvas.context_mut().scene,
            &mut painting.0,
        );
    }

    /// Records drawing the painted frame into `target` in `encoder`: over
    /// `background` when given, otherwise over what `target` holds.
    ///
    /// Submit `encoder` before rendering again: `vello_gpu` draws new
    /// glyphs into its atlas with submits of its own, which would run
    /// ahead of a frame recorded but not yet submitted.
    ///
    /// # Errors
    ///
    /// If `vello_gpu` can't draw the frame, such as when an intermediate
    /// texture can't be allocated.
    ///
    /// # Panics
    ///
    /// If `target` isn't `width` × `height` pixels in the format the
    /// renderer was made for: wgpu rejects the pass.
    pub fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        background: Option<Color>,
    ) -> Result<(), RenderError> {
        let mut options = RenderOptions::default();
        options.target_init = match background {
            Some(color) => {
                TargetInit::Clear(ClearSettings::Viewport { color })
            }
            None => TargetInit::SrcOver,
        };
        let Gpu { scene, resources } = self.canvas.context_mut();
        self.renderer.render(
            scene,
            resources,
            encoder,
            RenderTarget {
                view: target,
                depth_view: None,
            },
            &TextureBindings::new(),
            options,
        )
    }
}

impl Context for Gpu {
    type GlyphBackend<'a> = GpuGlyphRunBackend<'a>;

    fn set_transform(&mut self, transform: Affine) {
        self.scene.set_transform(transform);
    }

    fn set_paint(&mut self, paint: PaintType) {
        self.scene.set_paint(paint);
    }

    fn set_paint_transform(&mut self, transform: Affine) {
        self.scene.set_paint_transform(transform);
    }

    fn reset_paint_transform(&mut self) {
        self.scene.reset_paint_transform();
    }

    fn set_stroke(&mut self, stroke: Stroke) {
        self.scene.set_stroke(stroke);
    }

    fn fill_path(&mut self, path: &BezPath) {
        self.scene.fill_path(path);
    }

    fn stroke_path(&mut self, path: &BezPath) {
        self.scene.stroke_path(path);
    }

    fn fill_rect(&mut self, rect: &Rect) {
        self.scene.fill_rect(rect);
    }

    fn stroke_rect(&mut self, rect: &Rect) {
        self.scene.stroke_rect(rect);
    }

    fn fill_blurred_rounded_rect_in(
        &mut self,
        path: &BezPath,
        rect: &Rect,
        radius: f32,
        std_dev: f32,
        invert: bool,
    ) {
        self.scene.fill_blurred_rounded_rect_in(
            path, rect, radius, std_dev, invert,
        );
    }

    fn push_clip_path(&mut self, path: &BezPath) {
        self.scene.push_clip_path(path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.scene.push_clip_rect(rect);
    }

    fn pop_clip(&mut self) {
        self.scene.pop_clip();
    }

    fn push_layer(
        &mut self,
        clip: Option<&BezPath>,
        blend: Option<BlendMode>,
        opacity: Option<f32>,
    ) {
        self.scene.push_layer(clip, blend, opacity, None, None);
    }

    fn pop_layer(&mut self) {
        self.scene.pop_layer();
    }

    fn glyph_run<'a>(
        &'a mut self,
        font: &FontData,
    ) -> GlyphRunBuilder<'a> {
        self.scene.glyph_run(&mut self.resources, font)
    }
}

/// Paints into the canvas, which records into `vello_gpu`'s scene.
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
