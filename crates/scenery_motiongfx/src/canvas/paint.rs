//! [`Painter`] and [`PaintedScene`]: drawing a sampled scene.
use super::Model2d;
use crate::CompiledScene;
use scenery_render::{Changes, Movie, Sink, View};
use std::time::Duration;

/// Paints a compiled 2D scene as last sampled, keeping what it can reuse
/// between frames (outlines and trimmed paths).
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::{Circle, Painter, Scene, Size};
/// use scenery_motiongfx::Animate;
/// use scenery_render::{DisplayList, View};
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let mut compiled = scene.compile([dot.position_x().to(100.0)]);
/// compiled.sample(ms(250));
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// Painter::default().paint(&mut compiled, view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct Painter(scenery_2d::Painter);

impl Painter {
    /// Brings `compiled`'s world up to date with its last sample (see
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
        compiled: &mut CompiledScene<M>,
        view: View,
        sink: &mut impl Sink,
    ) {
        let world = compiled.model_mut().canvas_mut();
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
/// use scenery_motiongfx::Animate;
/// use scenery_render::{Changes, DisplayList, Movie, View};
///
/// let mut scene = Scene::new();
/// let dot = scene.add(Circle::new(12.0));
/// let compiled = scene.compile([dot.position_x().to(100.0).over(ms(500))]);
/// let mut movie = PaintedScene::new(compiled);
/// let size = Size::new(800.0, 600.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// assert_eq!(movie.update(ms(250)), Changes::Everything);
/// movie.paint(view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
#[derive(Debug)]
pub struct PaintedScene {
    compiled: super::CompiledScene,
    painter: Painter,
}

impl PaintedScene {
    /// Shows `compiled`.
    #[must_use]
    pub fn new(compiled: super::CompiledScene) -> Self {
        Self {
            compiled,
            painter: Painter::default(),
        }
    }
}

impl Movie for PaintedScene {
    fn duration(&self) -> Duration {
        self.compiled.duration()
    }

    fn background(&self) -> peniko::Color {
        *self.compiled.background()
    }

    fn update(&mut self, time: Duration) -> Changes {
        self.compiled.sample(time);
        let world = self.compiled.model_mut().canvas_mut();
        // Laying out writes too, so it comes before the question.
        world.update();
        let changed = world.is_changed();
        world.clear_changes();
        if changed {
            Changes::Everything
        } else {
            Changes::Nothing
        }
    }

    fn paint(&mut self, view: View, sink: &mut impl Sink) {
        self.painter.paint(&mut self.compiled, view, sink);
    }
}
