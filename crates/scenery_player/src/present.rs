//! Getting a frame's display lists onto the window. Free of movie and
//! playback types: this is the part a shared windowing crate would take.

use std::sync::Arc;

use peniko::Color;
use scenery_render::DisplayList;
use winit::window::Window as WinitWindow;

use crate::gpu::{self, Gpu, PipelineCache};
use crate::timing::StartupTiming;
use crate::{Backend, Error};

/// The format every renderer draws a frame in before it's copied to the
/// window's surface: the one `scenery_render_wgpu` and classic Vello
/// write, and `vello_gpu` is made for.
const FRAME_FORMAT: wgpu::TextureFormat =
    wgpu::TextureFormat::Rgba8Unorm;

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
    #[cfg(feature = "vello")]
    pub scene: &'a mut vello::Scene,
    #[cfg(feature = "vello")]
    pub scene_painted: bool,
}

/// Draws frames on the GPU into a window's surface, with the backend each
/// frame names. Owns the device, the surface and every GPU renderer, each
/// made when first needed.
pub(crate) struct GpuPresenter<'s> {
    /// The instance of the backends being tried.
    instance: wgpu::Instance,
    /// The backends to try if those of `instance` find no device.
    fallbacks: std::vec::IntoIter<wgpu::Backends>,
    /// The device, once one is open.
    gpu: Option<Gpu>,
    /// The window's surface, while there's a window to draw to.
    surface: Option<WindowSurface<'s>>,
    /// The texture frames are drawn into, then copied to the surface.
    target: Option<Target>,
    /// The pipeline cache every renderer's pipelines are built with.
    pipeline_cache: Option<PipelineCache>,
    /// Whether pipelines were built since the cache was last stored.
    unstored: bool,
    #[cfg(feature = "vello")]
    vello: Option<vello::Renderer>,
    #[cfg(feature = "wgpu")]
    wgpu: Option<scenery_render_wgpu::Renderer>,
    #[cfg(feature = "vello_gpu")]
    vello_gpu: Option<scenery_render_vello_gpu::Renderer>,
}

/// A window's surface, and what copies a frame onto it.
struct WindowSurface<'s> {
    surface: wgpu::Surface<'s>,
    config: wgpu::SurfaceConfiguration,
    blitter: wgpu::util::TextureBlitter,
}

/// The texture a frame is drawn into.
struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// Which renderer draws a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawer {
    #[cfg(feature = "vello")]
    Vello,
    #[cfg(feature = "wgpu")]
    Wgpu,
    #[cfg(feature = "vello_gpu")]
    VelloGpu,
}

impl GpuPresenter<'_> {
    /// A presenter with the first backends' instance, and no device yet.
    pub(crate) fn new() -> Self {
        let mut fallbacks = gpu::backend_tiers().into_iter();
        let first =
            fallbacks.next().unwrap_or(wgpu::Backends::empty());
        Self {
            instance: gpu::instance(first),
            fallbacks,
            gpu: None,
            surface: None,
            target: None,
            pipeline_cache: None,
            unstored: false,
            #[cfg(feature = "vello")]
            vello: None,
            #[cfg(feature = "wgpu")]
            wgpu: None,
            #[cfg(feature = "vello_gpu")]
            vello_gpu: None,
        }
    }

    /// Makes `window`'s surface, opening a device the first time, and
    /// trying the later backends if the first find none.
    pub(crate) fn open(
        &mut self,
        window: Arc<WinitWindow>,
        mut startup: Option<&mut StartupTiming>,
    ) -> Result<(), Error> {
        let surface = loop {
            let surface =
                self.instance.create_surface(window.clone())?;
            if let Some(gpu) = &self.gpu {
                if !gpu.adapter.is_surface_supported(&surface) {
                    return Err(Error::NoDevice);
                }
                break surface;
            }
            if let Some(gpu) = Gpu::open(&self.instance, &surface) {
                self.gpu = Some(gpu);
                break surface;
            }
            // No device: try the next backends, if any are left.
            let next =
                self.fallbacks.next().ok_or(Error::NoDevice)?;
            self.instance = gpu::instance(next);
        };
        let gpu = self.gpu.as_ref().expect("opened above");
        let format = surface
            .get_capabilities(&gpu.adapter)
            .formats
            .into_iter()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Rgba8Unorm
                        | wgpu::TextureFormat::Bgra8Unorm
                )
            })
            .ok_or(Error::SurfaceFormat)?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width,
            height: size.height,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: Vec::new(),
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        if size.width > 0 && size.height > 0 {
            surface.configure(&gpu.device, &config);
        }
        if let Some(startup) = startup.as_deref_mut() {
            startup.mark("device");
        }
        if self.pipeline_cache.is_none() {
            let cache = PipelineCache::load(gpu);
            if let Some(startup) = startup {
                let info = gpu.adapter.get_info();
                startup.device(format!(
                    "{:?} on {}, {}",
                    info.backend,
                    info.name,
                    cache.describe()
                ));
            }
            self.pipeline_cache = Some(cache);
        }
        self.surface = Some(WindowSurface {
            blitter: wgpu::util::TextureBlitter::new(
                &gpu.device,
                format,
            ),
            surface,
            config,
        });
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
        let (Some(gpu), Some(surface)) =
            (&self.gpu, &mut self.surface)
        else {
            return Ok(false);
        };
        if surface.config.width != frame.width
            || surface.config.height != frame.height
        {
            surface.config.width = frame.width;
            surface.config.height = frame.height;
            surface.surface.configure(&gpu.device, &surface.config);
        }
        let texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                surface
                    .surface
                    .configure(&gpu.device, &surface.config);
                texture
            }
            wgpu::CurrentSurfaceTexture::Outdated
            | wgpu::CurrentSurfaceTexture::Lost => {
                surface
                    .surface
                    .configure(&gpu.device, &surface.config);
                return Ok(false);
            }
            _ => return Ok(false),
        };

        let drawer = drawer(&frame);
        let (width, height) = (frame.width, frame.height);
        let target = fit_target(
            &mut self.target,
            &gpu.device,
            width,
            height,
            needs_storage(drawer),
        );
        let cache = self
            .pipeline_cache
            .as_ref()
            .and_then(PipelineCache::handle);
        let mut encoder = gpu.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor::default(),
        );
        match drawer {
            #[cfg(feature = "vello")]
            Drawer::Vello => {
                use scenery_render_vello::Recorder;

                if !frame.scene_painted {
                    frame
                        .list
                        .replay(&mut Recorder::new(frame.scene));
                }
                frame.overlay.replay(&mut Recorder::new(frame.scene));
                let vello = match &mut self.vello {
                    Some(vello) => vello,
                    None => {
                        let vello = vello::Renderer::new(
                            &gpu.device,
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
                    &gpu.device,
                    &gpu.queue,
                    frame.scene,
                    &target.view,
                    &vello::RenderParams {
                        base_color: frame.background,
                        width,
                        height,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )?;
            }
            #[cfg(feature = "wgpu")]
            Drawer::Wgpu => {
                let renderer = self.wgpu.get_or_insert_with(|| {
                    self.unstored = true;
                    scenery_render_wgpu::Renderer::new(
                        &gpu.device,
                        cache.as_ref(),
                    )
                });
                renderer.render(
                    &gpu.device,
                    &gpu.queue,
                    scenery_render_wgpu::Frame {
                        list: frame.list,
                        background: frame.background,
                        overlay: Some(frame.overlay),
                    },
                    scenery_render_wgpu::Target {
                        view: &target.view,
                        width,
                        height,
                    },
                )?;
            }
            #[cfg(feature = "vello_gpu")]
            Drawer::VelloGpu => {
                let size = |pixels: u32| {
                    u16::try_from(pixels).map_err(|_| {
                        Error::FrameTooLarge(width, height)
                    })
                };
                let (w, h) = (size(width)?, size(height)?);
                let renderer =
                    self.vello_gpu.get_or_insert_with(|| {
                        self.unstored = true;
                        scenery_render_vello_gpu::Renderer::new(
                            &gpu.device,
                            &gpu.queue,
                            FRAME_FORMAT,
                            w,
                            h,
                            cache.as_ref(),
                        )
                    });
                if (renderer.width(), renderer.height()) == (w, h) {
                    renderer.reset();
                } else {
                    renderer.resize(w, h);
                }
                frame.list.replay(renderer);
                frame.overlay.replay(renderer);
                renderer.render(
                    &mut encoder,
                    &target.view,
                    Some(frame.background),
                )?;
            }
        }
        // Only classic Vello marks its own phase.
        let _ = startup;

        surface.blitter.copy(
            &gpu.device,
            &mut encoder,
            &target.view,
            &texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        gpu.queue.submit([encoder.finish()]);
        gpu.queue.present(texture);
        // Release what finished frames held. Without a poll, the bind
        // groups and texture views Vello makes each frame are never freed
        // and memory grows for as long as the movie plays. A `Poll`
        // doesn't wait, so it can't time out or miss a submission.
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        // Pipelines built for this frame are written once it's drawn.
        if std::mem::take(&mut self.unstored)
            && let Some(cache) = &mut self.pipeline_cache
        {
            cache.store();
        }
        Ok(true)
    }
}

/// Which renderer draws `frame`: Vello for content drawn with Vello
/// directly, otherwise the frame's backend.
fn drawer(frame: &PresentFrame<'_>) -> Drawer {
    #[cfg(feature = "vello")]
    if frame.scene_painted {
        return Drawer::Vello;
    }
    match frame.backend {
        #[cfg(feature = "vello")]
        Backend::Vello => Drawer::Vello,
        #[cfg(feature = "wgpu")]
        Backend::Wgpu => Drawer::Wgpu,
        #[cfg(feature = "vello_gpu")]
        Backend::VelloGpu => Drawer::VelloGpu,
    }
}

/// Whether `drawer` writes the frame from a compute shader, which needs a
/// storage texture: classic Vello does.
fn needs_storage(drawer: Drawer) -> bool {
    #[cfg(feature = "vello")]
    if drawer == Drawer::Vello {
        return true;
    }
    let _ = drawer;
    false
}

/// The target in `slot`, made or remade at `width` × `height`, with
/// storage usage if `storage`.
fn fit_target<'slot>(
    slot: &'slot mut Option<Target>,
    device: &wgpu::Device,
    width: u32,
    height: u32,
    storage: bool,
) -> &'slot Target {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT
        | wgpu::TextureUsages::TEXTURE_BINDING;
    if storage {
        usage |= wgpu::TextureUsages::STORAGE_BINDING;
    }
    let fits = slot.as_ref().is_some_and(|target| {
        target.texture.width() == width
            && target.texture.height() == height
            && target.texture.usage().contains(usage)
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
                format: FRAME_FORMAT,
                usage,
                view_formats: &[],
            });
        let view = texture.create_view(&Default::default());
        *slot = Some(Target { texture, view });
    }
    slot.as_ref().expect("made above when missing")
}
