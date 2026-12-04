//! [`Painter`] and [`PaintedScene`]: drawing a sampled scene.
use super::Model2d;
use crate::CompiledScene;
use scenery_render::{Movie, Sink, View};
use std::time::Duration;

/// Paints a compiled 2D scene as last sampled, keeping what it can reuse
/// between frames (outlines and trimmed paths).
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::{Circle, Painter, Scene, Size};
/// use scenery_render::{DisplayList, View};
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let mut animation = scene.compile([dot.position_x().to(100.0)]);
/// animation.sample(ms(250));
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// Painter::default().paint(&mut animation, view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct Painter(scenery_2d::Painter);

impl Painter {
    /// Brings `animation`'s world up to date with its last sample (see
    /// [`scenery_2d::World::update`]), then sends it to `sink`, after
    /// whatever `sink` already holds.
    ///
    /// # Panics
    ///
    /// If the world holds an invalid shape; see
    /// [`scenery_2d::Painter::paint`].
    #[track_caller]
    pub fn paint<M: Model2d>(
        &mut self,
        animation: &mut CompiledScene<M>,
        view: View,
        sink: &mut impl Sink,
    ) {
        let world = animation.model_mut().canvas_mut();
        world.update();
        self.0.paint(world, view, sink);
    }
}

/// A compiled scene with the [`Painter`] that draws it: what a Scenery
/// player or editor shows.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::{Circle, PaintedScene, Scene, Size};
/// use scenery_render::{DisplayList, Movie, View};
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let animation = scene.compile([dot.position_x().to(100.0).over(ms(500))]);
/// let mut movie = PaintedScene::new(animation);
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// movie.paint(ms(250), view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug)]
pub struct PaintedScene {
    animation: super::CompiledScene,
    painter: Painter,
}

impl PaintedScene {
    /// Shows `animation`.
    #[must_use]
    pub fn new(animation: super::CompiledScene) -> Self {
        Self {
            animation,
            painter: Painter::default(),
        }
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
        self.painter.paint(&mut self.animation, view, sink);
    }
}
