//! What every object has, whatever its kind: a transform, an opacity and
//! whether it is shown.

use core::mem;

use kurbo::Affine;

use super::{NodeId, World};
use crate::Transform;

impl World {
    /// `id`'s transform relative to its parent.
    pub fn transform(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&Transform> {
        let row = self.row(id.into())?;
        Some(&self.nodes.local[row as usize])
    }

    /// `id`'s transform relative to its parent, mutably. Marks it changed.
    #[inline]
    pub fn transform_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Transform> {
        let row = self.row(id.into())?;
        self.nodes.touch(row);
        Some(&mut self.nodes.local[row as usize])
    }

    /// `id`'s transform on the canvas, after its ancestors': current as of
    /// the last [`update`](Self::update).
    pub fn world_transform(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<Affine> {
        let row = self.row(id.into())?;
        Some(self.nodes.world[row as usize])
    }

    /// `id`'s own opacity, 0 (invisible) to 1 (opaque); its children are
    /// multiplied by it.
    pub fn opacity(&self, id: impl Into<NodeId>) -> Option<&f64> {
        let row = self.row(id.into())?;
        Some(&self.nodes.opacity[row as usize])
    }

    /// `id`'s own opacity, mutably. Marks it changed.
    #[inline]
    pub fn opacity_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut f64> {
        let row = self.row(id.into())?;
        self.nodes.touch(row);
        Some(&mut self.nodes.opacity[row as usize])
    }

    /// Whether `id` is hidden. Shown, it is drawn only if its ancestors
    /// are shown too.
    pub fn is_hidden(&self, id: impl Into<NodeId>) -> Option<bool> {
        let row = self.row(id.into())?;
        Some(!self.nodes.shown[row as usize])
    }

    /// Takes `id` and everything under it out of the picture without
    /// removing it: it keeps its ID, its data and its place among its
    /// siblings, and painting skips it until [`show`](Self::show). For
    /// objects that come and go over a timeline, where removing and adding
    /// again would allocate on every seek. Takes effect at the next
    /// [`update`](Self::update); hidden objects' transforms are kept
    /// current too.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[inline]
    #[track_caller]
    pub fn hide(&mut self, id: impl Into<NodeId>) {
        let row = self.existing_row(id.into(), "hiding");
        if mem::replace(&mut self.nodes.shown[row as usize], false) {
            self.nodes.shown_changed(row);
        }
    }

    /// Puts back `id` and everything under it, after [`hide`](Self::hide).
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[inline]
    #[track_caller]
    pub fn show(&mut self, id: impl Into<NodeId>) {
        let row = self.existing_row(id.into(), "showing");
        if !mem::replace(&mut self.nodes.shown[row as usize], true) {
            self.nodes.shown_changed(row);
        }
    }
}
