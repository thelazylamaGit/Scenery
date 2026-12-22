//! [`Renderer`]: draws a display list into a wgpu texture.

use std::error::Error as StdError;
use std::fmt;

use peniko::Color;
use scenery_render::{DisplayList, Item, Sink};
use scenery_render_vello_gpu::RenderError;

use crate::clips::UNCLIPPED;
use crate::instance::Instance;
use crate::kind::BUILT_IN;
use crate::paths::PathRuns;
use crate::pipeline::{ShapePipeline, TARGET_FORMAT};
use crate::plan::{Plan, Run};
#[cfg(feature = "text-atlas")]
use crate::text::AtlasTexture;

/// How much the text correction enhances the contrast of greyscale
/// coverage, as Windows Terminal's and zgui's do.
const GRAYSCALE_CONTRAST: f32 = 0.5;

/// What one frame draws.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    /// The frame's content.
    pub list: &'a DisplayList,
    /// The colour the target is cleared to. An opaque one is expected: it
    /// is written as given, and both pipelines blend over it as though it
    /// were premultiplied, which it is only when opaque.
    pub background: Color,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("list", self.list)
            .field("background", &self.background)
            .finish()
    }
}

/// Where a frame is drawn: an `Rgba8Unorm` texture ([`TARGET_FORMAT`])
/// with `RENDER_ATTACHMENT` usage, `width × height` pixels.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// The texture's view.
    pub view: &'a wgpu::TextureView,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
}

/// Why a frame couldn't be drawn.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// `vello_gpu` failed to draw a run of complex content.
    Vello(RenderError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Vello(_) => {
                f.write_str("vello failed to draw a run")
            }
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Error::Vello(error) => Some(error),
        }
    }
}

impl From<RenderError> for Error {
    fn from(error: RenderError) -> Self {
        Error::Vello(error)
    }
}

/// Draws display lists on one wgpu device: simple shapes with an instanced
/// pipeline, everything else with `vello_gpu`, each run straight into the
/// target in paint order.
///
/// Create one per device and keep it: creating it compiles the pipelines,
/// and it keeps its buffers and glyph caches between frames.
pub struct Renderer {
    plan: Plan,
    shapes: ShapePipeline,
    instances: Option<wgpu::Buffer>,
    tables: Tables,
    /// Draws the runs the shape pipeline can't; made for the first frame
    /// that has one, as it needs the queue and the frame size.
    paths: Option<scenery_render_vello_gpu::Renderer>,
    /// What `paths` drew last frame, to draw again where it's unchanged.
    runs: PathRuns,
    /// The pipeline cache `paths` is built with.
    cache: Option<wgpu::PipelineCache>,
    /// The texture atlas glyphs are drawn from.
    #[cfg(feature = "text-atlas")]
    atlas: AtlasTexture,
    /// Whether atlas text's coverage is corrected for gamma and contrast.
    text_correction: bool,
    /// What the shape pipeline's uniform holds: the target size and the
    /// text correction.
    uploaded_frame: Option<[f32; 4]>,
}

/// How the last frame was split between the shape pipeline and
/// `vello_gpu`, to see what a scene costs and why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Items the shape pipeline draws, as instances.
    pub instances: usize,
    /// Items `vello_gpu` draws.
    pub vector_items: usize,
    /// Instanced draws: one per stretch of shapes between other content.
    pub shape_runs: usize,
    /// `vello_gpu` renders: one per stretch of other content between
    /// shapes, each submitted before the next.
    pub vector_runs: usize,
    /// How many of `vector_runs` were unchanged since the frame before,
    /// so were drawn again without preparing their paths.
    pub reused_runs: usize,
    /// Glyphs drawn from the atlas, each an instance; included in
    /// `instances`. Zero without the `text-atlas` feature.
    pub atlas_glyphs: usize,
    /// Glyph lookups that found their image in the atlas.
    pub atlas_hits: u32,
    /// Glyphs rasterised and stored in the atlas, not found there.
    pub atlas_misses: u32,
    /// The atlas texture's side in texels; zero before its first glyph.
    pub atlas_size: u32,
}

impl fmt::Debug for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("plan", &self.plan)
            .field("paths", &self.paths.is_some())
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// A renderer for `device`, building its pipelines, `vello_gpu`'s
    /// included, with `cache` if given: the same [`wgpu::PipelineCache`] a
    /// host passes to its other renderers, so one cache on disk holds all
    /// their pipelines.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        #[cfg_attr(not(feature = "text-atlas"), expect(unused_mut))]
        let mut plan = Plan::default();
        #[cfg(feature = "text-atlas")]
        plan.text_mut()
            .set_max_side(device.limits().max_texture_dimension_2d);
        Self {
            plan,
            shapes: ShapePipeline::new(device, BUILT_IN, cache),
            instances: None,
            tables: Tables::default(),
            paths: None,
            runs: PathRuns::default(),
            cache: cache.cloned(),
            #[cfg(feature = "text-atlas")]
            atlas: AtlasTexture::new(device),
            text_correction: false,
            uploaded_frame: None,
        }
    }

    /// Whether glyphs drawn from the atlas have their coverage corrected
    /// for the display's gamma (2.2) and contrast, as Windows Terminal
    /// corrects it: light text on dark grows heavier, dark text on light
    /// lighter. Off by default, which compared nearer native text on both
    /// (`docs/render.md`), and nearer text drawn as outlines, which is
    /// never corrected.
    pub fn set_text_correction(&mut self, corrected: bool) {
        self.text_correction = corrected;
    }

    /// How the last frame drawn was split; all zero before the first.
    #[must_use]
    pub fn stats(&self) -> Stats {
        let runs = self.plan.runs();
        let vector_runs = runs
            .iter()
            .filter(|run| matches!(run, Run::Vector(_)))
            .count();
        #[cfg_attr(not(feature = "text-atlas"), expect(unused_mut))]
        let mut stats = Stats {
            instances: self.plan.instances().len(),
            vector_items: self.plan.vector_item_count(),
            shape_runs: runs.len() - vector_runs,
            vector_runs,
            reused_runs: self.runs.reused(),
            ..Stats::default()
        };
        #[cfg(feature = "text-atlas")]
        {
            let text = self.plan.text();
            stats.atlas_glyphs = text.glyphs();
            stats.atlas_hits = text.atlas().hits();
            stats.atlas_misses = text.atlas().misses();
            stats.atlas_size = self.atlas.side();
        }
        stats
    }

    /// Draws `frame` into `target`, replacing what it held.
    ///
    /// # Errors
    ///
    /// If `vello_gpu` fails to draw a run.
    ///
    /// # Panics
    ///
    /// If `target` isn't the texture [`Target`] describes: wgpu rejects a
    /// texture of another format, size or usage, and panics by default.
    /// Also if it's wider or taller than 65,535 pixels, which `vello_gpu`
    /// can't draw (nor can GPUs make such textures).
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: Frame<'_>,
        target: Target<'_>,
    ) -> Result<(), Error> {
        self.plan.rebuild(frame.list, target.width, target.height);
        self.upload(device, queue, target);
        // Separate fields, so the plan can be read while the paths
        // renderer is painted into.
        let Self {
            plan,
            shapes,
            instances,
            tables,
            paths,
            runs,
            cache,
            ..
        } = self;
        let mut draw =
            Drawing::new(device, queue, target, frame.background);
        runs.begin();
        for run in plan.runs() {
            match run {
                Run::Shapes(range) => {
                    let (instances, group) = instances
                        .as_ref()
                        .zip(tables.group.as_ref())
                        .expect(
                            "instances were uploaded for this plan",
                        );
                    draw.shapes(
                        shapes,
                        group,
                        instances,
                        range.clone(),
                    );
                }
                Run::Vector(range) => {
                    runs.draw(
                        draw.paths_size(),
                        draw.paths(paths, cache.as_ref()),
                        |run| {
                            replay(
                                plan,
                                frame.list,
                                range.clone(),
                                run,
                            );
                        },
                        |paths| draw.vector(paths),
                    )?;
                }
            }
        }
        runs.end();
        draw.finish();
        Ok(())
    }

    /// Writes the target size, the plan's instances and its tables,
    /// growing a buffer when the plan has more than it holds.
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: Target<'_>,
    ) {
        let uniform = [
            target.width as f32,
            target.height as f32,
            f32::from(u8::from(self.text_correction)),
            GRAYSCALE_CONTRAST,
        ];
        if self.uploaded_frame != Some(uniform) {
            queue.write_buffer(
                &self.shapes.frame,
                0,
                bytemuck::cast_slice(&uniform),
            );
            self.uploaded_frame = Some(uniform);
        }
        #[cfg(feature = "text-atlas")]
        self.atlas.sync(
            device,
            queue,
            self.plan.text_mut().atlas_mut(),
        );
        let instances = self.plan.instances();
        if instances.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(instances);
        let buffer = fitting(
            &mut self.instances,
            device,
            "scenery instances",
            wgpu::BufferUsages::VERTEX,
            bytes.len(),
        );
        queue.write_buffer(buffer, 0, bytes);

        self.tables.upload(
            device,
            queue,
            &self.shapes,
            &self.plan,
            #[cfg(feature = "text-atlas")]
            &self.atlas,
        );
    }
}

/// The shape pipeline's per-frame tables, and the bind group holding
/// them, which is remade when one grows.
#[derive(Debug, Default)]
struct Tables {
    /// Clips, gradient records, gradient stops and shadow records, in
    /// binding order.
    buffers: [Option<wgpu::Buffer>; 4],
    group: Option<wgpu::BindGroup>,
    /// The atlas texture's version `group` holds.
    #[cfg(feature = "text-atlas")]
    atlas_version: u64,
}

impl Tables {
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shapes: &ShapePipeline,
        plan: &Plan,
        #[cfg(feature = "text-atlas")] atlas: &AtlasTexture,
    ) {
        let gradients = plan.gradients();
        let tables: [(&str, &[u8]); 4] = [
            (
                "scenery clips",
                bytemuck::cast_slice(plan.clips().table()),
            ),
            (
                "scenery gradients",
                bytemuck::cast_slice(gradients.records()),
            ),
            (
                "scenery gradient stops",
                bytemuck::cast_slice(gradients.stops()),
            ),
            (
                "scenery shadows",
                bytemuck::cast_slice(plan.shadows().records()),
            ),
        ];
        let mut grown = false;
        for (slot, (label, bytes)) in
            self.buffers.iter_mut().zip(tables)
        {
            if slot.as_ref().is_none_or(|buffer| {
                buffer.size() < bytes.len() as u64
            }) {
                *slot = Some(buffer_for(
                    device,
                    label,
                    wgpu::BufferUsages::STORAGE,
                    bytes.len(),
                ));
                grown = true;
            }
            if let Some(buffer) = slot
                && !bytes.is_empty()
            {
                queue.write_buffer(buffer, 0, bytes);
            }
        }
        #[cfg(feature = "text-atlas")]
        {
            grown |= self.atlas_version != atlas.version;
            self.atlas_version = atlas.version;
        }
        if grown {
            let buffers = self
                .buffers
                .each_ref()
                .map(|slot| slot.as_ref().expect("made above"));
            self.group = Some(shapes.group(
                device,
                buffers,
                #[cfg(feature = "text-atlas")]
                atlas.view(),
            ));
        }
    }
}

/// Replays the items of `plan`'s Vello run `range` from `list` into
/// `sink`, inside the clips and masks open around each: a chain's
/// layers are pushed where it starts and popped where it ends.
fn replay(
    plan: &Plan,
    list: &DisplayList,
    range: std::ops::Range<u32>,
    sink: &mut impl Sink,
) {
    let clips = plan.clips();
    let mut open = UNCLIPPED;
    for item in plan.vector_items(range) {
        if item.clip != open {
            close(clips.layers(open), list, sink);
            for &position in clips.layers(item.clip) {
                list.get(position as usize)
                    .expect("the plan was made from this list")
                    .replay(sink);
            }
            open = item.clip;
        }
        list.get(item.position as usize)
            .expect("the plan was made from this list")
            .replay(sink);
    }
    close(clips.layers(open), list, sink);
}

/// Pops the clips and masks at display-list `positions`, innermost first:
/// a mask is drawn as it's popped, over what it fades.
fn close(
    positions: &[u32],
    list: &DisplayList,
    sink: &mut impl Sink,
) {
    for &position in positions.iter().rev() {
        match list.get(position as usize) {
            Some(Item::PushMask { .. }) => sink.pop_mask(),
            _ => sink.pop_clip(),
        }
    }
}

/// The buffer in `slot`, made or remade to hold `needed` bytes.
fn fitting<'slot>(
    slot: &'slot mut Option<wgpu::Buffer>,
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    needed: usize,
) -> &'slot wgpu::Buffer {
    if slot
        .as_ref()
        .is_none_or(|buffer| buffer.size() < needed as u64)
    {
        *slot = Some(buffer_for(device, label, usage, needed));
    }
    slot.as_ref().expect("made above when missing or too small")
}

/// A buffer for at least `needed` bytes, rounded up so growing scenes
/// reallocate rarely.
fn buffer_for(
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    needed: usize,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (needed as u64)
            .next_power_of_two()
            .max(size_of::<Instance>() as u64 * 64),
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// One frame being drawn: the passes recorded so far, and whether the
/// target has been cleared yet (the first pass clears it).
struct Drawing<'frame> {
    device: &'frame wgpu::Device,
    queue: &'frame wgpu::Queue,
    target: Target<'frame>,
    background: Color,
    /// Passes recorded since the last submit; made when the first is.
    encoder: Option<wgpu::CommandEncoder>,
    cleared: bool,
    /// Whether `encoder` holds a `vello_gpu` run, which must be submitted
    /// before the next is recorded: `vello_gpu` writes new glyphs into its
    /// atlas straight away, ahead of anything recorded but not submitted.
    paths_recorded: bool,
}

impl<'frame> Drawing<'frame> {
    fn new(
        device: &'frame wgpu::Device,
        queue: &'frame wgpu::Queue,
        target: Target<'frame>,
        background: Color,
    ) -> Self {
        Self {
            device,
            queue,
            target,
            background,
            encoder: None,
            cleared: false,
            paths_recorded: false,
        }
    }

    /// The encoder passes are recorded into, made when first needed.
    fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder.get_or_insert_with(|| {
            self.device.create_command_encoder(
                &wgpu::CommandEncoderDescriptor::default(),
            )
        })
    }

    /// Submits what's been recorded, if anything has.
    fn submit(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            self.queue.submit([encoder.finish()]);
        }
        self.paths_recorded = false;
    }

    /// Clears the target on the first pass, keeps it after.
    fn load(&mut self) -> wgpu::LoadOp<wgpu::Color> {
        let load = if self.cleared {
            wgpu::LoadOp::Load
        } else {
            wgpu::LoadOp::Clear(wgpu_color(self.background))
        };
        self.cleared = true;
        load
    }

    /// One instanced draw of `range` of the uploaded instances.
    fn shapes(
        &mut self,
        pipeline: &ShapePipeline,
        group: &wgpu::BindGroup,
        instances: &wgpu::Buffer,
        range: std::ops::Range<u32>,
    ) {
        let load = self.load();
        let view = self.target.view;
        let mut pass = render_pass(self.encoder(), view, load);
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.set_vertex_buffer(0, instances.slice(..));
        pass.draw(0..4, range);
    }

    /// The target's size as `vello_gpu` takes it.
    fn paths_size(&self) -> (u16, u16) {
        let size = |pixels: u32| {
            u16::try_from(pixels).expect(
                "vello_gpu draws targets up to 65,535 pixels a side",
            )
        };
        (size(self.target.width), size(self.target.height))
    }

    /// The `vello_gpu` renderer in `slot`, made when first needed.
    fn paths<'slot>(
        &self,
        slot: &'slot mut Option<scenery_render_vello_gpu::Renderer>,
        cache: Option<&wgpu::PipelineCache>,
    ) -> &'slot mut scenery_render_vello_gpu::Renderer {
        let (width, height) = self.paths_size();
        slot.get_or_insert_with(|| {
            scenery_render_vello_gpu::Renderer::new(
                self.device,
                self.queue,
                TARGET_FORMAT,
                width,
                height,
                cache,
            )
        })
    }

    /// Records drawing what's painted into `paths` over the target, or
    /// over the background if nothing is under it yet.
    fn vector(
        &mut self,
        paths: &mut scenery_render_vello_gpu::Renderer,
    ) -> Result<(), RenderError> {
        if self.paths_recorded {
            self.submit();
        }
        let background = (!self.cleared).then_some(self.background);
        self.cleared = true;
        let view = self.target.view;
        paths.render(self.encoder(), view, background)?;
        self.paths_recorded = true;
        Ok(())
    }

    /// Clears an empty frame, then submits what's left.
    fn finish(mut self) {
        if !self.cleared {
            let load = self.load();
            let view = self.target.view;
            render_pass(self.encoder(), view, load);
        }
        self.submit();
    }
}

fn render_pass<'encoder>(
    encoder: &'encoder mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'encoder> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scenery"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// `color` as a clear colour. The target's format isn't sRGB, so the
/// encoded components are written as they are, as `vello_gpu` clears.
fn wgpu_color(color: Color) -> wgpu::Color {
    let [r, g, b, a] = color.components.map(f64::from);
    wgpu::Color { r, g, b, a }
}
