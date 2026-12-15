//! Laying a world's tree out through cephal: cephal's tree traits
//! implemented over the node table, so there is one tree and no copy of
//! it to keep in step (see `docs/layout.md`, "Driven through its traits").
//!
//! Only laid-out nodes have an entry: containers, their children, and
//! nodes given a layout that is waiting to apply. A pass runs in
//! [`World::update`](crate::World::update) when anything that can move a
//! box changed; cephal's scheduler then recomputes only the containers
//! whose inputs changed, and the pass writes each member's offset.

use cephal::compute::{
    compute_child_layout, compute_root_layout_incremental,
};
use cephal::schedule::{Incremental, Scheduler};
use cephal::style::{
    AlignContent, AlignItems, Dimension, Display, FlexDirection,
    FlexWrap, LengthPercentage,
};
use cephal::tree::{LayoutInput, LayoutOutput};
use cephal::{
    AvailableSpace, CacheAccess, Layout as Placed, LayoutTree,
    NodeCache, NodeId, Point, Style,
};
use kurbo::{Size, Vec2};
use scenery_text::TextAlign;

use super::{Align, Direction, Justify, Layout};
use crate::kinds::{Draws, Kinds};
use crate::storage::{NodeSet, Tree};

/// A laid-out node, or one with a layout waiting to apply.
#[derive(Clone)]
pub(crate) struct LaidOut {
    /// The node's layout: as set, or the defaults for an item that was
    /// given none.
    pub layout: Layout,
    /// Whether the layout was set, so the entry outlives the node leaving
    /// every layout.
    pub explicit: bool,
    /// The size layout gave the node, while it is in a layout.
    pub used: Option<Size>,
    /// The layout and preferred size `style` was built from; `None` to
    /// build it at the next pass.
    built: Option<(Layout, Option<Size>)>,
    style: Style,
    cache: NodeCache,
    /// cephal's scheduling flags.
    flags: u8,
    /// The pass that last found the node in a layout.
    seen: u32,
    /// Where cephal put the node's box: its top-left relative to its
    /// parent's, y down.
    location: Point<f32>,
    /// The box's size.
    size: cephal::Size<f32>,
}

impl core::fmt::Debug for LaidOut {
    fn fmt(
        &self,
        f: &mut core::fmt::Formatter<'_>,
    ) -> core::fmt::Result {
        f.debug_struct("LaidOut")
            .field("layout", &self.layout)
            .field("explicit", &self.explicit)
            .field("used", &self.used)
            .finish_non_exhaustive()
    }
}

impl LaidOut {
    fn new(layout: Layout, explicit: bool) -> Self {
        Self {
            layout,
            explicit,
            used: None,
            built: None,
            style: Style::DEFAULT,
            cache: NodeCache::default(),
            flags: 0,
            seen: 0,
            location: Point::ZERO,
            size: cephal::Size::ZERO,
        }
    }
}

/// A world's layout: its entries, and what changed since the last pass.
#[derive(Debug, Default)]
pub(crate) struct LayoutState {
    pub entries: NodeSet<LaidOut>,
    scheduler: Scheduler,
    /// Whether a pass is due: a layout was set, or a container's children
    /// changed.
    stale: bool,
    /// Nodes whose children were added, removed, reordered, activated or
    /// deactivated since the last pass.
    structure: Vec<u32>,
    /// Counts passes; also cephal's cache generation.
    pass: u32,
    /// Scratch: the containers, then the roots among them.
    scratch: Vec<u32>,
}

impl Clone for LayoutState {
    fn clone(&self) -> Self {
        // The scheduler's queue is empty between passes.
        Self {
            entries: self.entries.clone(),
            scheduler: Scheduler::new(),
            stale: self.stale,
            structure: self.structure.clone(),
            pass: self.pass,
            scratch: Vec::new(),
        }
    }
}

/// What a pass reads of the world.
pub(crate) struct Inputs<'a> {
    pub tree: &'a Tree,
    pub active: &'a [bool],
    pub draws: &'a [Draws],
    pub kinds: &'a Kinds,
}

impl LayoutState {
    /// Gives the node in `slot` `layout`, for the next pass.
    pub fn set(&mut self, slot: u32, layout: Layout) {
        match self.entries.get_mut(slot) {
            Some(entry) => {
                entry.layout = layout;
                entry.explicit = true;
            }
            None => {
                self.entries.insert(slot, LaidOut::new(layout, true));
            }
        }
        self.stale = true;
    }

    /// Takes back the layout set on the node in `slot`; it is laid out
    /// with the defaults while its parent is a container. Returns the
    /// layout it had.
    pub fn clear(&mut self, slot: u32) -> Option<Layout> {
        let entry = self.entries.get_mut(slot)?;
        if !entry.explicit {
            return None;
        }
        entry.explicit = false;
        self.stale = true;
        Some(core::mem::take(&mut entry.layout))
    }

    /// The layout set on the node in `slot`, if any.
    pub fn get(&self, slot: u32) -> Option<&Layout> {
        self.entries
            .get(slot)
            .filter(|entry| entry.explicit)
            .map(|entry| &entry.layout)
    }

    /// The layout of the node in `slot`, mutably, for the next pass:
    /// set to the defaults first if it had none.
    pub fn get_mut(&mut self, slot: u32) -> &mut Layout {
        self.stale = true;
        if self.entries.get(slot).is_none() {
            self.entries
                .insert(slot, LaidOut::new(Layout::new(), true));
        }
        let entry =
            self.entries.get_mut(slot).expect("just inserted");
        entry.explicit = true;
        &mut entry.layout
    }

    /// Records that the children of `parent` (a slot) changed. Free while
    /// nothing is laid out, and for a parent that isn't a container.
    #[inline]
    pub fn children_changed(&mut self, parent: Option<u32>) {
        if let Some(parent) = parent
            && self
                .entries
                .get(parent)
                .is_some_and(|entry| entry.layout.is_container())
        {
            self.stale = true;
            self.structure.push(parent);
        }
    }

    /// Forgets the removed node in `slot`.
    #[inline]
    pub fn remove(&mut self, slot: u32) {
        if !self.entries.is_empty() {
            self.entries.remove(slot);
        }
    }

    /// Whether a pass is due: something was laid out or set to be, and
    /// a layout, a container's children, or (`inputs_changed`) a node's
    /// size or anchor may have changed.
    #[inline]
    pub fn is_due(&self, inputs_changed: bool) -> bool {
        !self.entries.is_empty() && (self.stale || inputs_changed)
    }

    /// Lays out every container whose inputs changed since the last pass,
    /// and writes each laid-out node's place into `offsets` (by row),
    /// adding the rows whose place or size changed to `touched`.
    pub fn run(
        &mut self,
        world: &Inputs<'_>,
        offsets: &mut [Vec2],
        touched: &mut Vec<u32>,
    ) {
        self.stale = false;
        self.pass = self.pass.wrapping_add(1).max(1);
        let pass = self.pass;
        let tree = world.tree;

        // Membership: containers and their children.
        let mut containers = core::mem::take(&mut self.scratch);
        containers.clear();
        containers.extend(
            self.entries
                .iter()
                .filter(|(_, entry)| entry.layout.is_container())
                .map(|(slot, _)| slot),
        );
        for &container in &containers {
            self.entries.get_mut(container).expect("an entry").seen =
                pass;
            for child in tree.children(container) {
                match self.entries.get_mut(child) {
                    Some(entry) => entry.seen = pass,
                    None => {
                        let mut entry =
                            LaidOut::new(Layout::new(), false);
                        entry.seen = pass;
                        self.entries.insert(child, entry);
                    }
                }
            }
        }

        // Nodes that left every layout go back to their own place, and
        // are forgotten unless a layout was set on them.
        let mut left = Vec::new();
        for (slot, entry) in self.entries.iter_mut() {
            if entry.seen == pass {
                continue;
            }
            if entry.built.take().is_some() {
                let row = tree.row_of(slot);
                let offset =
                    core::mem::take(&mut offsets[row as usize]);
                if offset != Vec2::ZERO || entry.used.take().is_some()
                {
                    touched.push(row);
                }
                entry.cache.clear();
                entry.flags = 0;
            }
            if !entry.explicit {
                left.push(slot);
            }
        }
        for slot in left {
            self.entries.remove(slot);
        }

        // Styles from layouts and preferred sizes; a changed one
        // invalidates the node and the container placing it, as cephal's
        // own tree does for an edit it can't narrow down.
        let mut restyled = Vec::new();
        for (slot, entry) in self.entries.iter_mut() {
            if entry.seen != pass {
                continue;
            }
            let row = tree.row_of(slot) as usize;
            let preferred =
                preferred_size(world.kinds, world.draws[row]);
            let inputs = (entry.layout, preferred);
            if entry.built != Some(inputs) {
                entry.style = style(&entry.layout, preferred);
                entry.built = Some(inputs);
                restyled.push(slot);
            }
        }
        let mut view = View {
            tree,
            active: world.active,
            entries: &mut self.entries,
            generation: pass,
            speculation: 0,
        };
        for slot in restyled {
            let node = id(slot);
            self.scheduler.mark(&mut view, node);
            if let Some(parent) = view.parent(node) {
                self.scheduler.mark(&mut view, parent);
            }
        }
        for parent in self.structure.drain(..) {
            if view.entries.get(parent).is_some_and(|e| {
                e.seen == pass && e.layout.is_container()
            }) {
                self.scheduler.mark(&mut view, id(parent));
            }
        }

        // Each root is a container no container places.
        containers.retain(|&slot| view.parent(id(slot)).is_none());
        if !self.scheduler.is_empty()
            && let Some(&root) = containers.first()
        {
            self.scheduler.run(&mut view, id(root), false);
        }
        let initial_containing_block =
            self.scheduler.take_initial_containing_block();
        let unbounded = cephal::Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        };
        for &root in &containers {
            compute_root_layout_incremental(
                &mut view,
                id(root),
                unbounded,
                initial_containing_block,
            );
        }
        self.scratch = containers;

        // Places: each member's origin, relative to its parent's.
        for (slot, entry) in self.entries.iter_mut() {
            if entry.seen != pass {
                continue;
            }
            let used = Size::new(
                f64::from(entry.size.width),
                f64::from(entry.size.height),
            );
            let row = tree.row_of(slot);
            if entry.used.replace(used) != Some(used) {
                touched.push(row);
            }
        }
        for (slot, entry) in self.entries.iter() {
            if entry.seen != pass {
                continue;
            }
            let row = tree.row_of(slot);
            let offset = tree
                .parent(row)
                .and_then(|parent| {
                    let container = self.entries.get(parent)?;
                    container.layout.is_container().then(|| {
                        let parent_row = tree.row_of(parent);
                        place(
                            entry,
                            origin_in_box(world, row, entry.used?),
                            container.used?,
                            origin_in_box(
                                world,
                                parent_row,
                                container.used?,
                            ),
                        )
                    })?
                })
                .unwrap_or(Vec2::ZERO);
            if core::mem::replace(&mut offsets[row as usize], offset)
                != offset
            {
                touched.push(row);
            }
        }
    }
}

/// A node's offset from its parent's origin: its box's centre relative
/// to its parent's box's centre, from the parent's origin, then to its
/// own origin. y up, as positions are.
fn place(
    entry: &LaidOut,
    origin: Vec2,
    parent_size: Size,
    parent_origin: Vec2,
) -> Option<Vec2> {
    let size = entry.used?;
    let centre = Vec2::new(
        f64::from(entry.location.x) + size.width / 2.0
            - parent_size.width / 2.0,
        -(f64::from(entry.location.y) + size.height / 2.0
            - parent_size.height / 2.0),
    );
    Some(centre - parent_origin + origin)
}

/// Where the node in `row` has its origin (its position, and the point
/// it turns and scales about), relative to the centre of a box of `size`
/// around it; y up.
fn origin_in_box(world: &Inputs<'_>, row: u32, size: Size) -> Vec2 {
    match world.draws[row as usize] {
        Draws::Rectangle(at) => {
            let anchor = world.kinds.rectangles.get(at).anchor;
            Vec2::new(
                anchor.x * size.width / 2.0,
                anchor.y * size.height / 2.0,
            )
        }
        // The block hangs below its position, starting where its
        // alignment puts it.
        Draws::Text(at) => {
            let start = match world.kinds.texts.get(at).layout.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => size.width / 2.0,
                TextAlign::Right => size.width,
            };
            Vec2::new(start - size.width / 2.0, size.height / 2.0)
        }
        _ => Vec2::ZERO,
    }
}

/// The size a node asks for: its own, or none (auto) for a node whose
/// size is its children's.
fn preferred_size(kinds: &Kinds, draws: Draws) -> Option<Size> {
    match draws {
        Draws::Rectangle(at) => Some(kinds.rectangles.get(at).size),
        Draws::Circle(at) => {
            let diameter = kinds.circles.get(at).radius * 2.0;
            Some(Size::new(diameter, diameter))
        }
        Draws::Text(at) => Some(kinds.texts.get(at).size()),
        _ => None,
    }
}

/// cephal's style for a node with `layout` asking for `preferred`.
pub(crate) fn style(
    layout: &Layout,
    preferred: Option<Size>,
) -> Style {
    let length = |value: f64| LengthPercentage::length(value as f32);
    let mut style = Style::DEFAULT;
    if let Some(direction) = layout.direction {
        style.display = Display::Flex;
        style.flex_direction = match direction {
            Direction::Row => FlexDirection::Row,
            Direction::Column => FlexDirection::Column,
        };
    }
    style.flex_wrap = if layout.wrap {
        FlexWrap::Wrap
    } else {
        FlexWrap::NoWrap
    };
    style.gap = cephal::Size {
        width: length(layout.gap),
        height: length(layout.gap),
    };
    let padding = layout.padding;
    style.padding = cephal::Rect {
        left: length(padding.x0),
        right: length(padding.x1),
        top: length(padding.y0),
        bottom: length(padding.y1),
    };
    style.align_items = Some(align(layout.align_items));
    style.align_self = layout.align_self.map(align);
    style.justify_content = Some(match layout.justify_content {
        Justify::Start => AlignContent::START,
        Justify::Center => AlignContent::CENTER,
        Justify::End => AlignContent::END,
        Justify::SpaceBetween => AlignContent::SPACE_BETWEEN,
        Justify::SpaceAround => AlignContent::SPACE_AROUND,
        Justify::SpaceEvenly => AlignContent::SPACE_EVENLY,
    });
    style.flex_grow = layout.grow as f32;
    style.flex_shrink = layout.shrink as f32;
    if let Some(size) = preferred {
        style.size = cephal::Size {
            width: Dimension::length(size.width as f32),
            height: Dimension::length(size.height as f32),
        };
    }
    style
}

fn align(align: Align) -> AlignItems {
    match align {
        Align::Start => AlignItems::START,
        Align::Center => AlignItems::CENTER,
        Align::End => AlignItems::END,
        Align::Stretch => AlignItems::STRETCH,
        Align::Baseline => AlignItems::BASELINE,
    }
}

/// cephal's ID for the node in `slot`: slots are stable while rows move.
#[inline]
fn id(slot: u32) -> NodeId {
    NodeId::new(u64::from(slot))
}

#[inline]
fn slot(node: NodeId) -> u32 {
    node.raw() as u32
}

/// The world's tree as cephal walks it: a container's children are its
/// active children; nothing else has any.
struct View<'a> {
    tree: &'a Tree,
    active: &'a [bool],
    entries: &'a mut NodeSet<LaidOut>,
    generation: u32,
    speculation: u32,
}

impl View<'_> {
    #[inline]
    fn entry(&self, node: NodeId) -> &LaidOut {
        self.entries.get(slot(node)).expect("a laid-out node")
    }

    #[inline]
    fn entry_mut(&mut self, node: NodeId) -> &mut LaidOut {
        self.entries.get_mut(slot(node)).expect("a laid-out node")
    }
}

/// A container's active children, in drawing order.
struct Children<'a> {
    tree: &'a Tree,
    active: &'a [bool],
    next: Option<u32>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    #[inline]
    fn next(&mut self) -> Option<NodeId> {
        while let Some(child) = self.next {
            self.next = self.tree.next_sibling(child);
            if self.active[self.tree.row_of(child) as usize] {
                return Some(id(child));
            }
        }
        None
    }
}

impl LayoutTree for View<'_> {
    type ChildIter<'b>
        = Children<'b>
    where
        Self: 'b;

    fn children(&self, node: NodeId) -> Children<'_> {
        let first = if self.entry(node).layout.is_container() {
            self.tree.first_child(slot(node))
        } else {
            None
        };
        Children {
            tree: self.tree,
            active: self.active,
            next: first,
        }
    }

    fn child_count(&self, node: NodeId) -> usize {
        self.children(node).count()
    }

    fn child_at(&self, node: NodeId, index: usize) -> NodeId {
        self.children(node)
            .nth(index)
            .expect("a child index in range")
    }

    #[inline]
    fn style(&self, node: NodeId) -> &Style {
        &self.entry(node).style
    }

    fn set_unrounded_layout(
        &mut self,
        node: NodeId,
        layout: &Placed,
    ) {
        if self.speculation > 0 {
            return;
        }
        let entry = self.entry_mut(node);
        entry.location = layout.location;
        entry.size = layout.size;
    }

    fn compute_child_layout(
        &mut self,
        node: NodeId,
        inputs: LayoutInput,
        block: Option<&mut cephal::compute::block::BlockContext<'_>>,
    ) -> LayoutOutput {
        compute_child_layout(self, node, inputs, block)
    }

    #[inline]
    fn forwards_child_layout(&self) -> bool {
        true
    }
}

impl CacheAccess for View<'_> {
    #[inline]
    fn cache(&self, node: NodeId) -> &NodeCache {
        &self.entry(node).cache
    }

    #[inline]
    fn cache_mut(&mut self, node: NodeId) -> &mut NodeCache {
        &mut self.entry_mut(node).cache
    }

    fn generation(&self) -> u32 {
        self.generation
    }

    fn speculation(&self) -> u32 {
        self.speculation
    }

    fn set_speculation(&mut self, depth: u32) {
        self.speculation = depth;
    }
}

impl Incremental for View<'_> {
    fn parent(&self, node: NodeId) -> Option<NodeId> {
        let parent =
            self.tree.parent(self.tree.row_of(slot(node)))?;
        self.entries
            .get(parent)
            .is_some_and(|entry| entry.layout.is_container())
            .then(|| id(parent))
    }

    fn depth(&self, node: NodeId) -> u32 {
        let mut depth = 0;
        let mut at = node;
        while let Some(parent) = self.parent(at) {
            depth += 1;
            at = parent;
        }
        depth
    }

    #[inline]
    fn flags(&self, node: NodeId) -> u8 {
        self.entry(node).flags
    }

    #[inline]
    fn set_flags(&mut self, node: NodeId, flags: u8) {
        self.entry_mut(node).flags = flags;
    }
}
