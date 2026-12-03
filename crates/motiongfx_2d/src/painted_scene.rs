//! A compiled scene with the painter that draws it, for Scenery's players.
use crate::{CompiledScene, Painter};
use scenery_render::{Movie, Sink, View};
use std::time::Duration;

/// A compiled scene and the [`Painter`] that draws it: what a Scenery
/// player or editor shows. Register extra fonts on the painter first.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use motiongfx_2d::prelude::*;
/// use motiongfx_2d::{PaintedScene, Painter};
/// use scenery_render::{DisplayList, Movie, View};
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let animation = scene.compile([dot.position_x().to(100.0).over(ms(500))]);
/// let mut movie = PaintedScene::new(animation, Painter::default());
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// movie.paint(ms(250), view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug)]
pub struct PaintedScene {
    animation: CompiledScene,
    painter: Painter,
}

impl PaintedScene {
    /// Shows `animation`, drawn by `painter`.
    #[must_use]
    pub fn new(animation: CompiledScene, painter: Painter) -> Self {
        Self { animation, painter }
    }
}

impl Movie for PaintedScene {
    fn duration(&self) -> Duration {
        self.animation.duration()
    }

    fn background(&self) -> peniko::Color {
        *self.animation.background()
    }

    fn paint(
        &mut self,
        time: Duration,
        view: View,
        sink: &mut impl Sink,
    ) {
        self.animation.sample(time);
        self.painter.paint(&self.animation, view, sink);
    }
}
