//! Layouts: setting them on nodes, reading where layout put a node, and
//! the pass in `update` that lays out what changed.

use kurbo::{Size, Vec2};

use super::{NodeId, World};
use crate::layout::Inputs;
use crate::{Layout, LayoutShift};

impl World {
    /// Gives `id` `layout`: with a [`direction`](Layout::direction), `id`
    /// places its children in a row or column, and its item settings
    /// place `id` itself when its parent is a container. Applied at the
    /// next [`update`](Self::update).
    ///
    /// A laid-out child's [`Transform`](crate::Transform) still applies,
    /// from the place layout gives it: CSS's `transform`, moving it
    /// without moving its siblings. Groups take the size their children
    /// need; rectangles, circles and texts ask for their own size, and
    /// are drawn at the size layout gives them (see
    /// [`laid_out_size`](Self::laid_out_size)). Other kinds are laid out
    /// as empty boxes at their origin.
    ///
    /// ```
    /// use scenery_2d::{Group, Layout, Rectangle, World};
    ///
    /// let mut world = World::new();
    /// let row = world.add(Group);
    /// world.set_layout(row, Layout::new().flex_row().gap(10.0));
    /// let square = Rectangle::new(20.0, 20.0);
    /// let [a, b] = world.add_to(row, [square.clone(), square]);
    /// world.update();
    /// assert_eq!(world.layout_offset(a), Some((-15.0, 0.0).into()));
    /// assert_eq!(world.layout_offset(b), Some((15.0, 0.0).into()));
    /// ```
    ///
    /// # Panics
    ///
    /// If `id` has been removed.
    #[track_caller]
    pub fn set_layout(
        &mut self,
        id: impl Into<NodeId>,
        layout: Layout,
    ) {
        let id = id.into();
        self.existing_row(id, "setting the layout of");
        self.layout.set(id.index, layout);
    }

    /// Takes back the layout set on `id`, returning it: `id` no longer
    /// places its children, and takes the defaults as an item. `None` if
    /// it had none or has been removed.
    pub fn clear_layout(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<Layout> {
        let id = id.into();
        self.row(id)?;
        self.layout.clear(id.index)
    }

    /// The layout set on `id`, if any.
    pub fn layout(&self, id: impl Into<NodeId>) -> Option<&Layout> {
        let id = id.into();
        self.row(id)?;
        self.layout.get(id.index)
    }

    /// `id`'s layout, mutably, for a timeline to animate: set to the
    /// defaults ([`Layout::new`]) first if it had none, which lay out
    /// nothing and leave an item as it was. Applied at the next
    /// [`update`](Self::update). `None` once removed.
    pub fn layout_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut Layout> {
        let id = id.into();
        self.row(id)?;
        Some(self.layout.get_mut(id.index))
    }

    /// Where layout placed `id`, as of the last
    /// [`update`](Self::update): an offset in its parent's frame, added
    /// to its position, including its [shift](Self::layout_shift). Zero
    /// outside a layout; `None` once removed.
    pub fn layout_offset(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<Vec2> {
        let row = self.row(id.into())?;
        Some(self.nodes.layout_offset[row as usize])
    }

    /// The size layout gave `id`, as of the last
    /// [`update`](Self::update): CSS's used size, which can differ from
    /// the size the object asks for when it grows, shrinks or stretches.
    /// `None` outside a layout, or once removed.
    pub fn laid_out_size(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<Size> {
        let id = id.into();
        self.row(id)?;
        self.layout.entries.get(id.index)?.used
    }

    /// Where `id` is drawn relative to the box layout gave it;
    /// [`LayoutShift::NONE`] unless set. `None` once removed.
    pub fn layout_shift(
        &self,
        id: impl Into<NodeId>,
    ) -> Option<&LayoutShift> {
        let id = id.into();
        self.row(id)?;
        Some(
            self.layout
                .entries
                .get(id.index)
                .map_or(&LayoutShift::NONE, |entry| &entry.shift),
        )
    }

    /// `id`'s shift, mutably, for a timeline to animate: drawn from the
    /// next [`update`](Self::update), which lays nothing out again for
    /// it. Ignored while `id` isn't in a layout. `None` once removed.
    ///
    /// ```
    /// use scenery_2d::{Group, Layout, LayoutShift, Rectangle, World};
    ///
    /// let mut world = World::new();
    /// let row = world.add(Group);
    /// world.set_layout(row, Layout::new().flex_row());
    /// let square = world.add_to(row, Rectangle::new(20.0, 20.0));
    /// // Halfway from 10 above its laid-out place, which is the row's
    /// // centre.
    /// *world.layout_shift_mut(square).unwrap() = LayoutShift {
    ///     offset: (0.0, 10.0).into(),
    ///     size: (20.0, 20.0).into(),
    ///     progress: 0.5,
    /// };
    /// world.update();
    /// assert_eq!(world.layout_offset(square), Some((0.0, 5.0).into()));
    /// ```
    pub fn layout_shift_mut(
        &mut self,
        id: impl Into<NodeId>,
    ) -> Option<&mut LayoutShift> {
        let id = id.into();
        self.row(id)?;
        Some(self.layout.shift_mut(id.index))
    }

    /// Lays out what changed, and marks the nodes it moved or resized.
    pub(super) fn lay_out(&mut self) {
        let mut touched = std::mem::take(&mut self.nodes.rows);
        touched.clear();
        self.layout.run(
            &Inputs {
                tree: &self.tree,
                active: &self.nodes.active,
                draws: &self.nodes.draws,
                kinds: &self.kinds,
            },
            &mut self.nodes.layout_offset,
            &mut touched,
        );
        for &row in &touched {
            self.nodes.touch(row);
        }
        self.nodes.rows = touched;
    }
}

#[cfg(test)]
mod tests;
