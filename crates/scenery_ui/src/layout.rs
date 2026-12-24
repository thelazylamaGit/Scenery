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
use cephal::compute::plan::StylePlan;
use cephal::compute::{
    compute_child_layout, compute_root_layout_incremental,
};
use cephal::schedule::{Incremental, Scheduler};
use cephal::style::{
    AlignContent, AlignItems, Dimension as CDimension,
    Display as CDisplay, FlexDirection as CFlexDirection,
    FlexWrap as CFlexWrap, LengthPercentage, LengthPercentageAuto,
    Overflow as COverflow, Position as CPosition,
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
#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::node::{Kind, Node, NodeId, past_markers};
use crate::style::{
    Align, BoxStyle, Dimension, Display, Edges, FlexDirection,
    FlexWrap, Justify, Overflow, Position,
};
use crate::style_store::{Laid, LayoutId, StyleId, StyleStore};
use crate::text::{TextData, Width};
use crate::ui::transition::{ShownStyles, shown_layout};
use crate::widget::{Available, MeasureCx, Space, Widget};

/// What layout keeps for each node.
pub(crate) struct LaidOut {
    /// What layout reads of its style: the node's own, or for a window's
    /// root, one that fills the window. Held for as long as it's here.
    style: LayoutId,
    /// What it reads instead, while a transition moves that.
    moving: Option<Box<Laid>>,
    cache: NodeCache,
    /// cephal's scheduling flags.
    flags: u8,
    /// Where cephal put the node's box, relative to its parent's.
    pub(crate) layout: Layout,
    /// The out-of-flow boxes it placed, as cephal records them.
    absolute: Option<Box<AbsoluteContext>>,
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
    pub(crate) store: &'a mut StyleStore,
    pub(crate) styles: &'a [StyleId],
    /// What nodes show that isn't their style.
    pub(crate) shown: &'a ShownStyles,
    pub(crate) texts: &'a mut Arena<TextData>,
    pub(crate) widgets: &'a mut Arena<Box<dyn Widget>>,
    #[cfg(feature = "text-input")]
    pub(crate) fields: &'a mut Arena<Field>,
    pub(crate) fonts: &'a mut FontSystem,
}

/// A node layout is asked about this frame, and why.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dirty {
    pub(crate) id: NodeId,
    /// Its style changed: if what layout reads changed, lay it and its
    /// parent out.
    pub(crate) restyled: bool,
    /// Its content or children changed: lay it out whatever its style.
    pub(crate) changed: bool,
}

impl LayoutState {
    /// A fresh entry for the node just made in `slot`, styled `style`,
    /// which the entry holds.
    pub(crate) fn reset(&mut self, slot: usize, style: LayoutId) {
        let entry = LaidOut {
            style,
            moving: None,
            cache: NodeCache::default(),
            flags: 0,
            layout: Layout::with_order(0),
            absolute: None,
        };
        if let Some(old) = self.entries.get_mut(slot) {
            *old = entry;
        } else {
            assert_eq!(
                self.entries.len(),
                slot,
                "slots fill in order"
            );
            self.entries.push(entry);
        }
    }

    /// Lets go of what the removed node in `slot` held.
    pub(crate) fn release(
        &mut self,
        slot: usize,
        store: &mut StyleStore,
    ) {
        store.release_layout(self.entries[slot].style);
    }

    /// The layout of the node in `slot`.
    pub(crate) fn get(&self, slot: usize) -> &Layout {
        &self.entries[slot].layout
    }

    /// Lays out what `dirty` reaches, with each of `roots` filling its
    /// window's `size` in logical pixels, and adds every node whose box
    /// moved or changed size to `moved`, and every other scroll container
    /// whose content changed how far it reaches to `overflowed`.
    pub(crate) fn run(
        &mut self,
        inputs: Inputs<'_>,
        dirty: &[Dirty],
        roots: &[(NodeId, Size)],
        moved: &mut Vec<NodeId>,
        overflowed: &mut Vec<NodeId>,
        #[cfg(feature = "devtools")] laid_out: Option<
            &mut Vec<NodeId>,
        >,
    ) {
        self.pass = self.pass.wrapping_add(1).max(1);
        let Inputs {
            nodes,
            store,
            styles,
            shown,
            texts,
            widgets,
            #[cfg(feature = "text-input")]
            fields,
            fonts,
        } = inputs;
        let mut tree = Tree {
            nodes,
            entries: &mut self.entries,
            store,
            texts,
            widgets,
            #[cfg(feature = "text-input")]
            fields,
            fonts,
            moved,
            overflowed,
            #[cfg(feature = "devtools")]
            laid_out,
            generation: self.pass,
            speculation: 0,
        };
        for &Dirty {
            id,
            restyled,
            changed,
        } in dirty
        {
            let Some(node) = nodes.get(id.0) else {
                continue;
            };
            let slot = id.slot();
            if restyled {
                let own = styles[slot];
                let root = roots.iter().find(|(root, _)| *root == id);
                // A root fills its window whatever its style says.
                let fill = |style: &BoxStyle, size: Size| BoxStyle {
                    width: Dimension::Px(size.width),
                    height: Dimension::Px(size.height),
                    margin: Edges::all(Dimension::ZERO),
                    position: Position::Static,
                    ..style.clone()
                };
                let style = match root {
                    Some(&(_, size)) => {
                        let style = fill(tree.store.get(own), size);
                        tree.store.intern_layout(&style)
                    }
                    None => tree.store.hold_layout_of(own),
                };
                let moving = shown_layout(
                    shown, tree.store, own, slot,
                )
                .map(|style| {
                    Box::new(match root {
                        Some(&(_, size)) => {
                            Laid::new(&fill(style, size))
                        }
                        None => Laid::new(style),
                    })
                });
                let entry = &mut tree.entries[slot];
                let before =
                    std::mem::replace(&mut entry.style, style);
                let moves =
                    moving.is_some() || entry.moving.is_some();
                entry.moving = moving;
                tree.store.release_layout(before);
                if before != style || moves {
                    // As cephal's own tree does for an edit it can't
                    // narrow down: the node, and the container placing
                    // it.
                    if let Some(parent) = node.parent {
                        self.scheduler
                            .mark(&mut tree, engine_id(parent));
                    }
                    self.scheduler.mark(&mut tree, engine_id(id));
                }
            }
            if changed {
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

/// cephal's style for a node styled `style`.
pub(crate) fn engine_style(style: &BoxStyle) -> Style {
    let mut out = Style::DEFAULT;
    out.display = match style.display {
        Display::Block => CDisplay::Block,
        Display::Flex => CDisplay::Flex,
        Display::None => CDisplay::None,
    };
    out.position = match style.position {
        Position::Static => CPosition::Static,
        Position::Relative => CPosition::Relative,
        Position::Absolute => CPosition::Absolute,
        Position::Fixed => CPosition::Fixed,
    };
    out.inset = edges(style.inset, auto_length);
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
    out.margin = edges(style.margin, auto_length);
    out.padding =
        edges(style.padding, |v| LengthPercentage::length(v as f32));
    out.border = edges(style.border_width, |v| {
        LengthPercentage::length(v as f32)
    });
    out.gap = CSize {
        width: LengthPercentage::length(style.column_gap as f32),
        height: LengthPercentage::length(style.row_gap as f32),
    };
    let overflow = |axis| match axis {
        Overflow::Visible => COverflow::Visible,
        // A scroll container, with an automatic minimum size of zero.
        // Scrollbars float over the content, so keep no room for one.
        Overflow::Hidden | Overflow::Scroll | Overflow::Auto => {
            COverflow::Hidden
        }
        Overflow::Clip => COverflow::Clip,
    };
    out.overflow = Point {
        x: overflow(style.overflow_x),
        y: overflow(style.overflow_y),
    };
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

fn edges<T, U>(
    edges: Edges<T>,
    f: impl Fn(T) -> U,
) -> cephal::Rect<U> {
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
        Align::FlexStart => AlignItems::FLEX_START,
        Align::FlexEnd => AlignItems::FLEX_END,
        Align::Stretch => AlignItems::STRETCH,
        Align::Baseline => AlignItems::BASELINE,
    }
}

fn justify(justify: Justify) -> AlignContent {
    match justify {
        Justify::Start => AlignContent::START,
        Justify::Center => AlignContent::CENTER,
        Justify::End => AlignContent::END,
        Justify::FlexStart => AlignContent::FLEX_START,
        Justify::FlexEnd => AlignContent::FLEX_END,
        Justify::SpaceBetween => AlignContent::SPACE_BETWEEN,
        Justify::SpaceAround => AlignContent::SPACE_AROUND,
        Justify::SpaceEvenly => AlignContent::SPACE_EVENLY,
    }
}

/// The trees as cephal walks them: divs hold children; text, custom and
/// surface nodes are leaves.
struct Tree<'a> {
    nodes: &'a Arena<Node>,
    entries: &'a mut [LaidOut],
    store: &'a mut StyleStore,
    texts: &'a mut Arena<TextData>,
    widgets: &'a mut Arena<Box<dyn Widget>>,
    #[cfg(feature = "text-input")]
    fields: &'a mut Arena<Field>,
    fonts: &'a mut FontSystem,
    moved: &'a mut Vec<NodeId>,
    overflowed: &'a mut Vec<NodeId>,
    /// Every node given a layout, if they are asked for.
    #[cfg(feature = "devtools")]
    laid_out: Option<&'a mut Vec<NodeId>>,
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

    /// What layout reads of `id`'s style.
    #[inline]
    fn laid(&self, id: EngineId) -> &Laid {
        let entry = self.entry(id);
        match &entry.moving {
            Some(moving) => moving,
            None => self.store.layout(entry.style),
        }
    }

    #[inline]
    fn entry_mut(&mut self, id: EngineId) -> &mut LaidOut {
        &mut self.entries[node_id(id).slot()]
    }

    /// Whether cephal sees `node`'s children: only a div's.
    #[inline]
    fn first_child(&self, node: &Node) -> Option<NodeId> {
        match node.kind {
            Kind::Div => {
                past_markers(self.nodes, node.first_child, |n| {
                    n.next_sibling
                })
            }
            Kind::Text(_)
            | Kind::Custom(_)
            | Kind::Surface
            | Kind::Marker => None,
            #[cfg(feature = "text-input")]
            Kind::Field(_) => None,
        }
    }
}

/// A div's children, in order.
struct Children<'a> {
    nodes: &'a Arena<Node>,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = EngineId;

    #[inline]
    fn next(&mut self) -> Option<EngineId> {
        loop {
            let child = self.next?;
            let node = self
                .nodes
                .get(child.0)
                .expect("linked nodes are live");
            self.next = node.next_sibling;
            if !node.is_marker() {
                return Some(engine_id(child));
            }
        }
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
        &self.laid(node).engine
    }

    #[inline]
    fn style_plan(&self, node: EngineId) -> Option<&StylePlan> {
        self.laid(node).plan.as_ref()
    }

    /// From what each style worked out once, not the style on every
    /// question: every child is asked this each time its container lays
    /// out.
    #[inline]
    fn query_meta(&self, node: EngineId) -> QueryMeta {
        let record = self.node(node);
        let style = self.laid(node);
        let leaf = self.first_child(record).is_none();
        QueryMeta {
            hidden: style.engine.generates_no_box(),
            cheap_leaf: leaf
                && matches!(record.kind, Kind::Div | Kind::Surface),
            dependency: style.dependency,
            kind: match record.kind {
                _ if !leaf => style.container,
                // Text and empty boxes measure the same whatever the
                // height available.
                Kind::Div
                | Kind::Surface
                | Kind::Text(_)
                | Kind::Marker => EngineKind::LeafIgnoringHeight,
                #[cfg(feature = "text-input")]
                Kind::Field(_) => EngineKind::LeafIgnoringHeight,
                Kind::Custom(_) => EngineKind::Leaf,
            },
        }
    }

    /// Empty boxes and surfaces measure nothing, so they cost less to
    /// recompute than to look up; text and widgets are what the cache is
    /// for.
    #[inline]
    fn leaf_is_cheap(&self, node: EngineId) -> bool {
        matches!(self.node(node).kind, Kind::Div | Kind::Surface)
    }

    #[inline]
    fn is_measured_leaf(&self, node: EngineId) -> bool {
        !matches!(
            self.node(node).kind,
            Kind::Div | Kind::Surface | Kind::Marker
        )
    }

    fn compute_leaf(
        &mut self,
        node: EngineId,
        inputs: LayoutInput,
        _: Option<&mut cephal::compute::block::BlockContext<'_>>,
    ) -> LayoutOutput {
        match self.node(node).kind {
            Kind::Div | Kind::Surface | Kind::Marker => {
                compute_empty_leaf_layout(self, node, inputs)
            }
            _ => compute_leaf_layout(self, node, inputs),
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
            #[cfg(feature = "text-input")]
            Kind::Field(key) => {
                let available = match input.available_space.width {
                    AvailableSpace::Definite(px) => f64::from(px),
                    _ => f64::INFINITY,
                };
                let field = self
                    .fields
                    .get_mut(key)
                    .expect("a live field node has its field");
                let known = known.width.map(f64::from);
                field.measure(self.fonts, known, available)
            }
            Kind::Div | Kind::Surface | Kind::Marker => Size::ZERO,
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
        let overflowed = entry.layout.scrollable_overflow_rect
            != layout.scrollable_overflow_rect;
        entry.layout = *layout;
        // The roots are placed in every pass, with something to do or
        // not.
        #[cfg(feature = "devtools")]
        if (changed || overflowed || self.node(node).parent.is_some())
            && let Some(laid_out) = &mut self.laid_out
        {
            laid_out.push(node_id(node));
        }
        if changed {
            self.moved.push(node_id(node));
        } else if overflowed {
            let overflow = self.style(node).overflow;
            if overflow.x.is_scroll_container()
                || overflow.y.is_scroll_container()
            {
                self.overflowed.push(node_id(node));
            }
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

    fn take_absolute_context(
        &mut self,
        node: EngineId,
    ) -> Option<AbsoluteContext> {
        self.entry_mut(node).absolute.take().map(|context| *context)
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
