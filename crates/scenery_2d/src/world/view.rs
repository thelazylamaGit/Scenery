//! What the world is seen through: the camera, and the colour behind
//! everything.

use peniko::Color;
use scenery_text::FontSystem;

use crate::kinds::{Text, world_fonts};

use kurbo::Affine;

use super::World;
use crate::Camera;
use crate::storage::Id;

impl World {
    /// The background of a new world: a dark blue-grey.
    pub const DEFAULT_BACKGROUND: Color =
        Color::from_rgb8(28, 28, 46);

    /// The camera painting looks through: the first one added, until
    /// [`set_camera`](Self::set_camera) chooses another. `None` when there
    /// is none, or it was removed; painting then shows the world unmoved.
    #[must_use]
    pub fn camera(&self) -> Option<Id<Camera>> {
        self.camera.filter(|&camera| self.contains(camera))
    }

    /// Looks through `camera` from now on: switching is instant.
    ///
    /// # Panics
    ///
    /// If `camera` has been removed.
    #[track_caller]
    pub fn set_camera(&mut self, camera: Id<Camera>) {
        self.existing_row(camera.into(), "looking through");
        self.camera = Some(camera);
        self.view_changed = true;
    }

    /// From world coordinates to the active camera's view, as computed by
    /// the last [`update`](Self::update).
    ///
    /// # Panics
    ///
    /// If the camera is scaled to zero or less, or isn't finite.
    #[track_caller]
    pub(crate) fn view_transform(&self) -> Affine {
        let Some(camera) = self.camera() else {
            return Affine::IDENTITY;
        };
        let row = self.existing_row(camera.into(), "viewing through");
        let parent = self.tree.parent(row).map(|parent| {
            &self.nodes.world[self.tree.row_of(parent) as usize]
        });
        crate::kinds::view_transform(
            &self.nodes.local[row as usize],
            parent,
        )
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

    /// The fonts texts are laid out with: the
    /// [application's](scenery_text::fonts), as they were when the world
    /// first needed them, and any registered here for this world only.
    /// [`set_family`](FontSystem::set_family) sets the font of texts that
    /// name none. Texts are laid out again at the next
    /// [`update`](Self::update).
    pub fn fonts_mut(&mut self) -> &mut FontSystem {
        self.view_changed = true;
        self.texts_stale = true;
        // Every text may change size.
        #[cfg(feature = "layout")]
        self.layout.all_written();
        self.fonts.get_or_insert_with(world_fonts)
    }

    /// Whether there is text, but no fonts to draw it with. Equations have
    /// their own.
    #[must_use]
    pub fn lacks_fonts(&mut self) -> bool {
        self.kinds.texts.rows().iter().any(Text::needs_fonts)
            && !self.fonts.get_or_insert_with(world_fonts).has_fonts()
    }
}
