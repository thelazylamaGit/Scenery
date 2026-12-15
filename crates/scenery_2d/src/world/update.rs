//! Bringing computed values up to date with what was written, and telling
//! consumers what changed.

use super::World;

impl World {
    /// Recomputes the drawing order, if the hierarchy changed, the
    /// transforms and inherited opacities of objects written since the
    /// last update and of everything under them, and the layout of texts
    /// whose content or style changed. Inactive objects' transforms and
    /// opacities wait until they are activated.
    pub fn update(&mut self) {
        if self.texts_stale {
            self.shape_texts();
        }
        #[cfg(feature = "layout")]
        if !self.layout.reordered.is_empty() {
            self.apply_orders();
        }
        #[cfg(feature = "layout")]
        if self.layout.is_due() {
            self.lay_out();
        }
        if self.tree.update() || self.nodes.drawn_stale {
            self.nodes.collect_drawn(&self.tree);
        }
        let moved = self.nodes.moved.len();
        if moved == 0 {
            return;
        }
        // Past an eighth of the rows, one pass in drawing order is
        // cheaper than walking each written subtree.
        if moved * 8 > self.tree.len() {
            self.nodes.moved.clear();
            self.nodes.propagate_all(&self.tree);
            return;
        }
        let mut rows = std::mem::take(&mut self.nodes.rows);
        self.nodes.moved.drain_into(&mut rows);
        // A subtree under another written row is recomputed twice, which
        // is harmless: each node reads only its parent, recomputed first.
        for &row in &rows {
            self.nodes.propagate_subtree(&self.tree, row);
        }
        self.nodes.rows = rows;
    }

    /// Whether a layout or a container's children changed since the
    /// last update.
    #[inline]
    fn layout_is_due(&self) -> bool {
        #[cfg(feature = "layout")]
        return self.layout.is_due();
        #[cfg(not(feature = "layout"))]
        false
    }

    fn shape_texts(&mut self) {
        let fonts = self.fonts.get_or_insert_with(Box::default);
        // Laying out isn't a change of its own: the write that made
        // it necessary was recorded.
        for text in self.kinds.texts.rows_mut_untracked() {
            text.shape(fonts);
        }
        self.texts_stale = false;
    }

    /// Whether anything was written since the last
    /// [`clear_changes`](Self::clear_changes): nothing changed means
    /// nothing needs drawing again.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.view_changed
            || self.nodes.changed
            || self.kinds.any_changed()
            || self.clips.is_changed()
            || self.clip_paths.is_changed()
            || self.masks.is_changed()
            || self.gradients.is_changed()
            || self.shadows.is_changed()
            || self.fixed_strokes.is_changed()
    }

    /// Forgets which objects changed, once a painter or renderer has
    /// caught up with them.
    pub fn clear_changes(&mut self) {
        self.view_changed = false;
        self.nodes.changed = false;
        self.kinds.clear_changes();
        self.clips.clear_changes();
        self.clip_paths.clear_changes();
        self.masks.clear_changes();
        self.gradients.clear_changes();
        self.shadows.clear_changes();
        self.fixed_strokes.clear_changes();
    }

    /// Whether [`update`](Self::update) has run since the last change.
    pub(crate) fn is_current(&self) -> bool {
        self.nodes.moved.is_empty()
            && !self.texts_stale
            && !self.nodes.drawn_stale
            && !self.tree.is_stale()
            && !self.layout_is_due()
    }
}
