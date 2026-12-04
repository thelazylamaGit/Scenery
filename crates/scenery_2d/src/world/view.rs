//! What the world is seen through: the camera, and the colour behind
//! everything.

use peniko::Color;
use scenery_text::FontSystem;

use super::World;
use crate::Camera;

impl World {
    /// The background of a new world: a dark blue-grey.
    pub const DEFAULT_BACKGROUND: Color =
        Color::from_rgb8(28, 28, 46);

    /// What the view looks at.
    #[must_use]
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// What the view looks at, mutably. Marks the world changed.
    pub fn camera_mut(&mut self) -> &mut Camera {
        self.view_changed = true;
        &mut self.camera
    }

    /// The colour behind everything, which renderers clear each frame
    /// with.
    #[must_use]
    pub fn background(&self) -> &Color {
        &self.background
    }

    /// The background colour, mutably. Marks the world changed.
    pub fn background_mut(&mut self) -> &mut Color {
        self.view_changed = true;
        &mut self.background
    }

    /// The fonts texts are laid out with: the embedded Fira Sans, and any
    /// registered here. Texts are laid out again at the next
    /// [`update`](Self::update).
    pub fn fonts_mut(&mut self) -> &mut FontSystem {
        self.view_changed = true;
        self.texts_stale = true;
        self.fonts.get_or_insert_with(Box::default)
    }
}
