//! Tests of painting, and of authoring behaviour observed through what is
//! painted. They compare Vello encodings, recording through
//! `scenery_render`'s Vello recorder as hosts do.

pub(super) use super::path_cache::PathGeometry;
pub(super) use crate::*;
pub(super) use motiongfx::prelude::{
    Registry, TrackOrdering, ease, ms, path, s,
};
pub(super) use std::time::Duration;
pub(super) use vello::kurbo::Stroke;
pub(super) use vello::peniko::Fill;

use super::{Painter, View};
use scenery_render_vello::Recorder;

/// Paints each frame straight into a `vello::Scene`, as the hosts do.
#[derive(Default)]
pub(super) struct Renderer {
    pub(super) painter: Painter,
}

impl Renderer {
    pub(super) fn render<M: Model2d>(
        &mut self,
        animation: &scenery_motiongfx::CompiledScene<M>,
        scene: &mut vello::Scene,
        viewport: Size,
        canvas: Size,
        scale_factor: f64,
    ) {
        let view = View {
            viewport,
            canvas,
            scale_factor,
        };
        self.painter.paint(
            animation,
            view,
            &mut Recorder::new(scene),
        );
    }
}

impl PathGeometry {
    /// Paints this path alone into `scene`.
    pub(super) fn render(
        &mut self,
        path: &Path,
        scene: &mut vello::Scene,
        screen: Affine,
    ) {
        self.paint(path, &mut Recorder::new(scene), screen);
    }
}

impl super::text_cache::TextLayout {
    /// Paints this text alone into `scene`.
    pub(super) fn render(
        &mut self,
        text: &Text,
        scene: &mut vello::Scene,
        screen: Affine,
        fonts: &mut Option<scenery_text::FontSystem>,
        selections: &[TextSelection],
    ) {
        self.paint(
            text,
            &mut Recorder::new(scene),
            screen,
            fonts,
            selections,
        );
    }
}

/// Draws a circle on its own, as a line tip or scene object would be.
pub(super) trait RenderCircle {
    fn render(
        &self,
        scene: &mut vello::Scene,
        parent_transform: Affine,
        inherited_opacity: f32,
    );
}

impl RenderCircle for Circle {
    fn render(
        &self,
        scene: &mut vello::Scene,
        parent_transform: Affine,
        inherited_opacity: f32,
    ) {
        super::circle(
            &mut Recorder::new(scene),
            self,
            parent_transform,
            inherited_opacity,
        );
    }
}

mod bind_mut_tests;
mod binding_tests;
mod camera_tests;
mod canvas_tests;
mod line_tests;
mod scene_tests;
mod signal_tests;
mod style_tests;
mod text_tests;
