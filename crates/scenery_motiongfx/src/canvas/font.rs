//! A scene's font, set with `scene.font_family(..)`.
use super::{FontFamily, Model2d, fonts::NoFontsError};
use crate::{CompileError, Scene};

impl<M: Model2d> Scene<M> {
    /// Sets the font of the scene's text and labels: one font's name, or
    /// an array of them, of which each letter is in the first that has it.
    /// Text that sets a `font_family` of its own looks there first.
    ///
    /// Without it, they are in the first font registered with
    /// [`fonts::register`](super::fonts::register), or in the built-in one.
    ///
    /// ```
    /// use scenery_motiongfx::canvas::{Scene, Text};
    ///
    /// let mut scene = Scene::new();
    /// scene.font_family(["Inter", "Fira Sans"]);
    /// scene.add(Text::new("In Inter, if it is registered"));
    /// scene.add(Text::new("let x = 1;").font_family("monospace"));
    /// ```
    pub fn font_family(&mut self, family: impl Into<FontFamily>) {
        self.model_mut().canvas_mut().fonts_mut().set_family(family);
    }
}

/// Fails if `model` has text it can't draw.
pub(super) fn check_fonts<M: Model2d>(
    model: &mut M,
) -> Result<(), CompileError> {
    if model.canvas_mut().lacks_fonts() {
        return Err(CompileError::NoFonts(NoFontsError));
    }
    Ok(())
}
