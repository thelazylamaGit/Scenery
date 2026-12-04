//! What every object has, whatever its kind: a transform, an opacity and
//! whether it is active.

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
    /// the last [`update`](Self::update) if `id` and its ancestors are
    /// [active](Self::deactivate); not kept up to date while they aren't.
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

    /// Whether `id` itself is active; see [`deactivate`](Self::deactivate).
    /// Active, it is drawn and updated only if its ancestors are active
    /// too.
    pub fn active(&self, id: impl Into<NodeId>) -> Option<&bool> {
        let row = self.row(id.into())?;
        Some(&self.nodes.active[row as usize])
    }

    /// Whether `id` itself is active, mutably, for a timeline to switch:
    /// setting it is [`activate`](Self::activate) or
    /// [`deactivate`](Self::deactivate).
    #[inline]
    pub fn active_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut bool> {
        let row = self.row(id.into())?;
        self.nodes.activated(row);
        Some(&mut self.nodes.active[row as usize])
    }

    /// Takes `id` and everything under it out of the scene without
    /// removing it: it keeps its ID, its data and its place among its
    /// siblings, but isn't painted and its transforms and opacities aren't
    /// recomputed, even when an ancestor moves, until
    /// [`activate`](Self::activate). Writes still land; they take effect
    /// when it returns. For objects that come and go over a timeline,
    /// where removing and adding again would allocate on every seek.
    /// Takes effect at the next [`update`](Self::update).
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[inline]
    #[track_caller]
    pub fn deactivate(&mut self, id: impl Into<NodeId>) {
        let row = self.existing_row(id.into(), "deactivating");
        if mem::replace(&mut self.nodes.active[row as usize], false) {
            self.nodes.deactivated();
        }
    }

    /// Puts back `id` and everything under it, after
    /// [`deactivate`](Self::deactivate). The next
    /// [`update`](Self::update) recomputes them from where their parent
    /// is then.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[inline]
    #[track_caller]
    pub fn activate(&mut self, id: impl Into<NodeId>) {
        let row = self.existing_row(id.into(), "activating");
        if !mem::replace(&mut self.nodes.active[row as usize], true) {
            self.nodes.activated(row);
        }
    }
}
