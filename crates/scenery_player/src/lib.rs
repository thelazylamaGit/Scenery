//! A native window that plays a [`Movie`] with Vello and adds play/pause
//! and scrubbing controls. Any animation system can provide the movie.
//!
//! ```no_run
//! use std::time::Duration;
//! use scenery_player::Window;
//! use scenery_render::{Movie, Paint, Sink, View};
//! use vello::kurbo::{Affine, Circle};
//! use vello::peniko::Color;
//!
//! /// A dot moving right for a second.
//! struct Dot;
//!
//! impl Movie for Dot {
//!     fn duration(&self) -> Duration {
//!         Duration::from_secs(1)
//!     }
//!     fn background(&self) -> Color {
//!         Color::BLACK
//!     }
//!     fn paint(&mut self, time: Duration, view: View, sink: &mut impl Sink) {
//!         let x = 200.0 * time.as_secs_f64();
//!         let place = view.screen_transform(Affine::translate((x, 0.0)));
//!         let fill = Paint { fill: Some(Color::WHITE.into()), stroke: None };
//!         sink.circle(place, Circle::new((0.0, 0.0), 20.0), fill);
//!     }
//! }
//!
//! Window::new("Moving dot", (800.0, 450.0)).run(Dot)?;
//! # Ok::<(), scenery_player::Error>(())
//! ```
//!
//! For custom drawing without a timeline, implement [`VelloDemo`] and run
//! it with [`VelloWinitApp`].
#![warn(missing_docs)]
use scenery_render::{DisplayList, Movie, View};
use scenery_render_vello::Recorder;
use std::error::Error as StdError;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vello::kurbo::Size;
use vello::peniko::Color;
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use vello::{
    AaConfig, RenderParams, Renderer, RendererOptions, Scene,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window as WinitWindow;

#[cfg(feature = "audio")]
pub mod audio;
mod gpu;
pub mod labels;
pub mod playback;
mod timing;
pub use gpu::PIPELINE_CACHE_VARIABLE;
use gpu::PipelineCache;
use playback::PlaybackControls;
pub use playback::{
    Playback, PlaybackConfig, PlaybackMode, PlaybackState,
};
pub use timing::STARTUP_TIMING_VARIABLE;
use timing::StartupTiming;

/// A preview window for a [`Movie`]. Playback runs for the movie's
/// duration.
#[derive(Debug)]
pub struct Window {
    title: &'static str,
    canvas: Size,
    playback_mode: PlaybackMode,
    backend: Backend,
    #[cfg(feature = "audio")]
    score: Option<scenery_audio::Score>,
}

impl Window {
    /// A window titled `title` showing a `(width, height)` canvas, centred
    /// on the origin. The canvas is scaled to fit the window.
    ///
    /// # Panics
    ///
    /// If the width or height isn't finite and positive.
    pub fn new(
        title: &'static str,
        canvas: impl Into<(f64, f64)>,
    ) -> Self {
        let (width, height) = canvas.into();
        let canvas = Size::new(width, height);
        assert!(
            canvas.width.is_finite() && canvas.width > 0.0,
            "canvas width must be finite and positive, got {width}"
        );
        assert!(
            canvas.height.is_finite() && canvas.height > 0.0,
            "canvas height must be finite and positive, got {height}"
        );
        Self {
            title,
            canvas,
            playback_mode: PlaybackMode::Once,
            backend: Backend::default(),
            #[cfg(feature = "audio")]
            score: None,
        }
    }

    /// Play `score` through the default output device, in time with the
    /// movie. Sound plays while time moves forwards and stops on a pause,
    /// seek or reverse; resuming starts with the events after the new
    /// time. If the device can't be opened, the preview runs silently and
    /// says why on stderr.
    #[cfg(feature = "audio")]
    #[must_use]
    pub fn audio(mut self, score: scenery_audio::Score) -> Self {
        self.score = Some(score);
        self
    }

    /// Play once (the default), loop, ping-pong, or loop after an intro.
    #[must_use]
    pub fn playback_mode(mut self, mode: PlaybackMode) -> Self {
        self.playback_mode = mode;
        self
    }

    /// Draw with `backend` (wgpu by default).
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Open the window and play `movie` until the window is closed.
    ///
    /// # Errors
    ///
    /// If the event loop, window, GPU surface or renderer can't be
    /// created, or a frame can't be drawn.
    pub fn run(self, movie: impl Movie) -> Result<(), Error> {
        let event_loop = winit::event_loop::EventLoop::new()?;
        #[cfg(feature = "audio")]
        let audio = self.score.and_then(|score| {
            audio::AudioSync::open(score, self.playback_mode)
                .unwrap_or_else(|error| {
                    eprintln!("playing without sound: {error}");
                    None
                })
        });
        let mut app = VelloWinitApp::new(MovieDemo {
            movie,
            title: self.title,
            canvas: self.canvas,
            viewport: self.canvas,
            playback_mode: self.playback_mode,
        });
        app.backend = self.backend;
        #[cfg(feature = "audio")]
        {
            app.audio = audio;
        }
        event_loop.run_app(&mut app)?;
        app.take_error().map_or(Ok(()), Err)
    }
}

/// Why the player stopped before its window was closed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The windowing event loop couldn't start, or failed.
    EventLoop(winit::error::EventLoopError),
    /// The window couldn't be created.
    Window(winit::error::OsError),
    /// Vello couldn't create the GPU surface or its renderer, or draw a
    /// frame.
    Vello(vello::Error),
    /// The wgpu backend couldn't draw a frame.
    Render(scenery_render_wgpu::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EventLoop(_) => "the window's event loop failed",
            Self::Window(_) => "could not create the window",
            Self::Vello(_) => "vello failed",
            Self::Render(_) => "could not draw a frame",
        })
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::EventLoop(error) => Some(error),
            Self::Window(error) => Some(error),
            Self::Vello(error) => Some(error),
            Self::Render(error) => Some(error),
        }
    }
}

impl From<winit::error::EventLoopError> for Error {
    fn from(error: winit::error::EventLoopError) -> Self {
        Self::EventLoop(error)
    }
}
impl From<winit::error::OsError> for Error {
    fn from(error: winit::error::OsError) -> Self {
        Self::Window(error)
    }
}
impl From<vello::Error> for Error {
    fn from(error: vello::Error) -> Self {
        Self::Vello(error)
    }
}
impl From<scenery_render_wgpu::Error> for Error {
    fn from(error: scenery_render_wgpu::Error) -> Self {
        Self::Render(error)
    }
}

struct MovieDemo<M> {
    movie: M,
    title: &'static str,
    canvas: Size,
    viewport: Size,
    playback_mode: PlaybackMode,
}

impl<M: Movie> VelloDemo for MovieDemo<M> {
    fn window_title(&self) -> &'static str {
        self.title
    }
    fn initial_logical_size(&self) -> (f64, f64) {
        (self.canvas.width, self.canvas.height)
    }
    fn size_changed(&mut self, size: Size) {
        self.viewport = size;
    }
    fn playback_config(&self) -> PlaybackConfig {
        PlaybackConfig::new(self.movie.duration())
            .with_mode(self.playback_mode)
    }
    fn background(&self) -> Color {
        self.movie.background()
    }
    fn rebuild_scene(
        &mut self,
        scene: &mut Scene,
        dpi: f64,
        playback: PlaybackState,
    ) {
        let view = self.view(dpi);
        self.movie.paint(
            playback.time,
            view,
            &mut Recorder::new(scene),
        );
    }
    fn paint_list(
        &mut self,
        list: &mut DisplayList,
        dpi: f64,
        playback: PlaybackState,
    ) -> bool {
        let view = self.view(dpi);
        self.movie.paint(playback.time, view, list);
        true
    }
}

impl<M> MovieDemo<M> {
    fn view(&self, dpi: f64) -> View {
        View {
            viewport: self.viewport,
            canvas: self.canvas,
            scale_factor: dpi,
        }
    }
}

/// Which renderer draws the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backend {
    /// Everything through Vello.
    Vello,
    /// Simple shapes with `scenery_render_wgpu`'s instanced pipeline,
    /// everything else through Vello.
    #[default]
    Wgpu,
}

/// Custom content for the preview window, drawn directly with Vello from
/// the playback state. [`Window`] uses this to show a compiled scene;
/// implement it for drawing that doesn't use one.
pub trait VelloDemo {
    /// The window's title.
    fn window_title(&self) -> &'static str;
    /// The drawing area's starting size in logical pixels; the window
    /// adds room for the controls below it.
    fn initial_logical_size(&self) -> (f64, f64);
    /// The colour the frame is cleared to. Read after `rebuild_scene`, so
    /// it can change with the animation.
    fn background(&self) -> Color {
        Color::from_rgb8(28, 28, 46)
    }
    /// The drawing area (above the controls) changed to `size`, in logical
    /// pixels.
    fn size_changed(&mut self, size: Size);
    /// How long playback runs and what happens at the end. Defaults to
    /// 30 seconds, played once.
    fn playback_config(&self) -> PlaybackConfig {
        PlaybackConfig::new(Duration::from_secs(30))
    }
    /// Draw the frame for `playback.time` into `scene` (already cleared).
    /// Called for playback and seeking alike, so draw from the time rather
    /// than from the previous frame.
    fn rebuild_scene(
        &mut self,
        scene: &mut Scene,
        scale_factor: f64,
        playback: PlaybackState,
    );

    /// Handle a window event the controls didn't use. Cursor positions are
    /// in physical pixels; divide by `scale_factor` for logical ones.
    /// Return `true` if the event changed what the demo draws, so the
    /// window redraws; it otherwise redraws only for playback and window
    /// changes.
    fn window_event(
        &mut self,
        _event: &WindowEvent,
        _scale_factor: f64,
    ) -> bool {
        false
    }

    /// Paint the frame for `playback.time` into `list` (already cleared),
    /// for the wgpu backend, and return `true`. The default paints nothing
    /// and returns `false`; such a demo is drawn by `rebuild_scene` alone
    /// with either backend.
    fn paint_list(
        &mut self,
        _list: &mut DisplayList,
        _scale_factor: f64,
        _playback: PlaybackState,
    ) -> bool {
        false
    }
}

/// The preview application: runs a [`VelloDemo`] in a window with
/// playback controls. Pass it to winit's `EventLoop::run_app`, then check
/// [`take_error`](Self::take_error): on a failure the app stops the event
/// loop and keeps the error there.
pub struct VelloWinitApp<'s, D: VelloDemo> {
    /// Vello's GPU devices and surfaces.
    context: RenderContext,
    /// Vello's renderer, created when the window first appears.
    renderer: Option<Renderer>,
    /// The window and its surface, while it exists.
    state: RenderState<'s>,
    /// The frame being drawn, rebuilt each frame.
    scene: Scene,
    /// The content being shown.
    demo: D,
    /// Which renderer draws the frames.
    backend: Backend,
    /// The wgpu backend's state, made when it first draws.
    shapes: Option<WgpuState>,
    /// The frame's display list, for the wgpu backend.
    frame_list: DisplayList,
    /// The playback controls, drawn over `frame_list`.
    overlay: DisplayList,
    controls: PlaybackControls,
    last_frame: Instant,
    /// Hidden behind other windows. Not every platform reports this.
    occluded: bool,
    /// The first failure, which stopped the event loop.
    failed: Option<Error>,
    /// The startup report, until the first frame is shown.
    startup: Option<StartupTiming>,
    /// The backends to try if those of `context` find no device.
    fallbacks: std::vec::IntoIter<wgpu::Backends>,
    /// The pipeline cache Vello's and the wgpu backend's pipelines are
    /// built with, until it's written after the first frame.
    pipeline_cache: Option<PipelineCache>,
    /// The scene's sound, driven by the clock; see [`Window::audio`].
    #[cfg(feature = "audio")]
    audio: Option<audio::AudioSync>,
}

/// The wgpu backend's renderer, and the texture it draws into before the
/// frame is copied to the window: both the shape pipeline and Vello draw
/// into it, which the surface's own target doesn't allow.
struct WgpuState {
    renderer: scenery_render_wgpu::Renderer,
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl WgpuState {
    fn new(
        device: &wgpu::Device,
        cache: Option<&wgpu::PipelineCache>,
    ) -> Self {
        Self {
            renderer: scenery_render_wgpu::Renderer::new(
                device, cache,
            ),
            target: None,
        }
    }

    /// Makes or remakes the target at `width` × `height`.
    fn fit_target(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) {
        let fits =
            self.target.as_ref().is_some_and(|(texture, _)| {
                texture.width() == width && texture.height() == height
            });
        if fits {
            return;
        }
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
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
        let view = texture.create_view(&Default::default());
        self.target = Some((texture, view));
    }
}

impl<D: VelloDemo> fmt::Debug for VelloWinitApp<'_, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VelloWinitApp")
            .field("backend", &self.backend)
            .field("playback", &self.controls.clock.state())
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// Whether the app has a window to draw to.
enum RenderState<'s> {
    /// No surface; holds the window to reuse on resume, if one was made.
    Suspended(Option<Arc<WinitWindow>>),
    /// Drawing to `window` through `surface`.
    Active {
        /// The GPU surface.
        surface: Box<RenderSurface<'s>>,
        /// The window.
        window: Arc<WinitWindow>,
    },
}

impl<'s, D: VelloDemo> VelloWinitApp<'s, D> {
    /// An app showing `demo`; the window opens when the event loop starts.
    pub fn new(demo: D) -> Self {
        let controls = PlaybackControls::new(demo.playback_config());
        let mut startup = StartupTiming::from_env();
        let mut fallbacks = gpu::backend_tiers().into_iter();
        let first =
            fallbacks.next().unwrap_or(wgpu::Backends::empty());
        let context = gpu::render_context(first);
        if let Some(startup) = &mut startup {
            startup.mark("instance");
        }
        Self {
            context,
            renderer: None,
            state: RenderState::Suspended(None),
            scene: Scene::new(),
            demo,
            backend: Backend::default(),
            shapes: None,
            frame_list: DisplayList::new(),
            overlay: DisplayList::new(),
            controls,
            last_frame: Instant::now(),
            occluded: false,
            failed: None,
            startup,
            fallbacks,
            pipeline_cache: None,
            #[cfg(feature = "audio")]
            audio: None,
        }
    }

    /// Why the app stopped the event loop, if it failed: the window, GPU
    /// surface or renderer couldn't be created, or a frame couldn't be
    /// drawn. `None` if the window was closed normally.
    pub fn take_error(&mut self) -> Option<Error> {
        self.failed.take()
    }

    /// Stops the event loop with `error`, keeping only the first failure.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Error) {
        self.failed.get_or_insert(error);
        event_loop.exit();
    }

    fn request_redraw(&self) {
        if let RenderState::Active { window, .. } = &self.state {
            window.request_redraw();
        }
    }

    /// Whether to keep drawing frames: only while time moves and the
    /// window is visible. Otherwise the host waits for a change.
    fn animating(&self) -> bool {
        let RenderState::Active { window, .. } = &self.state else {
            return false;
        };
        let size = window.inner_size();
        self.controls.clock.state().playing
            && !self.occluded
            && size.width > 0
            && size.height > 0
    }

    fn tick_playback(&mut self) {
        let now = Instant::now();
        #[cfg(feature = "audio")]
        let before = self.controls.clock.state();
        self.controls
            .clock
            .advance(now.duration_since(self.last_frame));
        self.last_frame = now;
        #[cfg(feature = "audio")]
        if let Some(audio) = &mut self.audio {
            audio.update(before, self.controls.clock.state());
        }
    }

    fn render(&mut self) -> Result<(), Error> {
        self.tick_playback();
        let RenderState::Active { surface, window } = &mut self.state
        else {
            return Ok(());
        };

        self.scene.reset();

        let size = window.inner_size();
        let scale_factor = window.scale_factor();

        if size.width == 0 || size.height == 0 {
            return Ok(());
        }

        if surface.config.width != size.width
            || surface.config.height != size.height
        {
            self.context.resize_surface(
                surface,
                size.width,
                size.height,
            );
        }

        let playback = self.controls.clock.state();
        self.frame_list.clear();
        // The wgpu backend draws a demo's display list, when it paints
        // one; a demo drawn only into a Vello scene is drawn by Vello.
        let listed = self.backend == Backend::Wgpu
            && self.demo.paint_list(
                &mut self.frame_list,
                scale_factor,
                playback,
            );
        if !listed {
            self.demo.rebuild_scene(
                &mut self.scene,
                scale_factor,
                playback,
            );
        }
        let window_size = Size::new(
            size.width as f64 / scale_factor,
            size.height as f64 / scale_factor,
        );
        self.overlay.clear();
        if listed {
            self.controls.draw(
                &mut self.overlay,
                scale_factor,
                window_size,
            );
        } else {
            self.controls.draw(
                &mut Recorder::new(&mut self.scene),
                scale_factor,
                window_size,
            );
        }

        let dev = &self.context.devices[surface.dev_id];
        let texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(surface_texture) => {
                surface_texture
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(
                surface_texture,
            ) => {
                self.context.resize_surface(
                    surface,
                    size.width,
                    size.height,
                );
                surface_texture
            }
            wgpu::CurrentSurfaceTexture::Outdated
            | wgpu::CurrentSurfaceTexture::Lost => {
                self.context.resize_surface(
                    surface,
                    size.width,
                    size.height,
                );
                return Ok(());
            }
            _ => return Ok(()),
        };

        let (width, height) =
            (surface.config.width, surface.config.height);
        let background = self.demo.background();
        let vello = self.renderer.as_mut().expect(
            "the renderer is created when the window resumes",
        );
        let drawn = if !listed {
            vello.render_to_texture(
                &dev.device,
                &dev.queue,
                &self.scene,
                &surface.target_view,
                &RenderParams {
                    base_color: background,
                    width,
                    height,
                    antialiasing_method: AaConfig::Area,
                },
            )?;
            &surface.target_view
        } else {
            // Made in the first frame, so its pipelines are in the
            // cache written after it.
            let cache = self
                .pipeline_cache
                .as_ref()
                .and_then(PipelineCache::handle);
            let shapes = self.shapes.get_or_insert_with(|| {
                WgpuState::new(&dev.device, cache.as_ref())
            });
            shapes.fit_target(&dev.device, width, height);
            let WgpuState { renderer, target } = shapes;
            let (_, view) =
                target.as_ref().expect("fitted to the surface above");
            renderer.render(
                &dev.device,
                &dev.queue,
                vello,
                scenery_render_wgpu::Frame {
                    list: &self.frame_list,
                    background,
                    overlay: Some(&self.overlay),
                },
                scenery_render_wgpu::Target {
                    view,
                    width,
                    height,
                },
            )?;
            view
        };

        let mut enc = dev.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor { label: None },
        );
        surface.blitter.copy(
            &dev.device,
            &mut enc,
            drawn,
            &texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
        );
        dev.queue.submit([enc.finish()]);
        dev.queue.present(texture);
        // Release what finished frames held. Without a poll, the bind
        // groups and texture views Vello makes each frame are never freed
        // and memory grows for as long as the movie plays. A `Poll`
        // doesn't wait, so it can't time out or miss a submission.
        let _ = dev.device.poll(wgpu::PollType::Poll);
        if let Some(startup) = self.startup.take() {
            startup.finish();
        }
        if let Some(mut cache) = self.pipeline_cache.take() {
            cache.store();
        }
        Ok(())
    }

    fn handle_resize(
        &mut self,
        scale_factor: f64,
        size: PhysicalSize<u32>,
    ) {
        let logical_width = size.width as f64 / scale_factor;
        let logical_height = size.height as f64 / scale_factor;
        self.demo.size_changed(Size::new(
            logical_width,
            (logical_height - PlaybackControls::HEIGHT).max(0.0),
        ));
        self.controls.resized();
        self.last_frame = Instant::now();
    }
}

impl<D: VelloDemo> VelloWinitApp<'_, D> {
    /// Opens the window, or reuses the one kept while suspended, and
    /// makes its GPU surface and, the first time, the renderer.
    fn open(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Result<(), Error> {
        let RenderState::Suspended(cached_window) = &mut self.state
        else {
            return Ok(());
        };

        let window = match cached_window.take() {
            Some(window) => window,
            None => {
                let (w, h) = self.demo.initial_logical_size();
                let attr = WinitWindow::default_attributes()
                    .with_inner_size(LogicalSize::new(
                        w,
                        h + PlaybackControls::HEIGHT,
                    ))
                    .with_title(self.demo.window_title());
                Arc::new(event_loop.create_window(attr)?)
            }
        };
        if let Some(startup) = &mut self.startup {
            startup.mark("window");
        }

        self.handle_resize(
            window.scale_factor(),
            window.inner_size(),
        );

        let size = window.inner_size();
        let surface = loop {
            let surface_future = self.context.create_surface(
                window.clone(),
                size.width,
                size.height,
                wgpu::PresentMode::AutoVsync,
            );
            match pollster::block_on(surface_future) {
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

        let device_handle = &self.context.devices[surface.dev_id];
        surface
            .surface
            .configure(&device_handle.device, &surface.config);
        if let Some(startup) = &mut self.startup {
            startup.mark("device");
        }

        if self.renderer.is_none() {
            let cache = PipelineCache::load(device_handle);
            if let Some(startup) = &mut self.startup {
                let info = device_handle.adapter().get_info();
                startup.device(format!(
                    "{:?} on {}, {}",
                    info.backend,
                    info.name,
                    cache.describe()
                ));
            }
            let pipeline_cache = cache.handle();
            self.pipeline_cache = Some(cache);
            self.renderer = Some(Renderer::new(
                &device_handle.device,
                RendererOptions {
                    use_cpu: false,
                    antialiasing_support: vello::AaSupport::area_only(
                    ),
                    // Vello's own choice of threads, so its pipelines
                    // compile side by side.
                    num_init_threads: None,
                    pipeline_cache,
                },
            )?);
            if let Some(startup) = &mut self.startup {
                startup.mark("Vello pipelines");
            }
        }

        self.state = RenderState::Active {
            surface: Box::new(surface),
            window,
        };
        self.last_frame = Instant::now();
        self.request_redraw();
        Ok(())
    }
}

impl<D: VelloDemo> ApplicationHandler for VelloWinitApp<'_, D> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.open(event_loop) {
            self.fail(event_loop, error);
        }
    }

    fn suspended(&mut self, _el: &ActiveEventLoop) {
        self.controls.clock.pause();
        self.controls.resized();
        if let RenderState::Active { window, .. } = &self.state {
            self.state = RenderState::Suspended(Some(window.clone()));
        }
    }

    fn window_event(
        &mut self,
        el: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        // Events can still arrive between a failure and the loop stopping.
        if self.failed.is_some() {
            return;
        }
        if let WindowEvent::RedrawRequested = event {
            if let Err(error) = self.render() {
                self.fail(el, error);
                return;
            }
            // Keep the frame loop going only while playing; vsync paces it.
            if self.animating() {
                self.request_redraw();
            }
            return;
        }
        self.tick_playback();
        let before = self.controls.clock.state();
        let mut redraw = false;
        if let RenderState::Active { window, .. } = &self.state {
            let scale = window.scale_factor();
            let size = window.inner_size();
            let consumed = self.controls.handle_event(
                &event,
                scale,
                Size::new(
                    size.width as f64 / scale,
                    size.height as f64 / scale,
                ),
            );
            if !consumed {
                redraw = self.demo.window_event(&event, scale);
            }
        }
        // A seek, play/pause or loss of focus changes the picture.
        redraw |= self.controls.clock.state() != before;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                let RenderState::Active { window, .. } = &self.state
                else {
                    return;
                };
                let scale_factor = window.scale_factor();
                self.handle_resize(scale_factor, size);
                // Draw now for smooth resizing; the request also restarts
                // the frame loop after the window is restored.
                if let Err(error) = self.render() {
                    self.fail(el, error);
                    return;
                }
                redraw = true;
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor, ..
            } => {
                if let RenderState::Active { window, .. } =
                    &self.state
                {
                    self.handle_resize(
                        scale_factor,
                        window.inner_size(),
                    );
                }
                redraw = true;
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                redraw |= !occluded;
            }
            _ => {}
        }
        if redraw {
            self.request_redraw();
        }
    }
}
