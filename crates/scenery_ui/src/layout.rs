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

use std::sync::Arc;

use cephal::compute::leaf::{
    compute_empty_leaf_layout, compute_leaf_layout,
};
use cephal::compute::plan::StylePlan;
use cephal::compute::{
    compute_child_layout, compute_root_layout_incremental,
};
use cephal::schedule::{DIRTY, Incremental, OOF_PASS, Scheduler};
use cephal::style::CalcId;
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
use kurbo::{Rect, Size};
use scenery_text::FontSystem;

use crate::arena::Arena;
#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::node::{Kind, Node, NodeId, first_that};
use crate::style::{
    Align, BoxStyle, Calc, ContentSize, Dimension, Display, Edges,
    FlexDirection, FlexWrap, Justify, Overflow, Position,
};
use crate::style_store::{Laid, LayoutId, StyleId, StyleStore};
use crate::text::{TextData, Width};
use crate::ui::transition::{ShownStyles, shown_layout};
use crate::widget::{Available, Held, MeasureCx, Space};

/// What layout keeps for each node.
pub(crate) struct LaidOut {
    /// What layout reads of its style: the node's own, or for a window's
    /// root, one that fills the window. Held for as long as it's here.
    style: LayoutId,
    /// What it reads instead, while a transition moves that.
    moving: Option<Box<Laid>>,
    /// What it reads before either, while anchors place the node.
    placed: Option<Box<Laid>>,
    cache: NodeCache,
    /// cephal's scheduling flags.
    flags: u8,
    /// Where cephal put the node's box, relative to its parent's.
    pub(crate) layout: Layout,
    /// The out-of-flow boxes it placed, as cephal records them.
    absolute: Option<Box<AbsoluteContext>>,
}

impl LaidOut {
    /// What layout reads that is this node's alone, if there is any.
    #[inline]
    fn own(&self) -> Option<&Laid> {
        self.placed.as_deref().or(self.moving.as_deref())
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
    pub(crate) store: &'a mut StyleStore,
    pub(crate) styles: &'a [StyleId],
    /// What nodes show that isn't their style.
    pub(crate) shown: &'a ShownStyles,
    pub(crate) texts: &'a mut Arena<TextData>,
    pub(crate) widgets: &'a mut Arena<Held>,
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
            placed: None,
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
    /// window's `size` in logical pixels, and notes what that `changes`.
    pub(crate) fn run(
        &mut self,
        inputs: Inputs<'_>,
        dirty: &[Dirty],
        roots: &[(NodeId, Size)],
        changes: Changes<'_>,
    ) {
        self.pass = self.pass.wrapping_add(1).max(1);
        let Inputs {
            nodes,
            styles,
            shown,
            ..
        } = inputs;
        let mut tree =
            Tree::new(&mut self.entries, self.pass, inputs, changes);
        for &Dirty {
            id,
            restyled,
            changed,
        } in dirty
        {
            if nodes.get(id.0).is_none() {
                continue;
            }
            let slot = id.slot();
            if restyled {
                let own = styles[slot];
                let root = roots.iter().find(|(root, _)| *root == id);
                // A root fills its window whatever its style says.
                let fill = |style: &BoxStyle, size: Size| BoxStyle {
                    width: Dimension::Px(size.width),
                    height: Dimension::Px(size.height),
                    margin: Edges::NONE,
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
                    let owner = CalcOwner::node(slot);
                    Box::new(match root {
                        Some(&(_, size)) => {
                            Laid::new(&fill(style, size), owner)
                        }
                        None => Laid::new(style, owner),
                    })
                });
                // Where anchors put it goes when they no longer do.
                let boxed = shown
                    .boxed(slot)
                    .unwrap_or_else(|| tree.store.get(own));
                let entry = &mut tree.entries[slot];
                let unplaced = if boxed.display == Display::None
                    || !boxed.is_anchored()
                {
                    entry.placed.take()
                } else {
                    None
                };
                let before =
                    std::mem::replace(&mut entry.style, style);
                let moved =
                    std::mem::replace(&mut entry.moving, moving);
                let was = unplaced.as_deref().or(moved.as_deref());
                let stale = if entry.placed.is_some() {
                    // Its anchors still say what layout reads, and are
                    // yet to say it of the new style.
                    Stale::All
                } else if before == style
                    && was.is_none()
                    && entry.moving.is_none()
                {
                    Stale::Nothing
                } else {
                    tree.stale(engine_id(id), was, before)
                };
                tree.store.release_layout(before);
                stale.mark(
                    &mut self.scheduler,
                    &mut tree,
                    engine_id(id),
                );
            }
            if changed {
                self.scheduler.mark(&mut tree, engine_id(id));
            }
        }
        lay_out(&mut self.scheduler, &mut tree, roots);
    }

    /// Has layout read what is given for each of `boxes`, out of the flow,
    /// before its style, or its style again for `None`, and lays out what
    /// that changes.
    pub(crate) fn place(
        &mut self,
        inputs: Inputs<'_>,
        boxes: &mut Vec<(NodeId, Option<Box<Laid>>)>,
        roots: &[(NodeId, Size)],
        changes: Changes<'_>,
    ) {
        self.pass = self.pass.wrapping_add(1).max(1);
        let mut tree =
            Tree::new(&mut self.entries, self.pass, inputs, changes);
        for (id, laid) in boxes.drain(..) {
            let node = engine_id(id);
            if tree.laid(node).engine.generates_no_box()
                || tree.nodes.get(id.0).is_none()
            {
                tree.entry_mut(node).placed = laid;
                continue;
            }
            let entry = tree.entry_mut(node);
            let placed = std::mem::replace(&mut entry.placed, laid);
            let entry = tree.entry(node);
            let was = placed.as_deref().or(entry.moving.as_deref());
            let stale = tree.stale(node, was, entry.style);
            stale.mark(&mut self.scheduler, &mut tree, node);
        }
        lay_out(&mut self.scheduler, &mut tree, roots);
    }

    /// Whether anchors place the node in `slot`.
    pub(crate) fn is_placed(&self, slot: usize) -> bool {
        self.entries[slot].placed.is_some()
    }

    /// How far what is in the flow of the node in `slot` reaches, from the
    /// corner of its padding box.
    pub(crate) fn inflow_reach(&self, slot: usize) -> Size {
        let entry = &self.entries[slot];
        let reach = match entry.cache.final_output() {
            Some(output) => output.inflow_overflow_rect,
            None => entry.layout.scrollable_overflow_rect,
        };
        Size::new(reach.right.into(), reach.bottom.into())
    }
}

/// What a pass changed.
pub(crate) struct Changes<'a> {
    /// Every node whose box moved or changed size.
    pub(crate) moved: &'a mut Vec<NodeId>,
    /// Every other scroll container whose content changed how far it
    /// reaches.
    pub(crate) overflowed: &'a mut Vec<NodeId>,
    /// Every node given a layout, if they are asked for.
    #[cfg(feature = "devtools")]
    pub(crate) laid_out: Option<&'a mut Vec<NodeId>>,
}

/// Lays out what is marked in `scheduler`, in windows whose `roots` fill
/// them.
fn lay_out(
    scheduler: &mut Scheduler,
    tree: &mut Tree<'_>,
    roots: &[(NodeId, Size)],
) {
    if let Some(&(root, _)) = roots.first()
        && !scheduler.is_empty()
    {
        scheduler.run(tree, engine_id(root), false);
    }
    let initial_containing_block =
        scheduler.take_initial_containing_block();
    for &(root, size) in roots {
        let space = CSize {
            width: AvailableSpace::Definite(size.width as f32),
            height: AvailableSpace::Definite(size.height as f32),
        };
        compute_root_layout_incremental(
            tree,
            engine_id(root),
            space,
            initial_containing_block,
        );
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

/// Whose calculations cephal's names for them say they are: an interned
/// layout's, or those of a node that has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CalcOwner(u32);

impl CalcOwner {
    /// Set for a node's own.
    const MOVING: u32 = 1 << 27;
    /// Enough to count a style's lengths, which are 15.
    const COUNT_BITS: u32 = 4;

    /// The interned layout `index`.
    pub(crate) fn layout(index: u32) -> Self {
        assert!(index < Self::MOVING, "fewer than 2^27 layouts");
        Self(index)
    }

    /// The node in `slot`, while a transition moves it or anchors place it.
    pub(crate) fn node(slot: usize) -> Self {
        let slot = u32::try_from(slot).unwrap_or(u32::MAX);
        assert!(slot < Self::MOVING, "fewer than 2^27 nodes");
        Self(slot | Self::MOVING)
    }

    /// cephal's name for the calculation at `at` among its owner's.
    fn name(self, at: usize) -> CalcId {
        debug_assert!(at < 1 << Self::COUNT_BITS);
        CalcId(self.0 << Self::COUNT_BITS | at as u32)
    }

    /// Whose `name` is, and which of its.
    fn of(name: CalcId) -> (Self, usize) {
        let at = name.0 & ((1 << Self::COUNT_BITS) - 1);
        (Self(name.0 >> Self::COUNT_BITS), at as usize)
    }
}

/// A length that only layout can finish: it has a percentage in it.
#[derive(PartialEq)]
pub(crate) struct Calculated {
    calc: Arc<Calc>,
    /// The least it can be: a size is never negative.
    least: f64,
}

/// A style's lengths as cephal takes them, keeping its calculations.
struct Lengths {
    owner: CalcOwner,
    calcs: Vec<Calculated>,
}

impl Lengths {
    fn calc(&mut self, calc: &Arc<Calc>, least: f64) -> CalcId {
        let name = self.owner.name(self.calcs.len());
        self.calcs.push(Calculated {
            calc: calc.clone(),
            least,
        });
        name
    }

    fn size(&mut self, value: &Dimension) -> CDimension {
        match value {
            _ if value.has_anchors() => {
                self.size(&unanchored(value, Dimension::Auto))
            }
            Dimension::Auto => CDimension::AUTO,
            Dimension::Px(px) => CDimension::length(*px as f32),
            Dimension::Percent(fraction) => {
                CDimension::percent(*fraction as f32)
            }
            Dimension::Calc(calc) => {
                CDimension::calc(self.calc(calc, 0.0))
            }
            Dimension::Content(size) => match size {
                ContentSize::Min => CDimension::MIN_CONTENT,
                ContentSize::Max => CDimension::MAX_CONTENT,
                ContentSize::Fit => CDimension::FIT_CONTENT,
            },
        }
    }

    /// The least or most a size can be.
    fn limit(&mut self, value: &Dimension) -> LengthPercentageAuto {
        self.length(value, 0.0)
    }

    /// An offset or a margin, which may be negative.
    fn offset(&mut self, value: &Dimension) -> LengthPercentageAuto {
        self.length(value, f64::NEG_INFINITY)
    }

    fn length(
        &mut self,
        value: &Dimension,
        least: f64,
    ) -> LengthPercentageAuto {
        type Length = LengthPercentageAuto;
        match value {
            _ if value.has_anchors() => self
                .length(&unanchored(value, Dimension::Auto), least),
            Dimension::Auto | Dimension::Content(_) => Length::AUTO,
            Dimension::Px(px) => Length::length(*px as f32),
            Dimension::Percent(fraction) => {
                Length::percent(*fraction as f32)
            }
            Dimension::Calc(calc) => {
                Length::calc(self.calc(calc, least))
            }
        }
    }
}

/// `value` where there are no anchors: what it says to use then, or else
/// `unset`. The nodes that have one are placed again once it is known
/// where it is.
#[cold]
fn unanchored(value: &Dimension, unset: Dimension) -> Dimension {
    value.with_anchors(|_, _| None).unwrap_or(unset)
}

/// cephal's style for a node styled `style`, and the calculations in it,
/// which are `owner`'s.
pub(crate) fn engine_style(
    style: &BoxStyle,
    owner: CalcOwner,
) -> (Style, Vec<Calculated>) {
    let mut lengths = Lengths {
        owner,
        calcs: Vec::new(),
    };
    let mut out = Style::DEFAULT;
    out.display = match style.display {
        Display::Block => CDisplay::Block,
        Display::Flex => CDisplay::Flex,
        Display::None => CDisplay::None,
    };
    out.position = match style.position {
        // What is `absolute` in a box that is moved is placed against it,
        // as if it were positioned. Its own `inset` still does nothing.
        Position::Static if style.translate.is_some() => {
            CPosition::Relative
        }
        Position::Static => CPosition::Static,
        Position::Relative => CPosition::Relative,
        Position::Absolute => CPosition::Absolute,
        Position::Fixed => CPosition::Fixed,
    };
    if style.position != Position::Static {
        out.inset = edges(&style.inset, |v| lengths.offset(v));
    }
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
    out.justify_self = style.justify_self.map(align);
    out.justify_content = style.justify_content.map(justify);
    out.flex_grow = style.flex_grow as f32;
    out.flex_shrink = style.flex_shrink as f32;
    out.flex_basis = lengths.size(&style.flex_basis);
    out.size = CSize {
        width: lengths.size(&style.width),
        height: lengths.size(&style.height),
    };
    out.min_size = CSize {
        width: lengths.limit(&style.min_width),
        height: lengths.limit(&style.min_height),
    };
    out.max_size = CSize {
        width: lengths.limit(&style.max_width),
        height: lengths.limit(&style.max_height),
    };
    out.margin = edges(&style.margin, |v| match v.has_anchors() {
        true => lengths.offset(&unanchored(v, Dimension::Px(0.0))),
        false => lengths.offset(v),
    });
    out.padding = edges(&style.padding, |v| {
        LengthPercentage::length(*v as f32)
    });
    out.border = edges(&style.border_width, |v| {
        LengthPercentage::length(*v as f32)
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
    (out, lengths.calcs)
}

fn edges<'a, T, U>(
    edges: &'a Edges<T>,
    mut f: impl FnMut(&'a T) -> U,
) -> cephal::Rect<U> {
    cephal::Rect {
        left: f(&edges.left),
        right: f(&edges.right),
        top: f(&edges.top),
        bottom: f(&edges.bottom),
    }
}

fn align(align: Align) -> AlignItems {
    match align {
        Align::Start => AlignItems::START,
        // Over its anchor only once it is known where that is.
        Align::Center | Align::AnchorCenter => AlignItems::CENTER,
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

/// What a change to what layout reads of a node's style has laid out again.
///
/// These are the rules of cephal's own tree (`Tree::set_style`), which it
/// doesn't offer to others. They follow from who reads each property. The
/// rest of what a change reaches, cephal's scheduler finds by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stale {
    Nothing,
    /// Where its parent puts it, or records that it would be in the flow.
    /// The node's own layout stands.
    Parent,
    /// Where its containing block puts it, out of the flow. The node's own
    /// layout stands, and so does all that is in the flow.
    Place,
    /// Its own layout, out of the flow, and so its place too.
    OutOfFlow,
    /// Its own layout and its parent's.
    All,
}

impl Stale {
    /// What a node with a parent has laid out again, once layout reads `is`
    /// where it read `was`.
    fn between(was: &Laid, is: &Laid) -> Self {
        let (before, after) = (&was.engine, &is.engine);
        // Styles of one owner name their calculations alike, whatever is
        // in them. Those of two never do, so `engine` tells them apart.
        let recalculated =
            was.owner == is.owner && was.calcs != is.calcs;
        if before == after && !recalculated {
            return Self::Nothing;
        }
        // Only what places the node reads these. A property that cephal
        // adds is taken to be read by the node, until it is listed here.
        let inside = recalculated
            || was.dependency != is.dependency
            || *before
                != Style {
                    inset: before.inset,
                    align_self: before.align_self,
                    justify_self: before.justify_self,
                    flex_grow: before.flex_grow,
                    flex_shrink: before.flex_shrink,
                    flex_basis: before.flex_basis,
                    grid_row: before.grid_row,
                    grid_column: before.grid_column,
                    ..after.clone()
                };
        // Its parent records where it would be in the flow, which goes by
        // how it is aligned.
        let stays_out = before.position.is_out_of_flow()
            && before.position == after.position
            && !before.generates_no_box()
            && !after.generates_no_box()
            && before.align_self == after.align_self
            && before.justify_self == after.justify_self
            && before.direction == after.direction
            && before.grid_row == after.grid_row
            && before.grid_column == after.grid_column;
        match (inside, stays_out) {
            (false, false) => Self::Parent,
            (false, true) => Self::Place,
            (true, true) => Self::OutOfFlow,
            (true, false) => Self::All,
        }
    }

    /// Has `scheduler` lay it out again for `node`.
    fn mark(
        self,
        scheduler: &mut Scheduler,
        tree: &mut Tree<'_>,
        node: EngineId,
    ) {
        match self {
            Self::Nothing => {}
            Self::Place | Self::OutOfFlow => {
                if self == Self::OutOfFlow {
                    // Rather than marked: its containing block asks it
                    // anew, so its old answers aren't worked out first.
                    tree.cache_mut(node).clear();
                }
                let block = tree.containing_block(node);
                scheduler.mark_containing_block(tree, block);
            }
            Self::Parent | Self::All => {
                if let Some(parent) = Incremental::parent(tree, node)
                {
                    scheduler.mark(tree, parent);
                }
                if self == Self::All {
                    scheduler.mark(tree, node);
                }
            }
        }
    }
}

/// The trees as cephal walks them: divs hold children; text, custom and
/// surface nodes are leaves.
struct Tree<'a> {
    nodes: &'a Arena<Node>,
    entries: &'a mut [LaidOut],
    store: &'a mut StyleStore,
    texts: &'a mut Arena<TextData>,
    widgets: &'a mut Arena<Held>,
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

impl<'a> Tree<'a> {
    fn new(
        entries: &'a mut [LaidOut],
        generation: u32,
        inputs: Inputs<'a>,
        changes: Changes<'a>,
    ) -> Self {
        Self {
            nodes: inputs.nodes,
            entries,
            store: inputs.store,
            texts: inputs.texts,
            widgets: inputs.widgets,
            #[cfg(feature = "text-input")]
            fields: inputs.fields,
            fonts: inputs.fonts,
            moved: changes.moved,
            overflowed: changes.overflowed,
            #[cfg(feature = "devtools")]
            laid_out: changes.laid_out,
            generation,
            speculation: 0,
        }
    }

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
        match entry.own() {
            Some(own) => own,
            None => self.store.layout(entry.style),
        }
    }

    #[inline]
    fn entry_mut(&mut self, id: EngineId) -> &mut LaidOut {
        &mut self.entries[node_id(id).slot()]
    }

    /// What `node` has laid out again, now that layout doesn't read `was`,
    /// which was its own, or else `style`.
    fn stale(
        &self,
        node: EngineId,
        was: Option<&Laid>,
        style: LayoutId,
    ) -> Stale {
        let Some(parent) = Incremental::parent(self, node) else {
            return Stale::All;
        };
        // Its parent is to lay out all it has anyway, as that of a new node
        // is, so there is little to win by looking closer.
        if self.flags(parent) & (DIRTY | OOF_PASS) == DIRTY {
            return Stale::All;
        }
        let was = was.unwrap_or_else(|| self.store.layout(style));
        Stale::between(was, self.laid(node))
    }

    /// Whether cephal sees `node`'s children: only a div's.
    #[inline]
    fn first_child(&self, node: &Node) -> Option<NodeId> {
        match node.kind {
            Kind::Div => first_that(
                self.nodes,
                |n| !n.is_marker(),
                node.first_child,
                |n| n.next_sibling,
            ),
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

    fn resolve_calc(&self, name: CalcId, basis: f32) -> f32 {
        let (owner, at) = CalcOwner::of(name);
        let laid = if owner.0 & CalcOwner::MOVING == 0 {
            self.store.layout_at(owner.0)
        } else {
            let slot = owner.0 & !CalcOwner::MOVING;
            self.entries[slot as usize]
                .own()
                .expect("only what a node has of its own is named so")
        };
        let Calculated { calc, least } = &laid.calcs[at];
        calc.at(basis.into()).max(*least) as f32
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
                widget.widget.measure(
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

/// Where the content of a box is in it.
pub(crate) fn content_box(layout: &Layout) -> Rect {
    let (border, padding) = (&layout.border, &layout.padding);
    let left = f64::from(border.left + padding.left);
    let top = f64::from(border.top + padding.top);
    let right = f64::from(border.right + padding.right);
    let bottom = f64::from(border.bottom + padding.bottom);
    let width = f64::from(layout.size.width) - left - right;
    let height = f64::from(layout.size.height) - top - bottom;
    let size = Size::new(width.max(0.0), height.max(0.0));
    Rect::from_origin_size((left, top), size)
}
