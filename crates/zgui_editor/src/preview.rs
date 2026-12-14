//! The scene preview: a zgui surface the sampled animation is drawn into,
//! simple shapes instanced and the rest with the Vello renderer zgui
//! already keeps for its device.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use scenery_render::{DisplayList, Movie, View};
use scenery_render_wgpu::{Frame, Renderer, Target};
use vello::kurbo::Size;
use zgui::surface::{SurfaceRenderCx, SurfaceRenderer, wgpu};

/// Draws the movie at the time the editor asks for. zgui calls it on
/// the first frame, after a resize, and each time the clock invalidates the
/// surface.
pub(crate) struct Preview<M> {
    movie: M,
    canvas: Size,
    /// The time to show, written by the editor's clock and controls.
    wanted: Rc<Cell<Duration>>,
    /// The frame painted for the renderer, kept to reuse its allocations.
    list: DisplayList,
    /// Made on the first frame, when the device is known.
    renderer: Option<Renderer>,
    /// Whether a failure to draw has been reported, so a device that can't
    /// run Vello says so once rather than every frame.
    reported: bool,
}

impl<M> Preview<M> {
    pub(crate) fn new(
        movie: M,
        canvas: Size,
        wanted: Rc<Cell<Duration>>,
    ) -> Self {
        Self {
            movie,
            canvas,
            wanted,
            list: DisplayList::new(),
            renderer: None,
            reported: false,
        }
    }
}

impl<M: Movie + 'static> SurfaceRenderer for Preview<M> {
    fn render(&mut self, cx: &mut SurfaceRenderCx<'_>) {
        let scale = f64::from(cx.scale);
        let viewport = Size::new(
            f64::from(cx.size.width) / scale,
            f64::from(cx.size.height) / scale,
        );
        self.list.clear();
        let view = View {
            viewport,
            canvas: self.canvas,
            scale_factor: scale,
        };
        self.movie.paint(self.wanted.get(), view, &mut self.list);
        let renderer = self.renderer.get_or_insert_with(|| {
            Renderer::new(cx.device, cx.pipeline_cache().as_ref())
        });
        let drawn = cx.with_vello(|vello| {
            renderer.render(
                cx.device,
                cx.queue,
                vello,
                Frame {
                    list: &self.list,
                    background: self.movie.background(),
                    overlay: None,
                },
                Target {
                    view: cx.view,
                    width: cx.size.width,
                    height: cx.size.height,
                },
            )
        });
        let error = match drawn {
            Ok(Ok(())) => return,
            Ok(Err(error)) => error.to_string(),
            Err(error) => error.to_string(),
        };
        if !std::mem::replace(&mut self.reported, true) {
            eprintln!("the preview can't be drawn: {error}");
        }
    }

    fn usage(&self) -> wgpu::TextureUsages {
        // Vello's compute passes write the texture directly; zgui already
        // gives it the render-attachment usage the shape pass draws with.
        wgpu::TextureUsages::STORAGE_BINDING
    }
}
