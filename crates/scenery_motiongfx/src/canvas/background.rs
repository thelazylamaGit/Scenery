//! The world's background colour as a scene's [`Background`], set with
//! `scene.set_background(..)`.
use super::Color;
use crate::Background;
use motiongfx::prelude::Interpolation;
use peniko_motiongfx::Peniko;

impl Background for scenery_2d::World {
    type Color = Color;
    fn background(&self) -> &Color {
        scenery_2d::World::background(self)
    }
    fn background_mut(&mut self) -> &mut Color {
        scenery_2d::World::background_mut(self)
    }
    fn blend(start: &Color, end: &Color, t: f32) -> Color {
        <Color as Interpolation<Peniko>>::interp(start, end, t)
    }
}
