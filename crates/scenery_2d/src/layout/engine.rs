//! Laying a world's tree out through cephal: cephal's tree traits
//! implemented over the node table, so there is one tree and no copy of
//! it to keep in step (see `docs/layout.md`, "Driven through its traits").
//!
//! Only laid-out nodes have an entry: containers, their children, and
//! nodes given a layout that is waiting to apply. A pass runs in
//! [`World::update`](crate::World::update) when anything that can move a
//! box changed; cephal's scheduler then recomputes only the containers
//! whose inputs changed, and the pass writes each member's offset.

use cephal::compute::leaf::compute_empty_leaf_layout;
use cephal::compute::{
    compute_child_layout, compute_root_layout_incremental,
};
use cephal::schedule::{Incremental, Scheduler};
use cephal::style::{
    AlignContent, AlignItems, Dimension, Display, FlexDirection,
    FlexWrap, LengthPercentage, Position,
};
use cephal::tree::{LayoutInput, LayoutOutput, NodeKind, QueryMeta};
use cephal::{
    AvailableSpace, CacheAccess, Layout as Placed, LayoutTree,
    NodeCache, NodeId, Point, Style,
};
use kurbo::{Size, Vec2};
use scenery_text::TextAlign;

use super::{Align, Direction, Justify, Layout, LayoutShift};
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
    /// Where layout placed the node, before its shift: the offset from
    /// its parent's origin.
    placed: Vec2,
    /// How far the node is drawn from its box.
    pub shift: LayoutShift,
    /// Whether the node is in a layout: a container, or a container's
    /// child.
    member: bool,
    /// Whether the node was a container at the last pass, to notice it
    /// starting or stopping.
    container: bool,
    /// Whether a container placed the node at the last pass: if that
    /// changes, it is asked another question (a root sizes itself).
    in_container: bool,
    /// The layout and preferred size `style` was built from; `None` to
    /// build it at the next pass.
    built: Option<(Layout, Option<Size>)>,
    style: Style,
    /// What cephal derives from `style` for each question, worked out
    /// once per style, as cephal's own tree keeps it per node.
    dependency: cephal::Size<bool>,
    cache: NodeCache,
    /// cephal's scheduling flags.
    flags: u8,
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
            .field("shift", &self.shift)
            .finish_non_exhaustive()
    }
}

impl LaidOut {
    fn new(layout: Layout, explicit: bool) -> Self {
        Self {
            layout,
            explicit,
            used: None,
            placed: Vec2::ZERO,
            shift: LayoutShift::NONE,
            member: false,
            container: false,
            in_container: false,
            built: None,
            style: Style::DEFAULT,
            dependency: Style::DEFAULT.parent_size_dependency(),
            cache: NodeCache::default(),
            flags: 0,
            location: Point::ZERO,
            size: cephal::Size::ZERO,
        }
    }
}

/// A world's layout: its entries, and what was written since the last
/// pass, so a pass checks only what may have changed.
#[derive(Debug, Default)]
pub(crate) struct LayoutState {
    pub entries: NodeSet<LaidOut>,
    scheduler: Scheduler,
    /// Nodes with an entry whose layout or own data was written, or that
    /// moved to another parent.
    written: Vec<u32>,
    /// Nodes (slot and generation) added or moved under a container.
    joined: Vec<(u32, u32)>,
    /// Containers whose children were added, removed, reordered,
    /// activated or deactivated.
    structure: Vec<u32>,
    /// Children of containers whose activity may have been written
    /// (slot, generation), with the value before.
    activity: Vec<(u32, u32, bool)>,
    /// Nodes whose shift was written.
    shifted: Vec<u32>,
    /// The order of nodes' children, for those a timeline set.
    pub orders: NodeSet<crate::ChildOrder>,
    /// Nodes whose child order was written.
    pub reordered: Vec<u32>,
    /// Counts passes; also cephal's cache generation.
    pass: u32,
    /// Scratch, kept for its allocations.
    scratch: Scratch,
}

/// A pass's working lists.
#[derive(Debug, Default)]
struct Scratch {
    /// Nodes whose membership, style or place may have changed.
    candidates: Vec<u32>,
    /// Nodes whose style changed.
    restyled: Vec<u32>,
    /// Roots of the containers marked.
    roots: Vec<u32>,
    /// Nodes whose box cephal changed.
    moved: Vec<u32>,
    /// Nodes to place.
    place: Vec<u32>,
}

impl Clone for LayoutState {
    fn clone(&self) -> Self {
        // The scheduler's queue and the scratch are empty between passes.
        Self {
            entries: self.entries.clone(),
            scheduler: Scheduler::new(),
            written: self.written.clone(),
            joined: self.joined.clone(),
            structure: self.structure.clone(),
            activity: self.activity.clone(),
            shifted: self.shifted.clone(),
            orders: self.orders.clone(),
            reordered: self.reordered.clone(),
            pass: self.pass,
            scratch: Scratch::default(),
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
        *self.get_mut(slot) = layout;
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
        self.written.push(slot);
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
        if self.entries.get(slot).is_none() {
            self.entries
                .insert(slot, LaidOut::new(Layout::new(), true));
        }
        self.written.push(slot);
        let entry =
            self.entries.get_mut(slot).expect("just inserted");
        entry.explicit = true;
        &mut entry.layout
    }

    /// The shift of the node in `slot`, mutably, for the next pass, which
    /// draws it; given an entry first if it had none, which the pass drops
    /// again if the node isn't in a layout.
    pub fn shift_mut(&mut self, slot: u32) -> &mut LayoutShift {
        if self.entries.get(slot).is_none() {
            self.entries
                .insert(slot, LaidOut::new(Layout::new(), false));
            self.written.push(slot);
        }
        self.shifted.push(slot);
        &mut self.entries.get_mut(slot).expect("just inserted").shift
    }

    /// Records that the node in `slot`'s own data was written, in case
    /// its size or anchor changed. Free for nodes outside layouts.
    #[inline]
    pub fn written(&mut self, slot: u32) {
        if !self.entries.is_empty()
            && self.entries.get(slot).is_some()
        {
            self.written.push(slot);
        }
    }

    /// Records that every node's data may have changed, as when fonts
    /// change every text's size.
    pub fn all_written(&mut self) {
        let Self {
            entries, written, ..
        } = self;
        written.extend(entries.iter().map(|(slot, _)| slot));
    }

    /// Whether the node in `slot` is a container.
    #[inline]
    fn is_container(&self, slot: u32) -> bool {
        self.entries
            .get(slot)
            .is_some_and(|entry| entry.layout.is_container())
    }

    /// Records that the children of `parent` (a slot) were removed or
    /// reordered. Free while nothing is laid out, and for a parent that
    /// isn't a container.
    #[inline]
    pub fn children_changed(&mut self, parent: Option<u32>) {
        if let Some(parent) = parent
            && self.is_container(parent)
        {
            self.structure.push(parent);
        }
    }

    /// Records that the node `slot` (of `generation`) was added or moved
    /// under `parent`.
    #[inline]
    pub fn added(
        &mut self,
        parent: Option<u32>,
        slot: u32,
        generation: u32,
    ) {
        // It may leave the layout it was in.
        self.written(slot);
        if let Some(parent) = parent
            && self.is_container(parent)
        {
            self.structure.push(parent);
            self.joined.push((slot, generation));
        }
    }

    /// Records that the activity of the node `slot` (of `generation`),
    /// under `parent`, may be written, and what it was.
    #[inline]
    pub fn activity_written(
        &mut self,
        parent: Option<u32>,
        slot: u32,
        generation: u32,
        was: bool,
    ) {
        if let Some(parent) = parent
            && self.is_container(parent)
        {
            self.activity.push((slot, generation, was));
        }
    }

    /// Forgets the removed node in `slot`.
    #[inline]
    pub fn remove(&mut self, slot: u32) {
        if !self.entries.is_empty() {
            self.entries.remove(slot);
        }
        if !self.orders.is_empty() {
            self.orders.remove(slot);
        }
    }

    /// Whether a pass is due: a layout, a laid-out node or a container's
    /// children were written.
    #[inline]
    pub fn is_due(&self) -> bool {
        !(self.written.is_empty()
            && self.structure.is_empty()
            && self.activity.is_empty()
            && self.shifted.is_empty())
    }

    /// Lays out every container whose inputs changed since the last pass,
    /// and writes the place of each node that moved into `offsets` (by
    /// row), adding the rows whose place or size changed to `touched`.
    pub fn run(
        &mut self,
        world: &Inputs<'_>,
        offsets: &mut [Vec2],
        touched: &mut Vec<u32>,
    ) {
        self.pass = self.pass.wrapping_add(1).max(1);
        let tree = world.tree;
        let mut scratch = core::mem::take(&mut self.scratch);
        let Scratch {
            candidates,
            restyled,
            roots,
            moved,
            place,
        } = &mut scratch;

        // Activity that changed is a change of the parent's children.
        for (slot, generation, was) in self.activity.drain(..) {
            if let Some(row) = tree.row(slot, generation)
                && world.active[row as usize] != was
            {
                self.structure.extend(tree.parent(row));
            }
        }

        // What to check: written nodes, nodes that joined a container,
        // and the children of nodes that started or stopped being one.
        candidates.clear();
        for slot in self.written.drain(..) {
            let Some(entry) = self.entries.get(slot) else {
                continue;
            };
            candidates.push(slot);
            if entry.layout.is_container() != entry.container {
                candidates.extend(tree.children(slot));
            }
        }
        for (slot, generation) in self.joined.drain(..) {
            if tree.row(slot, generation).is_some() {
                candidates.push(slot);
            }
        }
        candidates.sort_unstable();
        candidates.dedup();

        // Membership and styles. A changed style invalidates the node and
        // the container placing it, as cephal's own tree does for an edit
        // it can't narrow down.
        restyled.clear();
        place.clear();
        for &slot in candidates.iter() {
            let row = tree.row_of(slot);
            let in_container = tree
                .parent(row)
                .is_some_and(|parent| self.is_container(parent));
            let entry = match self.entries.get_mut(slot) {
                Some(entry) => entry,
                None if in_container => {
                    self.entries.insert(
                        slot,
                        LaidOut::new(Layout::new(), false),
                    );
                    self.entries.get_mut(slot).expect("just inserted")
                }
                None => continue,
            };
            entry.container = entry.layout.is_container();
            if !(entry.container || in_container) {
                if core::mem::take(&mut entry.member) {
                    entry.placed = Vec2::ZERO;
                    let offset =
                        core::mem::take(&mut offsets[row as usize]);
                    if offset != Vec2::ZERO
                        || entry.used.take().is_some()
                    {
                        touched.push(row);
                    }
                    entry.built = None;
                    entry.cache.clear();
                    entry.flags = 0;
                }
                if !entry.explicit {
                    self.entries.remove(slot);
                }
                continue;
            }
            entry.member = true;
            let preferred = preferred_size(
                world.kinds,
                world.draws[row as usize],
            );
            let inputs = (entry.layout, preferred);
            let became_root = core::mem::replace(
                &mut entry.in_container,
                in_container,
            ) != in_container;
            if entry.built != Some(inputs) || became_root {
                entry.style = style(&entry.layout, preferred);
                entry.dependency =
                    entry.style.parent_size_dependency();
                entry.built = Some(inputs);
                restyled.push(slot);
            }
            // Its anchor or alignment may have moved its origin.
            place.push(slot);
        }

        moved.clear();
        let mut view = View {
            tree,
            active: world.active,
            entries: &mut self.entries,
            moved,
            generation: self.pass,
            speculation: 0,
        };
        roots.clear();
        let mut mark = |view: &mut View<'_>, node: NodeId| {
            self.scheduler.mark(view, node);
            let mut root = node;
            while let Some(parent) = view.parent(root) {
                root = parent;
            }
            roots.push(slot(root));
        };
        for &slot in restyled.iter() {
            let node = id(slot);
            mark(&mut view, node);
            if let Some(parent) = view.parent(node) {
                mark(&mut view, parent);
            }
        }
        self.structure.sort_unstable();
        self.structure.dedup();
        for parent in self.structure.drain(..) {
            if view
                .entries
                .get(parent)
                .is_some_and(|e| e.member && e.layout.is_container())
            {
                mark(&mut view, id(parent));
            }
        }
        roots.sort_unstable();
        roots.dedup();
        if let Some(&root) = roots.first() {
            self.scheduler.run(&mut view, id(root), false);
        }
        let initial_containing_block =
            self.scheduler.take_initial_containing_block();
        let unbounded = cephal::Size {
            width: AvailableSpace::MaxContent,
            height: AvailableSpace::MaxContent,
        };
        for &root in roots.iter() {
            compute_root_layout_incremental(
                &mut view,
                id(root),
                unbounded,
                initial_containing_block,
            );
        }

        // Places: nodes whose box or origin changed, and the children of
        // such containers, whose places are relative to them.
        place.extend(moved.iter().copied());
        let changed = place.len();
        for at in 0..changed {
            let slot = place[at];
            if self.entries.get(slot).is_some_and(|e| e.container) {
                place.extend(tree.children(slot));
            }
        }
        place.sort_unstable();
        place.dedup();
        for &slot in place.iter() {
            let Some(entry) = self.entries.get_mut(slot) else {
                continue;
            };
            if !entry.member {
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
        for &slot in place.iter() {
            let Some(entry) = self.entries.get(slot) else {
                continue;
            };
            if !entry.member {
                continue;
            }
            let row = tree.row_of(slot);
            let placed = tree
                .parent(row)
                .and_then(|parent| {
                    let container = self.entries.get(parent)?;
                    container.layout.is_container().then(|| {
                        let parent_row = tree.row_of(parent);
                        place_in(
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
            let entry = self.entries.get_mut(slot).expect("checked");
            entry.placed = placed;
            let offset = entry.shift.place(placed);
            if core::mem::replace(&mut offsets[row as usize], offset)
                != offset
            {
                touched.push(row);
            }
        }

        // Shifts: drawn at the node's place, without laying anything out.
        for slot in self.shifted.drain(..) {
            let Some(entry) = self.entries.get(slot) else {
                continue;
            };
            if !entry.member {
                continue;
            }
            let row = tree.row_of(slot);
            offsets[row as usize] = entry.shift.place(entry.placed);
            // Its size may have changed too, which the offset doesn't show.
            touched.push(row);
        }
        self.scratch = scratch;
    }
}

/// A node's offset from its parent's origin: its box's centre relative
/// to its parent's box's centre, from the parent's origin, then to its
/// own origin. y up, as positions are.
fn place_in(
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
            #[cfg(feature = "math")]
            if world.kinds.texts.get(at).math.is_some() {
                return Vec2::ZERO;
            }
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
    if layout.absolute {
        style.position = Position::Absolute;
    }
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
    /// Nodes whose box changed, as cephal writes them.
    moved: &'a mut Vec<u32>,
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

    /// From what each style worked out, not the style on every question:
    /// every child is asked this each time its container lays out.
    #[inline]
    fn query_meta(&self, node: NodeId) -> QueryMeta {
        let entry = self.entry(node);
        let leaf = !entry.layout.is_container()
            || self.children(node).next().is_none();
        QueryMeta {
            // Nothing sets `display: none`: inactive nodes aren't children.
            hidden: false,
            cheap_leaf: leaf,
            dependency: entry.dependency,
            kind: if leaf {
                NodeKind::Opaque
            } else {
                NodeKind::of_container(&entry.style)
            },
        }
    }

    /// Leaves ask for their own size and measure nothing, so they cost
    /// less to recompute than to look up, as cephal's own tree treats
    /// leaves with nothing to measure.
    #[inline]
    fn leaf_is_cheap(&self, _: NodeId) -> bool {
        true
    }

    #[inline]
    fn compute_leaf(
        &mut self,
        node: NodeId,
        inputs: LayoutInput,
        _: Option<&mut cephal::compute::block::BlockContext<'_>>,
    ) -> LayoutOutput {
        compute_empty_leaf_layout(self, node, inputs)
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
        if entry.location != layout.location
            || entry.size != layout.size
        {
            entry.location = layout.location;
            entry.size = layout.size;
            self.moved.push(slot(node));
        }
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
