//! Getting a frame's display lists onto the window. Free of movie and
//! playback types: this is the part a shared windowing crate would take.

use std::sync::Arc;

use peniko::Color;
use scenery_render::DisplayList;
use scenery_render_vello::Recorder;
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use winit::window::Window as WinitWindow;

use crate::gpu::{self, PipelineCache};
use crate::timing::StartupTiming;
use crate::{Backend, Error};

/// One frame to present, `width` × `height` physical pixels.
pub(crate) struct PresentFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub background: Color,
    pub backend: Backend,
    /// The frame's content.
    pub list: &'a DisplayList,
    /// Drawn over `list`: the playback controls.
    pub overlay: &'a DisplayList,
    /// The frame drawn with Vello directly, when `scene_painted`;
    /// otherwise scratch space for Vello to replay `list` into.
    pub scene: &'a mut vello::Scene,
    pub scene_painted: bool,
}

/// Draws frames on the GPU into a window's surface, with the backend each
/// frame names. Owns the device, the surface and every GPU renderer, each
/// made when first needed.
pub(crate) struct GpuPresenter<'s> {
    /// The wgpu instance and the devices it opened.
    context: RenderContext,
    /// The backends to try if those of `context` find no device.
    fallbacks: std::vec::IntoIter<wgpu::Backends>,
    /// The window's surface, while there's a window to draw to.
    surface: Option<Box<RenderSurface<'s>>>,
    /// The pipeline cache every renderer's pipelines are built with.
    pipeline_cache: Option<PipelineCache>,
    /// Whether pipelines were built since the cache was last stored.
    unstored: bool,
    /// Classic Vello, for `Backend::Vello` and content drawn with Vello.
    vello: Option<vello::Renderer>,
    /// The wgpu backend's renderer, and the texture it draws into.
    wgpu: Option<WgpuState>,
}

/// The wgpu backend's renderer, and the texture it draws into before the
/// frame is copied to the window, in the format the backend draws.
struct WgpuState {
    renderer: scenery_render_wgpu::Renderer,
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl GpuPresenter<'_> {
    /// A presenter with the first backends' instance, and no device yet.
    pub(crate) fn new() -> Self {
        let mut fallbacks = gpu::backend_tiers().into_iter();
        let first =
            fallbacks.next().unwrap_or(wgpu::Backends::empty());
        Self {
            context: gpu::render_context(first),
            fallbacks,
            surface: None,
            pipeline_cache: None,
            unstored: false,
            vello: None,
            wgpu: None,
        }
    }

    /// Makes `window`'s surface, opening a device the first time, and
    /// trying the later backends if the first find none.
    pub(crate) fn open(
        &mut self,
        window: Arc<WinitWindow>,
        mut startup: Option<&mut StartupTiming>,
    ) -> Result<(), Error> {
        let size = window.inner_size();
        let surface = loop {
            let surface = self.context.create_surface(
                window.clone(),
                size.width,
                size.height,
                wgpu::PresentMode::AutoVsync,
            );
            match pollster::block_on(surface) {
                Ok(surface) => break surface,
                // No device yet: try the next backends, if any are left.
                Err(error) => match self.fallbacks.next() {
                    Some(next) if self.context.devices.is_empty() => {
                        self.context = gpu::render_context(next);
                    }
                    _ => return Err(error.into()),
                },
            }
        };
        let device = &self.context.devices[surface.dev_id];
        surface.surface.configure(&device.device, &surface.config);
        if let Some(startup) = startup.as_deref_mut() {
            startup.mark("device");
        }
        if self.pipeline_cache.is_none() {
            let cache = PipelineCache::load(device);
            if let Some(startup) = startup {
                let info = device.adapter().get_info();
                startup.device(format!(
                    "{:?} on {}, {}",
                    info.backend,
                    info.name,
                    cache.describe()
                ));
            }
            self.pipeline_cache = Some(cache);
        }
        self.surface = Some(Box::new(surface));
        Ok(())
    }

    /// Lets go of the surface; the device and renderers are kept.
    pub(crate) fn suspend(&mut self) {
        self.surface = None;
    }

    /// Draws `frame` and presents it. Returns whether a frame reached the
    /// window: not without a surface, or when the surface had to be
    /// remade first.
    pub(crate) fn present(
        &mut self,
        frame: PresentFrame<'_>,
        startup: Option<&mut StartupTiming>,
    ) -> Result<bool, Error> {
        let Some(surface) = &mut self.surface else {
            return Ok(false);
        };
        if surface.config.width != frame.width
            || surface.config.height != frame.height
        {
            self.context.resize_surface(
                surface,
                frame.width,
                frame.height,
            );
        }
        let texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                self.context.resize_surface(
                    surface,
                    frame.width,
                    frame.height,
                );
                texture
            }
            wgpu::CurrentSurfaceTexture::Outdated
            | wgpu::CurrentSurfaceTexture::Lost => {
                self.context.resize_surface(
                    surface,
                    frame.width,
                    frame.height,
                );
                return Ok(false);
            }
            _ => return Ok(false),
        };
        let device = &self.context.devices[surface.dev_id];
        let (width, height) =
            (surface.config.width, surface.config.height);
        let cache = self
            .pipeline_cache
            .as_ref()
            .and_then(PipelineCache::handle);

        // Content drawn with Vello directly can only be drawn by Vello.
        let drawn = if frame.scene_painted
            || frame.backend == Backend::Vello
        {
            if !frame.scene_painted {
                frame.list.replay(&mut Recorder::new(frame.scene));
            }
            frame.overlay.replay(&mut Recorder::new(frame.scene));
            let vello = match &mut self.vello {
                Some(vello) => vello,
                None => {
                    let vello = vello::Renderer::new(
                        &device.device,
                        vello::RendererOptions {
                            use_cpu: false,
                            antialiasing_support:
                                vello::AaSupport::area_only(),
                            // Vello's own choice of threads, so its
                            // pipelines compile side by side.
                            num_init_threads: None,
                            pipeline_cache: cache,
                        },
                    )?;
                    self.unstored = true;
                    if let Some(startup) = startup {
                        startup.mark("Vello pipelines");
                    }
                    self.vello.insert(vello)
                }
            };
            vello.render_to_texture(
                &device.device,
                &device.queue,
                frame.scene,
                &surface.target_view,
                &vello::RenderParams {
                    base_color: frame.background,
                    width,
                    height,
                    antialiasing_method: vello::AaConfig::Area,
                },
            )?;
            &surface.target_view
        } else {
            let state = self.wgpu.get_or_insert_with(|| {
                self.unstored = true;
                WgpuState {
                    renderer: scenery_render_wgpu::Renderer::new(
                        &device.device,
                        cache.as_ref(),
                    ),
                    target: None,
                }
            });
            let view = fit_target(
                &mut state.target,
                &device.device,
                width,
                height,
            );
            state.renderer.render(
                &device.device,
                &device.queue,
                scenery_render_wgpu::Frame {
                    list: frame.list,
                    background: frame.background,
                    overlay: Some(frame.overlay),
                },
                scenery_render_wgpu::Target {
                    view,
                    width,
                    height,
                },
            )?;
            view
        };

        let mut encoder = device.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor::default(),
        );
        surface.blitter.copy(
            &device.device,
            &mut encoder,
            drawn,
            &texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        device.queue.submit([encoder.finish()]);
        device.queue.present(texture);
        // Release what finished frames held. Without a poll, the bind
        // groups and texture views Vello makes each frame are never freed
        // and memory grows for as long as the movie plays. A `Poll`
        // doesn't wait, so it can't time out or miss a submission.
        let _ = device.device.poll(wgpu::PollType::Poll);
        // Pipelines built for this frame are written once it's drawn.
        if std::mem::take(&mut self.unstored)
            && let Some(cache) = &mut self.pipeline_cache
        {
            cache.store();
        }
        Ok(true)
    }
}

/// The target in `slot`, made or remade at `width` × `height`.
fn fit_target<'slot>(
    slot: &'slot mut Option<(wgpu::Texture, wgpu::TextureView)>,
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> &'slot wgpu::TextureView {
    let fits = slot.as_ref().is_some_and(|(texture, _)| {
        texture.width() == width && texture.height() == height
    });
    if !fits {
        let texture =
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("preview frame"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: scenery_render_wgpu::TARGET_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
        let view = texture.create_view(&Default::default());
        *slot = Some((texture, view));
    }
    &slot.as_ref().expect("made above when missing").1
}
