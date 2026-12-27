//! The scene preview: a zgui surface the sampled animation is drawn into,
//! simple shapes instanced and the rest with `vello_gpu`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use scenery_render::{DisplayList, Movie, View};
use scenery_render_wgpu::{Frame, Renderer, Target};
use vello::kurbo::Size;
use zgui::surface::{SurfaceRenderCx, SurfaceRenderer};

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
    /// Whether a failure to draw has been reported, so a frame that can't
    /// be drawn says so once rather than every frame.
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
        // zgui asks only once something has to be drawn.
        let _ = self.movie.update(self.wanted.get());
        self.movie.paint(view, &mut self.list);
        let renderer = self.renderer.get_or_insert_with(|| {
            Renderer::new(cx.device, cx.pipeline_cache().as_ref())
        });
        let drawn = renderer.render(
            cx.device,
            cx.queue,
            Frame {
                list: &self.list,
                background: self.movie.background(),
            },
            Target {
                view: cx.view,
                width: cx.size.width,
                height: cx.size.height,
            },
        );
        if let Err(error) = drawn
            && !std::mem::replace(&mut self.reported, true)
        {
            eprintln!("the preview can't be drawn: {error}");
        }
    }
}
