//! [`World`]: every object of a 2D scene.
//!
//! The world's methods are grouped by what they touch: this module adds,
//! removes and reaches objects; `properties` their transforms, opacity
//! and visibility; `hierarchy` their parents and order; `update` the
//! computed values and change tracking; `view` the camera and background.

mod hierarchy;
#[cfg(feature = "layout")]
mod layout;
mod nodes;
mod properties;
mod update;
mod view;

use core::ops::{Index, IndexMut, Range};
use std::sync::Arc;

use kurbo::Affine;
use peniko::{Color, Gradient};
use scenery_render::Mask;
use scenery_text::FontSystem;

use crate::clip::{Area, mask_y_down};
use crate::kinds::{Draws, Kind, Kinds};
use crate::storage::{Id, NodeSet, Tree};
use crate::{Camera, Clip, ClipPath, Placed, Transform};
use crate::{Insert, Shadow};
use nodes::Nodes;

/// Any object, whatever its kind: what a parent, a group member or a
/// transform belongs to. Every `Id<K>` converts into one.
pub type NodeId = Id<Node>;

/// The kind of [`NodeId`]: an object of any kind.
#[derive(Debug)]
pub enum Node {}

impl<K: Kind> From<Id<K>> for NodeId {
    fn from(id: Id<K>) -> Self {
        id.cast()
    }
}

/// Every object of a 2D scene, in a hierarchy: each has a transform and
/// an opacity relative to its parent, and its kind's own data (a
/// rectangle's size and colours, a circle's radius).
///
/// Change objects directly, then call [`update`](Self::update) before
/// painting, which recomputes transforms and the drawing order where
/// anything changed. Writes are recorded, so a painter or renderer can
/// skip a frame in which nothing changed ([`is_changed`](Self::is_changed));
/// [`clear_changes`](Self::clear_changes) once it has caught up.
///
/// An ID outlives its object. Methods that read an object return `None`
/// once it has been removed, and [`remove`](Self::remove) returns whether
/// it was there; methods that change one, such as
/// [`set_parent`](Self::set_parent) or [`set_active`](Self::set_active),
/// panic, since changing a removed object is a mistake in the code that
/// kept its ID.
///
/// # Examples
///
/// ```
/// use scenery_2d::{Circle, Group, Rectangle, Transform, World};
///
/// let mut world = World::new();
/// let row = world.add(Group);
/// let bar = world.add_to(row, Rectangle::new(20.0, 80.0));
/// let dot = world.add(Circle::new(5.0));
///
/// world.transform_mut(row).unwrap().position.x = 100.0;
/// world[bar].size.height = 120.0;
/// world.update();
/// assert_eq!(world.world_transform(bar), Some(Transform::at((100.0, 0.0)).affine()));
/// assert_eq!(world.parent(dot), None);
/// ```
#[derive(Debug, Clone)]
pub struct World {
    tree: Tree,
    nodes: Nodes,
    kinds: Kinds,
    /// The clips of the nodes that have one.
    clips: NodeSet<Clip>,
    /// The clip paths of the nodes that have one.
    clip_paths: NodeSet<ClipPath>,
    /// The masks of the nodes that have one, in each node's own space.
    masks: NodeSet<Mask>,
    /// The gradients of the nodes that have been given one; `None` once
    /// cleared.
    gradients: NodeSet<Option<Arc<Gradient>>>,
    /// The box shadows of the nodes that have been given them, in CSS's
    /// order. A list's length is fixed when it's set; animating changes
    /// its values.
    shadows: NodeSet<Box<[Shadow]>>,
    /// The nodes whose and whose subtree's strokes keep their widths in
    /// canvas units: sparse, as clips are, since few nodes set it.
    fixed_strokes: NodeSet<()>,
    /// The camera painting looks through, if any.
    camera: Option<Id<Camera>>,
    background: Color,
    /// Whether the camera or background changed since `clear_changes`.
    view_changed: bool,
    /// Made when the first text needs laying out.
    fonts: Option<Box<FontSystem>>,
    /// Whether a text may need laying out again: one was added or
    /// written, or fonts were registered.
    texts_stale: bool,
    /// The layouts set on nodes, and the nodes laid out.
    #[cfg(feature = "layout")]
    layout: crate::layout::LayoutState,
}

impl Default for World {
    fn default() -> Self {
        Self {
            tree: Tree::default(),
            nodes: Nodes::default(),
            kinds: Kinds::default(),
            clips: NodeSet::default(),
            clip_paths: NodeSet::default(),
            masks: NodeSet::default(),
            gradients: NodeSet::default(),
            shadows: NodeSet::default(),
            fixed_strokes: NodeSet::default(),
            camera: None,
            background: Self::DEFAULT_BACKGROUND,
            view_changed: false,
            fonts: None,
            texts_stale: false,
            #[cfg(feature = "layout")]
            layout: crate::layout::LayoutState::default(),
        }
    }
}

/// One object as painting sees it, in drawing order.
pub(crate) struct Drawn<'w> {
    /// Which kind table, and which row of it, draws the object.
    pub draws: Draws,
    /// The parent's world transform; `None` for a top-level object.
    pub parent: Option<&'w Affine>,
    /// The object's transform relative to its parent.
    pub local: &'w Transform,
    /// The object's own world transform: the parent's, then `local`.
    pub world: &'w Affine,
    /// The opacity it draws with, its ancestors' included.
    pub opacity: f64,
    /// Where it is in the drawing order, as a [`ClipSpan`] counts.
    pub position: usize,
    /// The gradient filling it instead of its fill colour, if any.
    pub gradient: Option<&'w Gradient>,
    /// Its box shadows, if it has been given any.
    pub shadows: Option<&'w [Shadow]>,
    /// Where layout placed it, added to `local`'s position.
    #[cfg(feature = "layout")]
    pub offset: kurbo::Vec2,
    /// The size layout gave it, while it is in a layout.
    #[cfg(feature = "layout")]
    pub size: Option<kurbo::Size>,
}

/// A clipped or masked node's subtree as a stretch of the drawing order,
/// and one of its clips or its mask on the canvas.
#[derive(Debug, Clone)]
pub(crate) struct ClipSpan {
    /// The drawing order positions it covers: the node and its subtree.
    pub positions: core::ops::Range<usize>,
    /// The node's world transform.
    pub world: Affine,
    /// The clip or mask in the y-down space `world` maps from, a clip path
    /// in the node's own y-up space.
    pub area: Area,
}

impl World {
    /// An empty world.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `object` at the top level, drawn after everything added so
    /// far. Returns its ID; for an array or tuple of objects, an array or
    /// tuple of IDs.
    ///
    /// ```
    /// use scenery_2d::{Circle, World};
    ///
    /// let mut world = World::new();
    /// let dot = world.add(Circle::new(5.0).position((10.0, 0.0)));
    /// let [a, b] = world.add([Circle::new(1.0), Circle::new(2.0)]);
    /// # let _ = (dot, a, b);
    /// ```
    #[track_caller]
    pub fn add<T: Insert<Self>>(&mut self, object: T) -> T::Output {
        object.insert(self, None)
    }

    /// Adds `object` under `parent`, as its last child: it moves, turns,
    /// scales and fades with `parent`, its position is an offset in
    /// `parent`'s frame, and it is drawn after `parent`'s other children.
    /// An array of objects of one kind, or a tuple of mixed kinds, adds
    /// each in order and returns an array or tuple of their IDs.
    ///
    /// ```
    /// use scenery_2d::{Circle, Group, Text, World};
    ///
    /// let mut world = World::new();
    /// let row = world.add(Group.position((0.0, 50.0)));
    /// let dot = world.add_to(row, Circle::new(2.0));
    /// let [a, b] = world.add_to(row, [
    ///     Circle::new(4.0).position((-10.0, 0.0)),
    ///     Circle::new(4.0).position((10.0, 0.0)),
    /// ]);
    /// let (ring, label) = world.add_to(dot, (Circle::new(3.0), Text::new("Hi")));
    /// # let _ = (a, b, ring, label);
    /// ```
    ///
    /// # Panics
    ///
    /// If `parent` has been removed.
    #[track_caller]
    pub fn add_to<T: Insert<Self>>(
        &mut self,
        parent: impl Into<NodeId>,
        object: T,
    ) -> T::Output {
        object.insert(self, Some(parent.into()))
    }

    /// Adds one node: its object, its starting transform and opacity, and
    /// whether it starts active, in one step.
    ///
    /// # Panics
    ///
    /// If `parent` has been removed.
    #[track_caller]
    pub(crate) fn insert_node<K: Kind>(
        &mut self,
        placed: Placed<K>,
        parent: Option<NodeId>,
    ) -> Id<K> {
        let Placed {
            object,
            transform,
            opacity,
            active,
            fixed_strokes,
        } = placed;
        let parent = parent.map(|parent| {
            assert!(
                self.contains(parent),
                "adding a child to {parent:?}, which has been removed"
            );
            parent.index
        });
        let (index, generation, _) = self.tree.insert(parent);
        #[cfg(feature = "layout")]
        self.layout.added(parent, index, generation);
        let draws = K::store(&mut self.kinds, index, object);
        self.texts_stale |= K::SHAPED;
        self.nodes.push(draws, transform, opacity, active);
        if fixed_strokes {
            self.fixed_strokes.insert(index, ());
        }
        let id = Id::new(index, generation);
        // The first camera is the view until another is chosen.
        if draws == Draws::Camera && self.camera().is_none() {
            self.camera = Some(id.cast());
            self.view_changed = true;
        }
        id
    }

    /// Removes `id` and everything under it. Returns whether it was there.
    pub fn remove(&mut self, id: impl Into<NodeId>) -> bool {
        let Some(row) = self.row(id.into()) else {
            return false;
        };
        #[cfg(feature = "layout")]
        self.layout.children_changed(self.tree.parent(row));
        let mut doomed = std::mem::take(&mut self.nodes.rows);
        self.tree.subtree(row, &mut doomed);
        // By slot, since removing a row moves another into it; backwards,
        // so children go before their parent.
        for row in &mut doomed {
            *row = self.tree.slot(*row);
        }
        for &slot in doomed.iter().rev() {
            self.remove_row(self.tree.row_of(slot));
        }
        self.nodes.rows = doomed;
        true
    }

    #[inline]
    fn remove_row(&mut self, row: u32) {
        let slot = self.tree.slot(row);
        self.clips.remove(slot);
        self.clip_paths.remove(slot);
        self.masks.remove(slot);
        self.gradients.remove(slot);
        if !self.shadows.is_empty() {
            self.shadows.remove(slot);
        }
        if !self.fixed_strokes.is_empty() {
            self.fixed_strokes.remove(slot);
        }
        #[cfg(feature = "layout")]
        self.layout.remove(slot);
        if let Some((node, draws)) =
            self.kinds.remove(self.nodes.draws[row as usize])
        {
            self.nodes.draws[self.tree.row_of(node) as usize] = draws;
        }
        self.tree.swap_remove(row);
        self.nodes.swap_remove(row);
    }

    /// Whether `id` is still in the world.
    pub fn contains(&self, id: impl Into<NodeId>) -> bool {
        self.row(id.into()).is_some()
    }

    /// How many objects the world holds, groups included.
    #[must_use]
    pub fn len(&self) -> usize {
        self.tree.len()
    }

    /// Whether the world holds no objects.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `id`'s own data, if it is still in the world.
    #[inline]
    #[must_use]
    pub fn get<K: Kind>(&self, id: Id<K>) -> Option<&K> {
        let row = self.row(id.cast())?;
        K::get(&self.kinds, self.nodes.draws[row as usize])
    }

    /// `id`'s own data, mutably, if it is still in the world. Marks it
    /// changed.
    #[inline]
    pub fn get_mut<K: Kind>(&mut self, id: Id<K>) -> Option<&mut K> {
        let row = self.row(id.cast())?;
        self.texts_stale |= K::SHAPED;
        #[cfg(feature = "layout")]
        self.layout.written(id.index);
        K::get_mut(&mut self.kinds, self.nodes.draws[row as usize])
    }

    /// The row `id` is stored in, if it is still in the world.
    #[inline]
    fn row(&self, id: NodeId) -> Option<u32> {
        self.tree.row(id.index, id.generation)
    }

    /// The row `id` is stored in.
    ///
    /// # Panics
    ///
    /// If `id` has been removed, naming what was being `done` to it.
    #[inline]
    #[track_caller]
    fn existing_row(&self, id: NodeId, done: &str) -> u32 {
        match self.row(id) {
            Some(row) => row,
            None => removed(id, done),
        }
    }

    /// Every object to paint, in drawing order: active, with active
    /// ancestors, and not a group.
    pub(crate) fn drawn(&self) -> impl Iterator<Item = Drawn<'_>> {
        let nodes = &self.nodes;
        // Without gradients or shadows, nothing needs each object's slot.
        let sparse =
            !self.gradients.is_empty() || !self.shadows.is_empty();
        #[cfg(feature = "layout")]
        let laid_out = !self.layout.entries.is_empty();
        nodes.drawn.iter().map(move |&row| {
            let r = row as usize;
            let (gradient, shadows) = if sparse {
                let slot = self.tree.slot(row);
                (
                    self.gradients
                        .get(slot)
                        .and_then(Option::as_deref),
                    self.shadows.get(slot).map(|list| &**list),
                )
            } else {
                (None, None)
            };
            #[cfg(feature = "layout")]
            let size = if laid_out {
                self.layout.entries.get(self.tree.slot(row)).and_then(
                    |entry| {
                        let used = entry.used?;
                        let shift = entry.shift.size;
                        Some(kurbo::Size::new(
                            (used.width + shift.x).max(0.0),
                            (used.height + shift.y).max(0.0),
                        ))
                    },
                )
            } else {
                None
            };
            Drawn {
                draws: nodes.draws[r],
                parent: self.tree.parent(row).map(|parent| {
                    &nodes.world[self.tree.row_of(parent) as usize]
                }),
                local: &nodes.local[r],
                world: &nodes.world[r],
                opacity: nodes.total_opacity[r],
                position: self.tree.position(row),
                gradient,
                shadows,
                #[cfg(feature = "layout")]
                offset: nodes.layout_offset[r],
                #[cfg(feature = "layout")]
                size,
            }
        })
    }

    /// Every clip and mask as a stretch of the drawing order, into `out`,
    /// ordered by where they start, so an enclosing one comes before those
    /// inside it. A node with a clip, a clip path and a mask has a span
    /// for each, in that order, outermost first.
    pub(crate) fn clip_spans(&self, out: &mut Vec<ClipSpan>) {
        out.clear();
        let span = |slot: u32, area: Area| {
            let row = self.tree.row_of(slot);
            let start = self.tree.position(row);
            ClipSpan {
                positions: start..start + self.tree.subtree_len(row),
                world: self.nodes.world[row as usize],
                area,
            }
        };
        out.extend(self.clips.iter().map(|(slot, clip)| {
            span(slot, Area::RoundedRect(clip.y_down()))
        }));
        out.extend(self.clip_paths.iter().map(|(slot, clip)| {
            span(slot, Area::Path(Arc::clone(&clip.path)))
        }));
        out.extend(self.masks.iter().map(|(slot, mask)| {
            span(slot, Area::Mask(mask_y_down(mask)))
        }));
        // Stable, so one node's spans keep the order above.
        out.sort_by_key(|span| span.positions.start);
    }

    /// The stretches of the drawing order whose strokes keep their widths
    /// in canvas units, into `out`, ordered by where they start: each
    /// node that sets it, with its subtree.
    pub(crate) fn fixed_spans(&self, out: &mut Vec<Range<usize>>) {
        out.clear();
        out.extend(self.fixed_strokes.iter().map(|(slot, ())| {
            let row = self.tree.row_of(slot);
            let start = self.tree.position(row);
            start..start + self.tree.subtree_len(row)
        }));
        out.sort_by_key(|span| span.start);
    }

    /// Every kind's table, for painting what [`drawn`](Self::drawn)
    /// names.
    pub(crate) fn kinds(&self) -> &Kinds {
        &self.kinds
    }
}

/// Panics for a change to a removed object. Kept out of line so the
/// accessors that check for one stay small enough to inline.
#[cold]
#[inline(never)]
#[track_caller]
fn removed(id: NodeId, done: &str) -> ! {
    panic!("{done} {id:?}, which has been removed")
}

impl<K: Kind> Index<Id<K>> for World {
    type Output = K;

    #[track_caller]
    fn index(&self, id: Id<K>) -> &K {
        self.get(id)
            .unwrap_or_else(|| panic!("{id:?} has been removed"))
    }
}

impl<K: Kind> IndexMut<Id<K>> for World {
    #[track_caller]
    fn index_mut(&mut self, id: Id<K>) -> &mut K {
        self.get_mut(id)
            .unwrap_or_else(|| panic!("{id:?} has been removed"))
    }
}

#[cfg(test)]
mod tests;
