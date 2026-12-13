//! What every object has, whatever its kind: a transform, an opacity and
//! whether it is active; and what any object may have: a clip, a mask or
//! a gradient.

use core::mem;

use std::sync::Arc;

use kurbo::Affine;
use peniko::Gradient;
use scenery_render::Mask;

use super::{NodeId, World};
use crate::{Clip, ClipPath, Shadows, Transform};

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
    /// [active](Self::set_active); not kept up to date while they aren't.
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

    /// Whether `id` itself is active; see [`set_active`](Self::set_active).
    /// Active, it is drawn and updated only if its ancestors are active
    /// too.
    pub fn active(&self, id: impl Into<NodeId>) -> Option<&bool> {
        let row = self.row(id.into())?;
        Some(&self.nodes.active[row as usize])
    }

    /// Whether `id` itself is active, mutably, for a timeline to switch:
    /// setting it is [`set_active`](Self::set_active).
    #[inline]
    pub fn active_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut bool> {
        let row = self.row(id.into())?;
        self.nodes.activated(row);
        Some(&mut self.nodes.active[row as usize])
    }

    /// Puts `id` and everything under it in the scene, or takes them out
    /// without removing them. Out of the scene, they keep their ID, data
    /// and place among their siblings, but aren't painted, and their
    /// transforms and opacities aren't recomputed, even when an ancestor
    /// moves; writes still land and take effect when they return, at the
    /// next [`update`](Self::update) after. For objects that come and go
    /// over a timeline, where removing and adding again would allocate on
    /// every seek. Takes effect at the next [`update`](Self::update).
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[inline]
    #[track_caller]
    pub fn set_active(
        &mut self,
        id: impl Into<NodeId>,
        active: bool,
    ) {
        let row =
            self.existing_row(id.into(), "setting whether active");
        if mem::replace(&mut self.nodes.active[row as usize], active)
            != active
        {
            if active {
                self.nodes.activated(row);
            } else {
                self.nodes.deactivated();
            }
        }
    }

    /// Whether `id` keeps its own and its subtree's stroke widths in
    /// canvas units; see [`set_fixed_strokes`](Self::set_fixed_strokes).
    pub fn fixed_strokes(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<bool> {
        let id = id.into();
        self.row(id)?;
        Some(self.fixed_strokes.get(id.index).is_some())
    }

    /// Keeps the stroke widths of `id` and everything under it in canvas
    /// units, however it and its ancestors are scaled or a camera zooms:
    /// a 2-unit line stays as wide as an unscaled 2-unit line, as SVG's
    /// `non-scaling-stroke`. Dashes keep their lengths the same way;
    /// shapes, fills and tips still scale. Turning it off doesn't undo
    /// an ancestor's. Takes effect at the next [`update`](Self::update).
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn set_fixed_strokes(
        &mut self,
        id: impl Into<NodeId>,
        fixed: bool,
    ) {
        let id = id.into();
        self.existing_row(id, "fixing stroke widths");
        if fixed {
            self.fixed_strokes.insert(id.index, ());
        } else {
            self.fixed_strokes.remove(id.index);
        }
    }

    /// `id`'s clip, if it has one.
    pub fn clip(&self, id: impl Into<NodeId>) -> Option<&Clip> {
        let id = id.into();
        self.row(id)?;
        self.clips.get(id.index)
    }

    /// `id`'s clip, mutably, if it has one. Marks it changed.
    #[inline]
    pub fn clip_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Clip> {
        let id = id.into();
        self.row(id)?;
        self.clips.get_mut(id.index)
    }

    /// Limits what `id` and everything under it draw to `clip`, or lifts
    /// the limit with `None`. Returns the clip it replaces.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn set_clip(
        &mut self,
        id: impl Into<NodeId>,
        clip: Option<Clip>,
    ) -> Option<Clip> {
        let id = id.into();
        self.existing_row(id, "clipping");
        match clip {
            Some(clip) => self.clips.insert(id.index, clip),
            None => self.clips.remove(id.index),
        }
    }

    /// `id`'s clip path, if it has one.
    pub fn clip_path(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&ClipPath> {
        let id = id.into();
        self.row(id)?;
        self.clip_paths.get(id.index)
    }

    /// `id`'s clip path, mutably, if it has one. Marks it changed.
    #[inline]
    pub fn clip_path_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut ClipPath> {
        let id = id.into();
        self.row(id)?;
        self.clip_paths.get_mut(id.index)
    }

    /// Limits what `id` and everything under it draw to the inside of
    /// `clip`, or lifts the limit with `None`. Returns the clip path it
    /// replaces.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn set_clip_path(
        &mut self,
        id: impl Into<NodeId>,
        clip: Option<ClipPath>,
    ) -> Option<ClipPath> {
        let id = id.into();
        self.existing_row(id, "clipping");
        match clip {
            Some(clip) => self.clip_paths.insert(id.index, clip),
            None => self.clip_paths.remove(id.index),
        }
    }

    /// `id`'s mask, if it has one, in its own space: y up, with its
    /// position at the origin.
    pub fn mask(&self, id: impl Into<NodeId>) -> Option<&Mask> {
        let id = id.into();
        self.row(id)?;
        self.masks.get(id.index)
    }

    /// `id`'s mask, mutably, if it has one. Marks it changed.
    #[inline]
    pub fn mask_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Mask> {
        let id = id.into();
        self.row(id)?;
        self.masks.get_mut(id.index)
    }

    /// Fades what `id` and everything under it draw, as one group, by
    /// `mask` in `id`'s own space (y up, with its position at the origin),
    /// or lifts it with `None`. Returns the mask it replaces. The mask
    /// moves, turns and scales with the node, and applies within the
    /// node's clips.
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    ///
    /// # Examples
    ///
    /// ```
    /// use kurbo::Rect;
    /// use scenery_2d::{Feather, Group, Mask, World};
    ///
    /// let mut world = World::new();
    /// let window = world.add(Group);
    /// let mask = Mask::rect(Rect::new(0.0, 0.0, 400.0, 100.0))
    ///     .feather(Feather::xy(48.0, 0.0));
    /// world.set_mask(window, Some(mask));
    /// assert_eq!(world.mask(window), Some(&mask));
    /// ```
    #[track_caller]
    pub fn set_mask(
        &mut self,
        id: impl Into<NodeId>,
        mask: Option<Mask>,
    ) -> Option<Mask> {
        let id = id.into();
        self.existing_row(id, "masking");
        match mask {
            Some(mask) => self.masks.insert(id.index, mask),
            None => self.masks.remove(id.index),
        }
    }

    /// `id`'s box shadows, [`Shadows::NONE`] if it has none, or `None` if
    /// `id` has been removed. Rectangles and circles draw them; other
    /// kinds ignore them.
    pub fn shadows(&self, id: impl Into<NodeId>) -> Option<&Shadows> {
        /// What a node never given shadows has.
        static NONE: Shadows = Shadows::NONE;
        let id = id.into();
        self.row(id)?;
        Some(self.shadows.get(id.index).unwrap_or(&NONE))
    }

    /// `id`'s box shadows, mutably, to set or animate: giving a node
    /// shadows the first time stores them. Marks them changed.
    #[inline]
    pub fn shadows_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Shadows> {
        let id = id.into();
        self.row(id)?;
        Some(self.shadows.get_or_default(id.index))
    }

    /// The gradient filling `id` instead of its fill colour: `Some(None)`
    /// if it has none, `None` if `id` has been removed. Its points are in
    /// the object's own space: y up, with its position at the origin.
    /// Rectangles, circles, triangles and paths draw it; other kinds
    /// ignore it.
    pub fn gradient(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&Option<Arc<Gradient>>> {
        /// What a node never given a gradient has.
        static NONE: Option<Arc<Gradient>> = None;
        let id = id.into();
        self.row(id)?;
        Some(self.gradients.get(id.index).unwrap_or(&NONE))
    }

    /// The gradient filling `id`, mutably, to set or clear. Marks it
    /// changed.
    #[inline]
    pub fn gradient_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Option<Arc<Gradient>>> {
        let id = id.into();
        self.row(id)?;
        Some(self.gradients.get_or_default(id.index))
    }
}
