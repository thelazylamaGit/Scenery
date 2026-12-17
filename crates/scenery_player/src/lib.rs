//! A native window that plays a [`Movie`] and adds play/pause and
//! scrubbing controls. Any animation system can provide the movie, and any
//! `scenery_render` backend can draw it, on the GPU or the CPU: each is a
//! feature (see [`Backend`]).
//!
//! ```no_run
//! use std::time::Duration;
//! use scenery_player::Window;
//! use scenery_render::{Movie, Paint, Sink, View};
//! use kurbo::{Affine, Circle};
//! use peniko::Color;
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
#![warn(missing_docs)]
use std::error::Error as StdError;
use std::fmt;

use kurbo::Size;
use peniko::Color;
use scenery_render::{DisplayList, Movie, View};

#[cfg(not(any(
    feature = "wgpu",
    feature = "vello",
    feature = "vello_gpu",
    feature = "vello_cpu"
)))]
compile_error!(
    "scenery_player needs a backend: enable `wgpu`, `vello`, `vello_gpu` \
     or `vello_cpu`"
);

mod app;
#[cfg(feature = "audio")]
pub mod audio;
#[cfg(gpu)]
mod gpu;
pub mod labels;
pub mod playback;
mod present;
mod timing;

use app::{App, Content};
#[cfg(gpu)]
pub use gpu::PIPELINE_CACHE_VARIABLE;
pub use playback::{
    Playback, PlaybackConfig, PlaybackMode, PlaybackState,
};
pub use timing::STARTUP_TIMING_VARIABLE;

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

    /// Draw with `backend` (see [`Backend::default`]).
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Open the window and play `movie` until the window is closed.
    ///
    /// # Errors
    ///
    /// If the event loop, window, surface or renderer can't be created,
    /// or a frame can't be drawn.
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
        let mut app = App::new(
            MovieContent {
                movie,
                title: self.title,
                canvas: self.canvas,
                viewport: self.canvas,
                playback_mode: self.playback_mode,
            },
            self.backend,
        );
        #[cfg(feature = "audio")]
        {
            app.audio = audio;
        }
        event_loop.run_app(&mut app)?;
        app.failed.map_or(Ok(()), Err)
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
    /// The window's GPU surface couldn't be created.
    #[cfg(gpu)]
    Surface(wgpu::CreateSurfaceError),
    /// No GPU adapter could draw to the window, or none could open a
    /// device.
    #[cfg(gpu)]
    NoDevice,
    /// The window's surface offers neither `Rgba8Unorm` nor `Bgra8Unorm`,
    /// the formats frames are copied to it in.
    #[cfg(gpu)]
    SurfaceFormat,
    /// The window is wider or taller than the renderer can draw, in
    /// physical pixels.
    FrameTooLarge(u32, u32),
    /// Classic Vello couldn't create its renderer or draw a frame.
    #[cfg(feature = "vello")]
    Vello(vello::Error),
    /// The wgpu backend couldn't draw a frame.
    #[cfg(feature = "wgpu")]
    Render(scenery_render_wgpu::Error),
    /// `vello_gpu` couldn't draw a frame.
    #[cfg(feature = "vello_gpu")]
    VelloGpu(scenery_render_vello_gpu::RenderError),
    /// The window's pixel buffer, for frames drawn on the CPU, couldn't
    /// be made, resized or shown.
    #[cfg(feature = "vello_cpu")]
    CpuSurface(softbuffer::SoftBufferError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(_) => {
                f.write_str("the window's event loop failed")
            }
            Self::Window(_) => f.write_str("could not create the window"),
            #[cfg(gpu)]
            Self::Surface(_) => {
                f.write_str("could not create the window's GPU surface")
            }
            #[cfg(gpu)]
            Self::NoDevice => {
                f.write_str("no GPU adapter can draw to the window")
            }
            #[cfg(gpu)]
            Self::SurfaceFormat => f.write_str(
                "the window's surface offers no RGBA8 or BGRA8 format",
            ),
            Self::FrameTooLarge(width, height) => write!(
                f,
                "the window, {width}x{height} pixels, is too large to draw"
            ),
            #[cfg(feature = "vello")]
            Self::Vello(_) => f.write_str("vello failed"),
            #[cfg(feature = "wgpu")]
            Self::Render(_) => f.write_str("could not draw a frame"),
            #[cfg(feature = "vello_gpu")]
            Self::VelloGpu(_) => f.write_str("vello_gpu failed"),
            #[cfg(feature = "vello_cpu")]
            Self::CpuSurface(_) => {
                f.write_str("could not show the frame in the window")
            }
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::EventLoop(error) => Some(error),
            Self::Window(error) => Some(error),
            #[cfg(gpu)]
            Self::Surface(error) => Some(error),
            #[cfg(gpu)]
            Self::NoDevice | Self::SurfaceFormat => None,
            Self::FrameTooLarge(..) => None,
            #[cfg(feature = "vello")]
            Self::Vello(error) => Some(error),
            #[cfg(feature = "wgpu")]
            Self::Render(error) => Some(error),
            #[cfg(feature = "vello_gpu")]
            Self::VelloGpu(error) => Some(error),
            #[cfg(feature = "vello_cpu")]
            Self::CpuSurface(error) => Some(error),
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
#[cfg(gpu)]
impl From<wgpu::CreateSurfaceError> for Error {
    fn from(error: wgpu::CreateSurfaceError) -> Self {
        Self::Surface(error)
    }
}
#[cfg(feature = "vello_cpu")]
impl From<softbuffer::SoftBufferError> for Error {
    fn from(error: softbuffer::SoftBufferError) -> Self {
        Self::CpuSurface(error)
    }
}
#[cfg(feature = "vello")]
impl From<vello::Error> for Error {
    fn from(error: vello::Error) -> Self {
        Self::Vello(error)
    }
}
#[cfg(feature = "wgpu")]
impl From<scenery_render_wgpu::Error> for Error {
    fn from(error: scenery_render_wgpu::Error) -> Self {
        Self::Render(error)
    }
}
#[cfg(feature = "vello_gpu")]
impl From<scenery_render_vello_gpu::RenderError> for Error {
    fn from(error: scenery_render_vello_gpu::RenderError) -> Self {
        Self::VelloGpu(error)
    }
}

/// A [`Movie`] as the window's content, scaled from its canvas to the
/// drawing area.
struct MovieContent<M> {
    movie: M,
    title: &'static str,
    canvas: Size,
    viewport: Size,
    playback_mode: PlaybackMode,
}

impl<M: Movie> Content for MovieContent<M> {
    fn title(&self) -> &str {
        self.title
    }
    fn initial_logical_size(&self) -> (f64, f64) {
        (self.canvas.width, self.canvas.height)
    }
    fn background(&self) -> Color {
        self.movie.background()
    }
    fn size_changed(&mut self, size: Size) {
        self.viewport = size;
    }
    fn playback_config(&self) -> PlaybackConfig {
        PlaybackConfig::new(self.movie.duration())
            .with_mode(self.playback_mode)
    }
    fn paint(
        &mut self,
        list: &mut DisplayList,
        scale_factor: f64,
        playback: PlaybackState,
    ) {
        let view = View {
            viewport: self.viewport,
            canvas: self.canvas,
            scale_factor,
        };
        self.movie.paint(playback.time, view, list);
    }
}

/// Which `scenery_render` backend draws the preview. Each is there when
/// its feature of the same name is, so a build holds only the backends it
/// enables: one built with `vello_cpu` alone has no GPU code at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Simple shapes with `scenery_render_wgpu`'s instanced pipeline,
    /// everything else with `vello_gpu`.
    #[cfg(feature = "wgpu")]
    Wgpu,
    /// Everything with classic Vello, in compute shaders.
    #[cfg(feature = "vello")]
    Vello,
    /// Everything with `vello_gpu`.
    #[cfg(feature = "vello_gpu")]
    VelloGpu,
    /// Everything on the CPU with `vello_cpu`, shown through softbuffer:
    /// no GPU needed.
    #[cfg(feature = "vello_cpu")]
    VelloCpu,
}

impl Default for Backend {
    /// The first built of `Wgpu`, `VelloGpu`, `Vello` and `VelloCpu`:
    /// the one built, when there's one. Several can be built when crates
    /// in one build enable different ones.
    fn default() -> Self {
        #[cfg(feature = "wgpu")]
        return Self::Wgpu;
        #[cfg(all(not(feature = "wgpu"), feature = "vello_gpu"))]
        return Self::VelloGpu;
        #[cfg(all(
            not(feature = "wgpu"),
            not(feature = "vello_gpu"),
            feature = "vello"
        ))]
        return Self::Vello;
        #[cfg(not(gpu))]
        return Self::VelloCpu;
    }
}
