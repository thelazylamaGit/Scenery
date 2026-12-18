//! Laying the trees out through cephal: cephal's tree traits implemented
//! over the arena, so there is one tree and no copy of it to keep in
//! step. Modelled on zgui's engine layer (`zgui-layout`'s
//! `tree/engine.rs` and `key.rs`): node keys pass to cephal as its
//! `NodeId`s unchanged, a node's kind decides whether cephal sees it as a
//! container or a leaf, and each node keeps its own `NodeCache`.
//!
//! cephal's scheduler recomputes only the nodes marked and what their
//! changed answers reach; each layout that changed is reported, for
//! compose to place and paint to redraw.

use cephal::compute::leaf::{
    compute_empty_leaf_layout, compute_leaf_layout,
};
use cephal::compute::{
    compute_child_layout, compute_root_layout_incremental,
};
use cephal::schedule::{Incremental, Scheduler};
use cephal::style::{
    AlignContent, AlignItems, Dimension as CDimension,
    Display as CDisplay, FlexDirection as CFlexDirection,
    FlexWrap as CFlexWrap, LengthPercentage, LengthPercentageAuto,
    Overflow as COverflow,
};
use cephal::tree::{
    AbsoluteContext, LayoutInput, LayoutOutput, MeasureInput,
    MeasureOutput, NodeKind as EngineKind, QueryMeta,
};
use cephal::{
    AvailableSpace, CacheAccess, Layout, LayoutTree, NodeCache,
    NodeId as EngineId, Point, Size as CSize, Style,
};
use kurbo::Size;
use scenery_text::FontSystem;

use crate::arena::Arena;
use crate::node::{Kind, Node, NodeId};
use crate::style::{
    Align, BoxStyle, Dimension, Display, Edges, FlexDirection,
    FlexWrap, Justify, Overflow,
};
use crate::text::{TextData, Width};
use crate::widget::{Available, MeasureCx, Space, Widget};

/// What layout keeps for each node.
pub(crate) struct LaidOut {
    /// The node's style as cephal reads it.
    style: Style,
    /// What cephal derives from `style` for each question, worked out
    /// once per style, as cephal's own tree keeps it.
    dependency: CSize<bool>,
    cache: NodeCache,
    /// cephal's scheduling flags.
    flags: u8,
    /// Where cephal put the node's box, relative to its parent's.
    pub(crate) layout: Layout,
    /// The out-of-flow boxes it placed, as cephal records them.
    absolute: Option<Box<AbsoluteContext>>,
}

impl Default for LaidOut {
    fn default() -> Self {
        Self {
            style: Style::DEFAULT,
            dependency: Style::DEFAULT.parent_size_dependency(),
            cache: NodeCache::default(),
            flags: 0,
            layout: Layout::with_order(0),
            absolute: None,
        }
    }
}

/// Every node's layout, and cephal's scheduler.
#[derive(Default)]
pub(crate) struct LayoutState {
    /// By node slot; an entry is reset when a node takes its slot.
    pub(crate) entries: Vec<LaidOut>,
    scheduler: Scheduler,
    /// Counts passes; also cephal's cache generation.
    pass: u32,
}

/// What a pass reads and writes besides layout's own state.
pub(crate) struct Inputs<'a> {
    pub(crate) nodes: &'a Arena<Node>,
    pub(crate) styles: &'a [BoxStyle],
    pub(crate) texts: &'a mut Arena<TextData>,
    pub(crate) widgets: &'a mut Arena<Box<dyn Widget>>,
    pub(crate) fonts: &'a mut FontSystem,
}

/// A node layout is asked about this frame, and why.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dirty {
    pub(crate) id: NodeId,
    /// Its style changed: rebuild cephal's copy, and if that changed,
    /// lay out its parent too.
    pub(crate) restyled: bool,
}

impl LayoutState {
    /// A fresh entry for the node just made in `slot`.
    pub(crate) fn reset(&mut self, slot: usize) {
        if self.entries.len() <= slot {
            self.entries.resize_with(slot + 1, LaidOut::default);
        } else {
            self.entries[slot] = LaidOut::default();
        }
    }

    /// The layout of the node in `slot`.
    pub(crate) fn get(&self, slot: usize) -> &Layout {
        &self.entries[slot].layout
    }

    /// Lays out what `dirty` reaches, with each of `roots` filling its
    /// window's `size` in logical pixels, and adds every node whose box
    /// moved or changed size to `moved`.
    pub(crate) fn run(
        &mut self,
        inputs: Inputs<'_>,
        dirty: &[Dirty],
        roots: &[(NodeId, Size)],
        moved: &mut Vec<NodeId>,
    ) {
        self.pass = self.pass.wrapping_add(1).max(1);
        let Inputs {
            nodes,
            styles,
            texts,
            widgets,
            fonts,
        } = inputs;
        let mut tree = Tree {
            nodes,
            entries: &mut self.entries,
            texts,
            widgets,
            fonts,
            moved,
            generation: self.pass,
            speculation: 0,
        };
        for &Dirty { id, restyled } in dirty {
            let Some(node) = nodes.get(id.0) else {
                continue;
            };
            let slot = id.slot();
            if restyled {
                let root_size = roots
                    .iter()
                    .find(|(root, _)| *root == id)
                    .map(|&(_, size)| size);
                let style = engine_style(&styles[slot], root_size);
                let entry = &mut tree.entries[slot];
                if entry.style != style {
                    entry.dependency = style.parent_size_dependency();
                    entry.style = style;
                    // As cephal's own tree does for an edit it can't
                    // narrow down: the node, and the container placing
                    // it.
                    if let Some(parent) = node.parent {
                        self.scheduler
                            .mark(&mut tree, engine_id(parent));
                    }
                    self.scheduler.mark(&mut tree, engine_id(id));
                }
            } else {
                self.scheduler.mark(&mut tree, engine_id(id));
            }
        }
        if let Some(&(root, _)) = roots.first()
            && !self.scheduler.is_empty()
        {
            self.scheduler.run(&mut tree, engine_id(root), false);
        }
        let initial_containing_block =
            self.scheduler.take_initial_containing_block();
        for &(root, size) in roots {
            let space = CSize {
                width: AvailableSpace::Definite(size.width as f32),
                height: AvailableSpace::Definite(size.height as f32),
            };
            compute_root_layout_incremental(
                &mut tree,
                engine_id(root),
                space,
                initial_containing_block,
            );
        }
    }
}

/// cephal's name for `id`: the same bits.
#[inline]
fn engine_id(id: NodeId) -> EngineId {
    EngineId::new(id.to_bits())
}

#[inline]
fn node_id(id: EngineId) -> NodeId {
    NodeId::from_bits(id.into())
}

/// cephal's style for a node styled `style`; a window's root fills the
/// window, `root_size`.
pub(crate) fn engine_style(
    style: &BoxStyle,
    root_size: Option<Size>,
) -> Style {
    let mut out = Style::DEFAULT;
    out.display = match style.display {
        Display::Block => CDisplay::Block,
        Display::Flex => CDisplay::Flex,
        Display::None => CDisplay::None,
    };
    out.flex_direction = match style.flex_direction {
        FlexDirection::Row => CFlexDirection::Row,
        FlexDirection::Column => CFlexDirection::Column,
        FlexDirection::RowReverse => CFlexDirection::RowReverse,
        FlexDirection::ColumnReverse => CFlexDirection::ColumnReverse,
    };
    out.flex_wrap = match style.flex_wrap {
        FlexWrap::NoWrap => CFlexWrap::NoWrap,
        FlexWrap::Wrap => CFlexWrap::Wrap,
    };
    out.align_items = style.align_items.map(align);
    out.align_self = style.align_self.map(align);
    out.justify_content = style.justify_content.map(justify);
    out.flex_grow = style.flex_grow as f32;
    out.flex_shrink = style.flex_shrink as f32;
    out.flex_basis = dimension(style.flex_basis);
    out.size = CSize {
        width: dimension(style.width),
        height: dimension(style.height),
    };
    out.min_size = CSize {
        width: auto_length(style.min_width),
        height: auto_length(style.min_height),
    };
    out.max_size = CSize {
        width: auto_length(style.max_width),
        height: auto_length(style.max_height),
    };
    out.margin = edges(style.margin, |v| {
        LengthPercentageAuto::length(v as f32)
    });
    out.padding =
        edges(style.padding, |v| LengthPercentage::length(v as f32));
    out.border = edges(style.border_width, |v| {
        LengthPercentage::length(v as f32)
    });
    out.gap = CSize {
        width: LengthPercentage::length(style.column_gap as f32),
        height: LengthPercentage::length(style.row_gap as f32),
    };
    let overflow = match style.overflow {
        Overflow::Visible => COverflow::Visible,
        // Clipped without scrolling, so it doesn't make a scroll
        // container (which would zero its automatic minimum size).
        Overflow::Hidden => COverflow::Clip,
    };
    out.overflow = Point {
        x: overflow,
        y: overflow,
    };
    if let Some(size) = root_size {
        out.size = CSize {
            width: CDimension::length(size.width as f32),
            height: CDimension::length(size.height as f32),
        };
        out.margin = cephal::Rect::splat(LengthPercentageAuto::ZERO);
    }
    out
}

fn dimension(value: Dimension) -> CDimension {
    match value {
        Dimension::Auto => CDimension::AUTO,
        Dimension::Px(px) => CDimension::length(px as f32),
        Dimension::Percent(fraction) => {
            CDimension::percent(fraction as f32)
        }
    }
}

fn auto_length(value: Dimension) -> LengthPercentageAuto {
    match value {
        Dimension::Auto => LengthPercentageAuto::AUTO,
        Dimension::Px(px) => LengthPercentageAuto::length(px as f32),
        Dimension::Percent(fraction) => {
            LengthPercentageAuto::percent(fraction as f32)
        }
    }
}

fn edges<T>(edges: Edges, f: impl Fn(f64) -> T) -> cephal::Rect<T> {
    cephal::Rect {
        left: f(edges.left),
        right: f(edges.right),
        top: f(edges.top),
        bottom: f(edges.bottom),
    }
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

fn justify(justify: Justify) -> AlignContent {
    match justify {
        Justify::Start => AlignContent::START,
        Justify::Center => AlignContent::CENTER,
        Justify::End => AlignContent::END,
        Justify::SpaceBetween => AlignContent::SPACE_BETWEEN,
        Justify::SpaceAround => AlignContent::SPACE_AROUND,
        Justify::SpaceEvenly => AlignContent::SPACE_EVENLY,
    }
}

/// The trees as cephal walks them: views hold children; text, custom and
/// movie nodes are leaves.
struct Tree<'a> {
    nodes: &'a Arena<Node>,
    entries: &'a mut [LaidOut],
    texts: &'a mut Arena<TextData>,
    widgets: &'a mut Arena<Box<dyn Widget>>,
    fonts: &'a mut FontSystem,
    moved: &'a mut Vec<NodeId>,
    generation: u32,
    speculation: u32,
}

impl Tree<'_> {
    #[inline]
    fn node(&self, id: EngineId) -> &Node {
        self.nodes
            .get(node_id(id).0)
            .expect("cephal asks only about live nodes")
    }

    #[inline]
    fn entry(&self, id: EngineId) -> &LaidOut {
        &self.entries[node_id(id).slot()]
    }

    #[inline]
    fn entry_mut(&mut self, id: EngineId) -> &mut LaidOut {
        &mut self.entries[node_id(id).slot()]
    }

    /// Whether cephal sees `node`'s children: only a view's.
    #[inline]
    fn first_child(&self, node: &Node) -> Option<NodeId> {
        match node.kind {
            Kind::View => node.first_child,
            Kind::Text(_) | Kind::Custom(_) | Kind::Movie => None,
        }
    }
}

/// A view's children, in order.
struct Children<'a> {
    nodes: &'a Arena<Node>,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = EngineId;

    #[inline]
    fn next(&mut self) -> Option<EngineId> {
        let child = self.next?;
        self.next = self
            .nodes
            .get(child.0)
            .expect("linked nodes are live")
            .next_sibling;
        Some(engine_id(child))
    }
}

impl LayoutTree for Tree<'_> {
    type ChildIter<'b>
        = Children<'b>
    where
        Self: 'b;

    fn children(&self, node: EngineId) -> Children<'_> {
        Children {
            nodes: self.nodes,
            next: self.first_child(self.node(node)),
        }
    }

    fn child_count(&self, node: EngineId) -> usize {
        self.children(node).count()
    }

    fn child_at(&self, node: EngineId, index: usize) -> EngineId {
        self.children(node)
            .nth(index)
            .expect("a child index in range")
    }

    #[inline]
    fn style(&self, node: EngineId) -> &Style {
        &self.entry(node).style
    }

    /// From what each style worked out once, not the style on every
    /// question: every child is asked this each time its container lays
    /// out.
    #[inline]
    fn query_meta(&self, node: EngineId) -> QueryMeta {
        let record = self.node(node);
        let entry = self.entry(node);
        let leaf = self.first_child(record).is_none();
        QueryMeta {
            hidden: entry.style.generates_no_box(),
            cheap_leaf: leaf
                && matches!(record.kind, Kind::View | Kind::Movie),
            dependency: entry.dependency,
            kind: match record.kind {
                _ if !leaf => EngineKind::of_container(&entry.style),
                // Text and empty boxes measure the same whatever the
                // height available.
                Kind::View | Kind::Movie | Kind::Text(_) => {
                    EngineKind::LeafIgnoringHeight
                }
                Kind::Custom(_) => EngineKind::Leaf,
            },
        }
    }

    /// Empty boxes and movies measure nothing, so they cost less to
    /// recompute than to look up; text and widgets are what the cache is
    /// for.
    #[inline]
    fn leaf_is_cheap(&self, node: EngineId) -> bool {
        matches!(self.node(node).kind, Kind::View | Kind::Movie)
    }

    #[inline]
    fn is_measured_leaf(&self, node: EngineId) -> bool {
        matches!(
            self.node(node).kind,
            Kind::Text(_) | Kind::Custom(_)
        )
    }

    fn compute_leaf(
        &mut self,
        node: EngineId,
        inputs: LayoutInput,
        _: Option<&mut cephal::compute::block::BlockContext<'_>>,
    ) -> LayoutOutput {
        match self.node(node).kind {
            Kind::Text(_) | Kind::Custom(_) => {
                compute_leaf_layout(self, node, inputs)
            }
            Kind::View | Kind::Movie => {
                compute_empty_leaf_layout(self, node, inputs)
            }
        }
    }

    fn measure(
        &mut self,
        node: EngineId,
        input: MeasureInput,
    ) -> MeasureOutput {
        let known = input.known_dimensions;
        let size = match self.node(node).kind {
            Kind::Text(key) => {
                let width = match (
                    known.width,
                    input.available_space.width,
                ) {
                    (Some(width), _)
                    | (None, AvailableSpace::Definite(width)) => {
                        Width::Definite(f64::from(width))
                    }
                    (None, AvailableSpace::MinContent) => {
                        Width::MinContent
                    }
                    (None, AvailableSpace::MaxContent) => {
                        Width::MaxContent
                    }
                };
                let text = self
                    .texts
                    .get_mut(key)
                    .expect("a live text node has its text");
                text.measure(self.fonts, width)
            }
            Kind::Custom(key) => {
                let space = |known: Option<f32>, available| match (
                    known, available,
                ) {
                    (Some(px), _)
                    | (None, AvailableSpace::Definite(px)) => {
                        Space::Definite(f64::from(px))
                    }
                    (None, AvailableSpace::MinContent) => {
                        Space::MinContent
                    }
                    (None, AvailableSpace::MaxContent) => {
                        Space::MaxContent
                    }
                };
                let available = Available {
                    width: space(
                        known.width,
                        input.available_space.width,
                    ),
                    height: space(
                        known.height,
                        input.available_space.height,
                    ),
                };
                let widget = self
                    .widgets
                    .get_mut(key)
                    .expect("a live custom node has its widget");
                widget.measure(
                    &mut MeasureCx { fonts: self.fonts },
                    available,
                )
            }
            Kind::View | Kind::Movie => Size::ZERO,
        };
        MeasureOutput::from_size(CSize {
            width: known.width.unwrap_or(size.width as f32),
            height: known.height.unwrap_or(size.height as f32),
        })
    }

    fn set_unrounded_layout(
        &mut self,
        node: EngineId,
        layout: &Layout,
    ) {
        if self.speculation > 0 {
            return;
        }
        let entry = self.entry_mut(node);
        let changed = entry.layout.location != layout.location
            || entry.layout.size != layout.size;
        entry.layout = *layout;
        if changed {
            self.moved.push(node_id(node));
        }
    }

    fn unrounded_layout(&self, node: EngineId) -> Option<Layout> {
        Some(self.entry(node).layout)
    }

    fn set_absolute_context(
        &mut self,
        node: EngineId,
        context: AbsoluteContext,
    ) {
        if self.speculation > 0 {
            return;
        }
        self.entry_mut(node).absolute = Some(Box::new(context));
    }

    fn clear_absolute_context(&mut self, node: EngineId) {
        if self.speculation > 0 {
            return;
        }
        self.entry_mut(node).absolute = None;
    }

    fn absolute_context(
        &self,
        node: EngineId,
    ) -> Option<&AbsoluteContext> {
        self.entry(node).absolute.as_deref()
    }

    fn compute_child_layout(
        &mut self,
        node: EngineId,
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

impl CacheAccess for Tree<'_> {
    #[inline]
    fn cache(&self, node: EngineId) -> &NodeCache {
        &self.entry(node).cache
    }

    #[inline]
    fn cache_mut(&mut self, node: EngineId) -> &mut NodeCache {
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

impl Incremental for Tree<'_> {
    fn parent(&self, node: EngineId) -> Option<EngineId> {
        // A node removed since it was queued has no parent here; the
        // scheduler finds it at the root's depth and skips it.
        let parent = self.nodes.get(node_id(node).0)?.parent?;
        Some(engine_id(parent))
    }

    fn depth(&self, node: EngineId) -> u32 {
        let mut depth = 0;
        let mut at =
            self.nodes.get(node_id(node).0).and_then(|n| n.parent);
        while let Some(parent) = at {
            depth += 1;
            at = self.nodes.get(parent.0).and_then(|n| n.parent);
        }
        depth
    }

    #[inline]
    fn flags(&self, node: EngineId) -> u8 {
        self.entry(node).flags
    }

    #[inline]
    fn set_flags(&mut self, node: EngineId, flags: u8) {
        self.entry_mut(node).flags = flags;
    }
}
