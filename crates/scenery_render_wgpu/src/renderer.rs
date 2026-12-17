//! [`Renderer`]: draws a display list into a wgpu texture.

use std::error::Error as StdError;
use std::fmt;

use peniko::Color;
use scenery_render::{DisplayList, Item, Sink};
use scenery_render_vello::Recorder;
use vello::wgpu;

use crate::clips::UNCLIPPED;
use crate::instance::Instance;
use crate::kind::BUILT_IN;
use crate::pipeline::{
    CompositePipeline, ShapePipeline, TARGET_FORMAT,
};
use crate::plan::{Plan, Run};

/// How many instanced shapes one Vello run through the scratch texture is
/// worth: past this, the frame is drawn with Vello alone. Measured on an
/// RTX 3080: a scratch run costs about 0.25 ms of CPU, and instancing saves
/// about 0.23 µs per shape against Vello (`docs/render.md`).
const SHAPES_PER_SCRATCH_RUN: usize = 1_000;

/// What one frame draws.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    /// The frame's content.
    pub list: &'a DisplayList,
    /// The colour the target is cleared to. An opaque one is expected:
    /// Vello stores straight alpha and the shape pipeline blends
    /// premultiplied, which agree only where the target is opaque.
    pub background: Color,
    /// Drawn on top of `list`: a host's own content, such as playback
    /// controls, kept apart so it never changes how `list` is drawn.
    pub overlay: Option<&'a DisplayList>,
}

impl fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("list", self.list)
            .field("background", &self.background)
            .field("overlay", &self.overlay.is_some())
            .finish()
    }
}

/// Where a frame is drawn: an `Rgba8Unorm` texture ([`TARGET_FORMAT`])
/// with `RENDER_ATTACHMENT` and `STORAGE_BINDING` usage, `width × height`
/// pixels.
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
    /// Vello failed to draw a run of complex content.
    Vello(vello::Error),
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

impl From<vello::Error> for Error {
    fn from(error: vello::Error) -> Self {
        Error::Vello(error)
    }
}

/// Draws display lists on one wgpu device: simple shapes with an instanced
/// pipeline, everything else with a Vello renderer the caller lends it.
///
/// Create one per device and keep it: creating it compiles the pipelines,
/// and it keeps its buffers and textures between frames.
pub struct Renderer {
    plan: Plan,
    shapes: ShapePipeline,
    composite: CompositePipeline,
    instances: Option<wgpu::Buffer>,
    tables: Tables,
    scratch: Option<Scratch>,
    /// Each Vello run's encoding, kept for its allocations.
    scene: vello::Scene,
    /// The target size the shape pipeline's uniform holds.
    uploaded_size: Option<(u32, u32)>,
    /// Whether the last frame was drawn by Vello alone.
    vello_only: bool,
}

/// How the last frame was split between the shape pipeline and Vello, to
/// see what a scene costs and why.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Items the shape pipeline draws, as instances.
    pub instances: usize,
    /// Items Vello draws.
    pub vector_items: usize,
    /// Instanced draws: one per stretch of shapes between Vello content.
    pub shape_runs: usize,
    /// Vello renders: one per stretch of Vello content between shapes.
    pub vector_runs: usize,
    /// Vello runs drawn into the scratch texture and composited, because
    /// shapes lie under them.
    pub scratch_runs: usize,
    /// Whether Vello drew the whole frame in one render instead, because
    /// compositing that many runs would cost more than instancing saves.
    /// The counts above are still the split that was planned.
    pub vello_only: bool,
}

impl fmt::Debug for Renderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("plan", &self.plan)
            .field("scratch", &self.scratch.is_some())
            .finish_non_exhaustive()
    }
}

/// The texture a Vello run is drawn into before it's composited.
#[derive(Debug)]
struct Scratch {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl Renderer {
    /// A renderer for `device`, building its pipelines with `cache` if
    /// given: the same [`wgpu::PipelineCache`] a host passes to Vello, so
    /// one cache on disk holds both renderers' compiled pipelines.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        Self {
            plan: Plan::default(),
            shapes: ShapePipeline::new(device, &BUILT_IN, cache),
            composite: CompositePipeline::new(device, cache),
            instances: None,
            tables: Tables::default(),
            scratch: None,
            scene: vello::Scene::new(),
            uploaded_size: None,
            vello_only: false,
        }
    }

    /// How the last frame drawn was split; all zero before the first.
    #[must_use]
    pub fn stats(&self) -> Stats {
        let runs = self.plan.runs();
        let vector_runs = runs
            .iter()
            .filter(|run| matches!(run, Run::Vector(_)))
            .count();
        Stats {
            instances: self.plan.instances().len(),
            vector_items: self.plan.vector_item_count(),
            shape_runs: runs.len() - vector_runs,
            vector_runs,
            scratch_runs: self.plan.scratch_runs(),
            vello_only: self.vello_only,
        }
    }

    /// Draws `frame` into `target`, replacing what it held. Vello runs are
    /// drawn with `vello`.
    ///
    /// # Errors
    ///
    /// If Vello fails to draw a run.
    ///
    /// # Panics
    ///
    /// If `target` isn't the texture [`Target`] describes: wgpu rejects a
    /// texture of another format, size or usage, and panics by default.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vello: &mut vello::Renderer,
        frame: Frame<'_>,
        target: Target<'_>,
    ) -> Result<(), Error> {
        self.plan.rebuild(frame.list, target.width, target.height);
        self.vello_only = self.plan.scratch_runs()
            * SHAPES_PER_SCRATCH_RUN
            > self.plan.instances().len();
        if self.vello_only {
            return self.render_with_vello(
                device, queue, vello, frame, target,
            );
        }
        self.upload(device, queue, target);
        // Separate fields, so the plan can be read while the scratch
        // texture and the scene are written.
        let Self {
            plan,
            shapes,
            composite,
            instances,
            tables,
            scratch,
            scene,
            ..
        } = self;
        let mut draw =
            Drawing::new(device, queue, target, frame.background);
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
                    scene.reset();
                    let mut recorder = Recorder::new(scene);
                    replay(
                        plan,
                        frame.list,
                        range.clone(),
                        &mut recorder,
                    );
                    draw.vello(vello, scene, scratch, composite)?;
                }
            }
        }
        if let Some(overlay) = frame.overlay
            && !overlay.is_empty()
        {
            scene.reset();
            overlay.replay(&mut Recorder::new(scene));
            draw.vello(vello, scene, scratch, composite)?;
        }
        draw.finish();
        Ok(())
    }

    /// Draws the whole frame with Vello, overlay included: for frames whose
    /// Vello content is layered between shapes so much that compositing it
    /// would cost more than instancing saves.
    fn render_with_vello(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vello: &mut vello::Renderer,
        frame: Frame<'_>,
        target: Target<'_>,
    ) -> Result<(), Error> {
        self.scene.reset();
        frame.list.replay(&mut Recorder::new(&mut self.scene));
        if let Some(overlay) = frame.overlay {
            overlay.replay(&mut Recorder::new(&mut self.scene));
        }
        vello.render_to_texture(
            device,
            queue,
            &self.scene,
            target.view,
            &vello_params(frame.background, target),
        )?;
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
        let size = (target.width, target.height);
        if self.uploaded_size != Some(size) {
            let uniform =
                [target.width as f32, target.height as f32, 0.0, 0.0];
            queue.write_buffer(
                &self.shapes.frame,
                0,
                bytemuck::cast_slice(&uniform),
            );
            self.uploaded_size = Some(size);
        }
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

        self.tables.upload(device, queue, &self.shapes, &self.plan);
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
}

impl Tables {
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        shapes: &ShapePipeline,
        plan: &Plan,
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
        if grown {
            let buffers = self
                .buffers
                .each_ref()
                .map(|slot| slot.as_ref().expect("made above"));
            self.group = Some(shapes.group(device, buffers));
        }
    }
}

/// Replays the items of `plan`'s Vello run `range` from `list` into
/// `recorder`, inside the clips and masks open around each: a chain's
/// layers are pushed where it starts and popped where it ends.
fn replay(
    plan: &Plan,
    list: &DisplayList,
    range: std::ops::Range<u32>,
    recorder: &mut Recorder<'_>,
) {
    let clips = plan.clips();
    let mut open = UNCLIPPED;
    for item in plan.vector_items(range) {
        if item.clip != open {
            close(clips.layers(open), list, recorder);
            for &position in clips.layers(item.clip) {
                list.get(position as usize)
                    .expect("the plan was made from this list")
                    .replay(recorder);
            }
            open = item.clip;
        }
        list.get(item.position as usize)
            .expect("the plan was made from this list")
            .replay(recorder);
    }
    close(clips.layers(open), list, recorder);
}

/// Pops the clips and masks at display-list `positions`, innermost first:
/// a mask is drawn as it's popped, over what it fades.
fn close(
    positions: &[u32],
    list: &DisplayList,
    recorder: &mut Recorder<'_>,
) {
    for &position in positions.iter().rev() {
        match list.get(position as usize) {
            Some(Item::PushMask { .. }) => recorder.pop_mask(),
            _ => recorder.pop_clip(),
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

    /// `scene` drawn by Vello: straight into the target when nothing is
    /// under it yet, otherwise into the scratch texture and composited.
    fn vello(
        &mut self,
        vello: &mut vello::Renderer,
        scene: &vello::Scene,
        scratch: &mut Option<Scratch>,
        composite: &CompositePipeline,
    ) -> Result<(), vello::Error> {
        // Vello submits its own work, so what's recorded so far goes first
        // to keep the paint order.
        self.submit();
        if !self.cleared {
            self.cleared = true;
            return vello.render_to_texture(
                self.device,
                self.queue,
                scene,
                self.target.view,
                &vello_params(self.background, self.target),
            );
        }
        let scratch =
            scratch_for(scratch, composite, self.device, self.target);
        vello.render_to_texture(
            self.device,
            self.queue,
            scene,
            &scratch.view,
            &vello_params(Color::TRANSPARENT, self.target),
        )?;
        let view = self.target.view;
        let mut pass =
            render_pass(self.encoder(), view, wgpu::LoadOp::Load);
        pass.set_pipeline(&composite.pipeline);
        pass.set_bind_group(0, &scratch.group, &[]);
        pass.draw(0..3, 0..1);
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

/// The scratch texture in `slot`, made or remade to match `target`'s size.
fn scratch_for<'slot>(
    slot: &'slot mut Option<Scratch>,
    composite: &CompositePipeline,
    device: &wgpu::Device,
    target: Target<'_>,
) -> &'slot Scratch {
    let fits = slot.as_ref().is_some_and(|scratch| {
        scratch.texture.width() == target.width
            && scratch.texture.height() == target.height
    });
    if !fits {
        let texture =
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("scenery scratch"),
                size: wgpu::Extent3d {
                    width: target.width,
                    height: target.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
        let view = texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let group =
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scenery scratch"),
                layout: &composite.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &view,
                    ),
                }],
            });
        *slot = Some(Scratch {
            texture,
            view,
            group,
        });
    }
    slot.as_ref()
        .expect("made above when missing or the wrong size")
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

fn vello_params(
    base_color: Color,
    target: Target<'_>,
) -> vello::RenderParams {
    vello::RenderParams {
        base_color,
        width: target.width,
        height: target.height,
        antialiasing_method: vello::AaConfig::Area,
    }
}

/// `color` as a clear colour. The target's format isn't sRGB, so the
/// encoded components are written as they are, as Vello writes its base.
fn wgpu_color(color: Color) -> wgpu::Color {
    let [r, g, b, a] = color.components.map(f64::from);
    wgpu::Color { r, g, b, a }
}
