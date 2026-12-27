//! The [`Ui`]: its nodes, its windows, and the changes made to its trees.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use kurbo::{Rect, Size};
#[cfg(feature = "reactive")]
use reactive_graph::owner::Owner;
use scenery_render::{Damage, DisplayList};
use scenery_text::FontSystem;
#[cfg(feature = "reactive")]
use scenery_ui_style::Declaration;
use scenery_ui_style::{Difference, Inherited, Tag, Uses};

use crate::access::Access;
use crate::arena::Arena;
use crate::element::{
    Child, ChildKind, Element, ElementKind, IntoNode, NodeProps,
};
use crate::event::Handlers;
use crate::flags::Flags;
use crate::layout::LayoutState;
use crate::node::{Kind, Node, NodeId, NodeKind};
use crate::paint::Place;
use crate::popup::Popup;
#[cfg(feature = "reactive")]
use crate::reactive::binding::Bindings;
use crate::space::Spaces;
use crate::style::{
    BoxStyle, Class, ColorScheme, Style, Stylesheet, TextStyle,
};
use crate::style_store::{StyleId, StyleStore};
use crate::text::TextData;
use crate::widget::{Held, Widget};

mod access;
mod anchor;
mod backdrop;
mod cascade;
#[cfg(feature = "devtools")]
mod change;
mod clock;
mod component;
mod focus;
mod focusgroup;
mod frame;
mod has;
mod hit;
mod input;
#[cfg(feature = "devtools")]
pub(crate) mod inspect;
mod interest;
mod label;
mod motion;
mod pseudo;
#[cfg(feature = "hot-reload")]
mod reload;
#[cfg(feature = "devtools")]
mod report;
mod restyle;
#[cfg(feature = "reactive")]
mod rows;
mod scroll;
mod scrollbar;
mod timeout;
mod tooltip;
mod top;
mod user_agent {
    crate::include_css!("user_agent.css");
}
#[cfg(feature = "text-input")]
mod select;
pub(crate) mod transition;
#[cfg(feature = "text-input")]
mod typing;
mod zoom;

use cascade::Declared;
pub(crate) use hit::EMPTY;
#[cfg(feature = "hot-reload")]
pub use reload::ReloadError;
#[cfg(feature = "reactive")]
pub(crate) use rows::{Placed, Seen};
pub use scrollbar::{
    ScrollbarLook, ScrollbarSize, ScrollbarStyle, ScrollbarVisibility,
};
pub use timeout::TimeoutId;
#[cfg(feature = "text-input")]
pub use typing::ClipboardRequest;

/// A user interface: every node of every window, in one arena, linked into
/// trees.
///
/// Each window has a root, its content. Popovers and dialogs open over all
/// of it from wherever they are in the tree (CSS's top layer): see
/// [`show_popover`](Self::show_popover). Nodes are put in with
/// [`mount`](Self::mount), moved with [`append`](Self::append) and
/// [`insert_before`](Self::insert_before), keeping their state, and taken
/// out with [`remove`](Self::remove).
///
/// [`frame`](Self::frame) brings everything up to date, doing only the
/// work changes since the last frame need: layout, placing nodes in
/// their windows, recording what changed nodes draw, and working out
/// each window's [`damage`](Self::damage). [`paint`](Self::paint) then
/// draws a window, and [`input`](Self::input) sends its events to the
/// nodes in it.
pub struct Ui {
    nodes: Arena<Node>,
    texts: Arena<TextData>,
    widgets: Arena<Held>,
    windows: Vec<Window>,
    /// Every distinct box style, once.
    store: StyleStore,
    /// Every node's box style, by slot.
    styles: Vec<StyleId>,
    /// What each node was styled with, by slot; `None` if nothing.
    declared: Vec<Option<Box<Declared>>>,
    /// The sheets added, whose rules that name no class apply.
    sheets: Vec<&'static Stylesheet>,
    /// The sheets in use, added or not, that name elements.
    named_sheets: Vec<&'static Stylesheet>,
    /// What is asked about what is in nodes.
    has: has::Has,
    /// Whether the user asked for less motion.
    reduced_motion: bool,
    /// The colours the user prefers.
    color_scheme: ColorScheme,
    /// Whether any node has had a class with rules in an `@media`.
    uses_media: bool,
    /// Whether any node has had a class, or a sheet added a `:root`, with
    /// rules in `@starting-style`.
    uses_starting: bool,
    /// Whether any node was ever a label, or a focusgroup: if not, input
    /// needn't look for them.
    uses_labels: bool,
    uses_focusgroups: bool,
    /// The thread that reads sheets again, if there is one.
    #[cfg(feature = "hot-reload")]
    reloader: Option<reload::Reloader>,
    /// What nodes that move between two styles show.
    shown: transition::ShownStyles,
    /// What each node passes on to those in it, by slot.
    inherited: Vec<Inherited>,
    /// What each node uses of what its parent passes on, by slot.
    uses: Vec<Uses>,
    /// What the roots inherit.
    initial: Inherited,
    layout: LayoutState,
    /// Where every node is and what it drew, by slot.
    places: Vec<Place>,
    /// What places are measured in.
    spaces: Spaces,
    /// What each node draws, in its own space, by slot; `None` for nodes
    /// that draw nothing.
    recordings: Vec<Option<Box<DisplayList>>>,
    /// What each node does about events, by slot.
    handlers: Vec<Option<Box<Handlers>>>,
    /// What each node says of itself to assistive technology, by slot;
    /// `None` if nothing.
    access: Vec<Option<Box<Access>>>,
    access_changes: access::Changes,
    /// What of each node follows signals.
    #[cfg(feature = "reactive")]
    pub(crate) bindings: Bindings,
    /// Areas widgets asked to be drawn again, in their own space.
    partial: Vec<(NodeId, Rect)>,
    /// Pointers, focus and what they are over.
    input: input::InputState,
    /// Counts up whenever any node moves, appears, goes, or is found or
    /// not, so a pointer that stayed still is tested again only then.
    /// Never zero.
    places_changed: u32,
    fonts: FontSystem,
    /// The fonts' revision when text was last measured.
    font_revision: u64,
    /// Counts runs of the passes, to compose each subtree once in each.
    pass: u32,
    /// Reused by removals, which list a subtree before taking it out.
    scratch: Vec<NodeId>,
    /// Reused by each frame's passes.
    /// `None` while a frame uses them, and before the first.
    work: Option<Box<frame::Work>>,
    /// The time the last frame was for, and what moves is at.
    clock: clock::Clock,
    /// What moves on its own.
    motions: motion::Motions,
    /// What collects what frames do, while something asks.
    #[cfg(feature = "devtools")]
    reporter: Option<Box<report::Reporter>>,
    /// Whether letting go of a touchpad's gesture coasts on.
    coasts: bool,
    /// Whether a touchpad's gesture pulls past the ends.
    overscrolls: bool,
    /// Whether a wheel's notch glides, rather than jumps.
    wheel_glides: bool,
    /// The containers whose content shows past its ends.
    edges: Vec<scroll::Edge>,
    /// What was scrolled that something listens on, and where it was when
    /// that was last told.
    scrolled: Vec<(NodeId, kurbo::Vec2)>,
    /// What lists of more rows than are made wait for.
    #[cfg(feature = "reactive")]
    lists: rows::Lists,
    bars: scrollbar::Bars,
    scrollbar_style: ScrollbarStyle,
    /// What can open over the windows.
    top: top::TopLayer,
    /// What is placed by where something else is.
    anchors: anchor::Anchors,
    /// What shows while the pointer or keyboard is on something.
    interests: interest::Interests,
    tooltips: tooltip::Tooltips,
    /// What happens after a while.
    timeouts: timeout::Timeouts,
    /// What is being typed to find an option by.
    typed: Option<focusgroup::Typed>,
    /// Text fields, and what is selected.
    #[cfg(feature = "text-input")]
    typing: typing::Typing,
}

/// A window of a [`Ui`], from [`Ui::add_window`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub(crate) NodeId);

struct Window {
    content: NodeId,
    /// What is over the content, in the order it opened.
    top: Vec<top::Entry>,
    /// The space they are in.
    space: u32,
    /// The drawing area and scale its host gave, before the zoom.
    given: (Size, f64),
    zoom: f64,
    /// Whether the keys and the wheel zoom it.
    user_zoom: bool,
    /// How much of the next level of zoom the wheel has turned.
    part_level: f64,
    /// The drawing area, in logical pixels.
    size: Size,
    /// Physical pixels per logical pixel, the zoom included.
    scale: f64,
    /// What changed in the last frame.
    damage: Damage,
    /// What changed since, outside the passes (a new size), for the next
    /// frame's damage.
    pending: Damage,
    /// The node with keyboard focus.
    focus: Option<NodeId>,
    /// Where Tab moves on from: what was last focused or pressed.
    navigate_from: Option<NodeId>,
    /// What assistive technology was told, if any listens.
    listening: Option<Box<access::Listening>>,
}

/// Why a change to a [`Ui`]'s trees was refused. A refused change changes
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeError {
    /// A node named was removed, or is from another `Ui`.
    Dead,
    /// The change would move or remove a window's root, or put a node
    /// beside one.
    Root,
    /// The change would put a node inside itself.
    Cycle,
    /// The new parent isn't a div: text, custom and surface nodes hold
    /// no children.
    Leaf,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dead => "the node was removed or is from another Ui",
            Self::Root => "a window's root can't be moved, removed or given siblings",
            Self::Cycle => "a node can't be put inside itself",
            Self::Leaf => "only divs hold children",
        })
    }
}

impl std::error::Error for TreeError {}

/// What a moved node and its old and new parents need redone.
const MOVED: Flags = Flags::from_bits(
    Flags::STYLE.bits()
        | Flags::LAYOUT.bits()
        | Flags::TRANSFORM.bits()
        | Flags::PAINT.bits()
        | Flags::PAINT_BELOW.bits(),
);
const CHILDREN_CHANGED: Flags = Flags::from_bits(
    Flags::LAYOUT.bits() | Flags::ACCESSIBILITY.bits(),
);

impl Ui {
    /// A UI with no windows, and no fonts until some are registered with
    /// [`fonts_mut`](Self::fonts_mut).
    #[must_use]
    pub fn new() -> Self {
        Self::with_fonts(FontSystem::new())
    }

    /// A UI with no windows, whose text is set in `fonts`.
    #[must_use]
    pub fn with_fonts(fonts: FontSystem) -> Self {
        Self {
            nodes: Arena::new(),
            texts: Arena::new(),
            widgets: Arena::new(),
            windows: Vec::new(),
            store: StyleStore::new(),
            styles: Vec::new(),
            shown: transition::ShownStyles::default(),
            declared: Vec::new(),
            sheets: Vec::new(),
            reduced_motion: false,
            color_scheme: ColorScheme::default(),
            named_sheets: Vec::new(),
            has: has::Has::default(),
            uses_media: false,
            uses_starting: false,
            uses_labels: false,
            uses_focusgroups: false,
            #[cfg(feature = "hot-reload")]
            reloader: None,
            inherited: Vec::new(),
            uses: Vec::new(),
            initial: Inherited::default(),
            layout: LayoutState::default(),
            places: Vec::new(),
            spaces: Spaces::default(),
            recordings: Vec::new(),
            handlers: Vec::new(),
            access: Vec::new(),
            access_changes: access::Changes::default(),
            #[cfg(feature = "reactive")]
            bindings: Bindings::default(),
            partial: Vec::new(),
            input: input::InputState::default(),
            places_changed: 1,
            font_revision: fonts.revision(),
            fonts,
            pass: 0,
            scratch: Vec::new(),
            work: None,
            clock: clock::Clock::default(),
            motions: motion::Motions::default(),
            #[cfg(feature = "devtools")]
            reporter: None,
            coasts: true,
            overscrolls: false,
            wheel_glides: true,
            edges: Vec::new(),
            scrolled: Vec::new(),
            #[cfg(feature = "reactive")]
            lists: rows::Lists::default(),
            bars: scrollbar::Bars::default(),
            scrollbar_style: ScrollbarStyle::default(),
            top: top::TopLayer::default(),
            anchors: anchor::Anchors::default(),
            interests: interest::Interests::default(),
            tooltips: tooltip::Tooltips::default(),
            timeouts: timeout::Timeouts::default(),
            typed: None,
            #[cfg(feature = "text-input")]
            typing: typing::Typing::default(),
        }
    }

    /// Adds a window: an empty content root, filling a drawing area of 800 × 600 logical pixels until
    /// [`set_viewport`](Self::set_viewport) says otherwise.
    pub fn add_window(&mut self) -> WindowId {
        let content = self.add_root();
        let space = self.spaces.add_window(self.windows.len() as u32);
        let size = Size::new(800.0, 600.0);
        self.windows.push(Window {
            content,
            top: Vec::new(),
            space,
            given: (size, 1.0),
            zoom: 1.0,
            user_zoom: true,
            part_level: 0.0,
            size,
            scale: 1.0,
            damage: Damage::default(),
            pending: Damage::default(),
            focus: None,
            navigate_from: None,
            listening: None,
        });
        WindowId(content)
    }

    fn add_root(&mut self) -> NodeId {
        let mut node = Node::new(Kind::Div, Flags::DIRTY);
        node.is_root = true;
        let id = NodeId(self.nodes.insert(node));
        self.reset_columns(id, Style::new(), Vec::new());
        id
    }

    /// Readies the per-node columns for the node just made as `id`.
    fn reset_columns(
        &mut self,
        id: NodeId,
        style: Style,
        classes: Vec<Class>,
    ) {
        let slot = id.slot();
        if self.styles.len() <= slot {
            // Placeholders, held by nothing: each is replaced below
            // before it's read.
            self.styles.resize(slot + 1, self.store.initial());
            self.declared.resize_with(slot + 1, || None);
            self.inherited.resize(slot + 1, self.initial.clone());
            self.uses.resize(slot + 1, Uses::ALL);
            self.places.resize_with(slot + 1, Place::default);
            self.recordings.resize_with(slot + 1, || None);
            self.handlers.resize_with(slot + 1, || None);
            self.access.resize_with(slot + 1, || None);
        }
        for &class in &classes {
            self.use_class(class);
        }
        self.declared[slot] = Declared::boxed(style, classes);
        self.access[slot] = None;
        self.inherited[slot] = self.initial.clone();
        self.uses[slot] = Uses::ALL;
        // Until the next frame resolves it.
        let style = self.store.initial();
        self.store.hold(style);
        self.styles[slot] = style;
        self.places[slot] = Place::default();
        // An old recording's allocations are reused by the next.
        if let Some(recording) = &mut self.recordings[slot] {
            recording.clear();
        }
        let layout = self.store.hold_layout_of(style);
        self.layout.reset(slot, layout);
    }

    fn window_index(&self, window: WindowId) -> usize {
        self.windows
            .iter()
            .position(|w| w.content == window.0)
            .expect("the window is from this Ui")
    }

    fn window(&self, window: WindowId) -> &Window {
        &self.windows[self.window_index(window)]
    }

    fn window_mut(&mut self, window: WindowId) -> &mut Window {
        let index = self.window_index(window);
        &mut self.windows[index]
    }

    /// Sets `window`'s drawing area: `size` in logical pixels, drawn at
    /// `scale_factor` physical pixels per logical one, both before any
    /// [zoom](Self::set_zoom). Its root fills it, and the next frame lays
    /// it out again and damages all of it.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn set_viewport(
        &mut self,
        window: WindowId,
        size: Size,
        scale_factor: f64,
    ) {
        let index = self.window_index(window);
        self.windows[index].given = (size, scale_factor);
        self.fit_viewport(index);
    }

    /// `window`'s drawing area in logical pixels, and how many physical
    /// ones each is: with its [zoom](Self::zoom), as its nodes are laid out
    /// and drawn.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn viewport(&self, window: WindowId) -> (Size, f64) {
        let state = self.window(window);
        (state.size, state.scale)
    }

    /// What changed in `window` in the last [`frame`](Self::frame): the
    /// area to draw again. Empty when nothing did.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn damage(&self, window: WindowId) -> &Damage {
        &self.window(window).damage
    }

    /// The fonts text is set in. Fonts registered here measure and draw
    /// from the next frame on.
    pub fn fonts_mut(&mut self) -> &mut FontSystem {
        &mut self.fonts
    }

    /// Where `id`'s border box was put in its window by the last
    /// [`frame`](Self::frame), in logical pixels; `None` if it was
    /// removed. Zero-sized until a frame lays it out.
    #[must_use]
    pub fn rect(&self, id: NodeId) -> Option<Rect> {
        self.contains(id).then(|| self.window_rect(id))
    }

    /// Where live `id`'s border box is in its window.
    fn window_rect(&self, id: NodeId) -> Rect {
        let place = &self.places[id.slot()];
        place.rect + self.spaces.to_window(place.space)
    }

    /// `id`'s box style as the last [`frame`](Self::frame) showed it, if
    /// it's live: on the way, where a [transition](crate::style::Transition)
    /// moves it.
    #[must_use]
    pub fn style(&self, id: NodeId) -> Option<&BoxStyle> {
        self.contains(id).then(|| self.shown_box(id.slot()))
    }

    /// Changes what `id` is styled with, by `change` from what it was:
    /// its builder's, or the last call's. Returns whether `id` is live.
    /// The next frame resolves it, and lays it out again only if what
    /// layout reads changed.
    pub fn set_style(
        &mut self,
        id: NodeId,
        change: impl FnOnce(Style) -> Style,
    ) -> bool {
        if !self.contains(id) {
            return false;
        }
        let slot = id.slot();
        let before = self.declared[slot].as_deref().map(|d| &d.style);
        let style = change(before.cloned().unwrap_or_default());
        let difference = match before {
            Some(before) => before.difference(&style),
            None if style.is_empty() => Difference::None,
            None => Difference::Whole,
        };
        let flags = match difference {
            Difference::None => return true,
            Difference::Values(_) => Flags::PROPERTIES,
            Difference::Whole => Flags::STYLE,
        };
        let declared = self.declared[slot].get_or_insert_default();
        declared.style = style;
        if let Difference::Values(changed) = difference {
            declared.changed.insert(changed);
        }
        self.mark(id, flags);
        true
    }

    /// Sets one property of live `id`'s own style.
    #[cfg(feature = "reactive")]
    pub(crate) fn declare(
        &mut self,
        id: NodeId,
        declaration: Declaration,
    ) {
        let declared =
            self.declared[id.slot()].get_or_insert_default();
        let flags = match declared.style.replace(declaration) {
            Difference::None => return,
            Difference::Values(changed) => {
                declared.changed.insert(changed);
                Flags::PROPERTIES
            }
            Difference::Whole => Flags::STYLE,
        };
        self.mark(id, flags);
    }

    /// The text style `id` has and passes on to those in it, as the last
    /// [`frame`](Self::frame) showed it, if it's live.
    #[must_use]
    pub fn text_style(&self, id: NodeId) -> Option<&TextStyle> {
        self.contains(id).then(|| &**self.shown_text(id.slot()))
    }

    /// The windows, in the order they were added.
    pub fn windows(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.windows.iter().map(|window| WindowId(window.content))
    }

    /// The root of `window`'s content.
    #[must_use]
    pub fn content(&self, window: WindowId) -> NodeId {
        window.0
    }

    /// The popovers and dialogs over `window`'s content, in the order they
    /// are painted: those open, and those closed whose `overlay` is still
    /// in transition.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn top_layer(
        &self,
        window: WindowId,
    ) -> impl Iterator<Item = NodeId> + '_ {
        self.window(window).top.iter().map(|entry| entry.node)
    }

    /// Every root: each window's content.
    pub fn roots(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.windows.iter().map(|window| window.content)
    }

    fn node(&self, id: NodeId) -> Result<&Node, TreeError> {
        self.nodes.get(id.0).ok_or(TreeError::Dead)
    }

    /// The live node `id` names, for links already checked.
    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes.get_mut(id.0).expect("linked nodes are live")
    }

    /// Whether `id` names a live node of this `Ui`.
    #[must_use]
    pub fn contains(&self, id: NodeId) -> bool {
        self.nodes.contains(id.0)
    }

    /// What `id` is, if it's live.
    #[must_use]
    pub fn kind(&self, id: NodeId) -> Option<NodeKind> {
        self.nodes.get(id.0)?.kind.public()
    }

    /// Which HTML element `id` is, if it's live: `None` for text, and
    /// for what draws itself unless it was given one with
    /// [`tag`](crate::NodeBuilder::tag).
    #[must_use]
    pub fn tag(&self, id: NodeId) -> Option<Tag> {
        self.nodes.get(id.0)?.tag
    }

    /// `id`'s flags, if it's live.
    #[must_use]
    pub fn flags(&self, id: NodeId) -> Option<Flags> {
        Some(self.nodes.get(id.0)?.flags())
    }

    /// The node `id` is in; `None` for roots and removed nodes.
    #[must_use]
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id.0)?.parent
    }

    /// `id`'s children, in order; none if it was removed.
    pub fn children(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = NodeId> + '_ {
        let mut next =
            self.nodes.get(id.0).and_then(|node| node.first_child);
        std::iter::from_fn(move || {
            loop {
                let child = next?;
                let node = self.nodes.get(child.0)?;
                next = node.next_sibling;
                if !node.is_marker() {
                    return Some(child);
                }
            }
        })
    }

    /// `id` and everything below it, parents before children (preorder);
    /// nothing if it was removed. Walks the links, with no stack.
    pub fn descendants(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = NodeId> + '_ {
        self.linked_below(id).filter(|id| {
            self.nodes.get(id.0).is_some_and(|n| !n.is_marker())
        })
    }

    /// As [`descendants`](Self::descendants), with the markers.
    fn linked_below(
        &self,
        id: NodeId,
    ) -> impl Iterator<Item = NodeId> + '_ {
        let mut next = self.contains(id).then_some(id);
        std::iter::from_fn(move || {
            let current = next?;
            next = self.preorder_after(id, current);
            Some(current)
        })
    }

    /// The node after `current` in a preorder walk of `top`'s subtree.
    fn preorder_after(
        &self,
        top: NodeId,
        current: NodeId,
    ) -> Option<NodeId> {
        let node = self.nodes.get(current.0)?;
        node.first_child
            .or_else(|| self.after_node(top, current, node))
    }

    /// As [`preorder_after`](Self::preorder_after), past all that is in
    /// `current`.
    #[cfg(feature = "text-input")]
    fn after_all_in(
        &self,
        top: NodeId,
        current: NodeId,
    ) -> Option<NodeId> {
        self.after_node(top, current, self.nodes.get(current.0)?)
    }

    /// The node after all that is in `at`, which is `node`, in `top`.
    #[inline]
    fn after_node<'a>(
        &'a self,
        top: NodeId,
        mut at: NodeId,
        mut node: &'a Node,
    ) -> Option<NodeId> {
        loop {
            if at == top {
                return None;
            }
            if let Some(sibling) = node.next_sibling {
                return Some(sibling);
            }
            at = node.parent?;
            node = self.nodes.get(at.0)?;
        }
    }

    /// The text a text node shows.
    #[must_use]
    pub fn text(&self, id: NodeId) -> Option<&str> {
        let Kind::Text(key) = self.nodes.get(id.0)?.kind else {
            return None;
        };
        Some(&self.texts.get(key)?.content)
    }

    /// Makes a text node show `content`. Returns whether `id` is a live
    /// text node.
    pub fn set_text(
        &mut self,
        id: NodeId,
        content: impl Into<Arc<str>>,
    ) -> bool {
        let Some(Kind::Text(key)) =
            self.nodes.get(id.0).map(|n| n.kind)
        else {
            return false;
        };
        let Some(text) = self.texts.get_mut(key) else {
            return false;
        };
        let content = content.into();
        if text.content == content {
            return true;
        }
        text.set_content(content);
        #[cfg(feature = "text-input")]
        if self
            .typing
            .selected
            .as_ref()
            .is_some_and(|it| it.ends().contains(&id))
        {
            self.select_text(None);
        }
        self.mark(
            id,
            Flags::LAYOUT | Flags::PAINT | Flags::ACCESSIBILITY,
        );
        true
    }

    /// The widget a custom node holds, if it is a `W`.
    #[must_use]
    pub fn widget<W: Widget>(&self, id: NodeId) -> Option<&W> {
        let Kind::Custom(key) = self.nodes.get(id.0)?.kind else {
            return None;
        };
        let widget: &dyn Any = &*self.widgets.get(key)?.widget;
        widget.downcast_ref()
    }

    /// The widget a custom node holds, if it is a `W`, to change. Marks
    /// the node to be painted again; mark other work it needs with
    /// [`mark_dirty`](Self::mark_dirty). If little of it changes, use
    /// [`update_widget`](Self::update_widget).
    pub fn widget_mut<W: Widget>(
        &mut self,
        id: NodeId,
    ) -> Option<&mut W> {
        let Kind::Custom(key) = self.nodes.get(id.0)?.kind else {
            return None;
        };
        let widget: &dyn Any = &*self.widgets.get(key)?.widget;
        if !widget.is::<W>() {
            return None;
        }
        self.mark(id, Flags::PAINT);
        let widget: &mut dyn Any =
            &mut *self.widgets.get_mut(key)?.widget;
        widget.downcast_mut()
    }

    /// Changes the widget a custom node holds, if it is a `W`, and draws
    /// again only the areas `change` returns, in the node's own space: where
    /// what changed was, and where it is now. `change` is also given the
    /// node's size, as last laid out. Returns whether the node holds a `W`.
    ///
    /// For what moves with each frame, as
    /// [`EventCx::request_paint_rect`](crate::EventCx::request_paint_rect)
    /// is for what an event moves.
    ///
    /// ```
    /// use kurbo::{Rect, Size};
    /// use scenery_render::DisplayList;
    /// use scenery_ui::{PaintCx, Ui, Widget, custom};
    ///
    /// /// A line across a track, some of the way along it.
    /// struct Playhead(f64);
    ///
    /// impl Playhead {
    ///     fn line(&self, size: Size) -> Rect {
    ///         let x = self.0 * size.width;
    ///         Rect::new(x - 1.0, 0.0, x + 1.0, size.height)
    ///     }
    /// }
    ///
    /// impl Widget for Playhead {
    ///     fn paint(&mut self, cx: &mut PaintCx<'_>, list: &mut DisplayList) {
    ///         let line = self.line(cx.size());
    ///         // Then draw it into `list`.
    ///         # let _ = (line, list);
    ///     }
    /// }
    ///
    /// let mut ui = Ui::new();
    /// let window = ui.add_window();
    /// let playhead = ui.mount(ui.content(window), custom(Playhead(0.0)))?;
    /// ui.update_widget(playhead, |playhead: &mut Playhead, size| {
    ///     let was = playhead.line(size);
    ///     playhead.0 = 0.5;
    ///     [was, playhead.line(size)]
    /// });
    /// # Ok::<(), scenery_ui::TreeError>(())
    /// ```
    pub fn update_widget<W: Widget, A: IntoIterator<Item = Rect>>(
        &mut self,
        id: NodeId,
        change: impl FnOnce(&mut W, Size) -> A,
    ) -> bool {
        let Some(node) = self.nodes.get(id.0) else {
            return false;
        };
        let Kind::Custom(key) = node.kind else {
            return false;
        };
        let size = self.places[id.slot()].rect.size();
        let Some(held) = self.widgets.get_mut(key) else {
            return false;
        };
        let widget: &mut dyn Any = &mut *held.widget;
        let Some(widget) = widget.downcast_mut() else {
            return false;
        };
        for area in change(widget, size) {
            self.request_paint_rect(id, area);
        }
        true
    }

    /// Draws `area` of `id` again in the next frame, in its own space, and
    /// nothing else of it: of a [surface](crate::surface), what changed in
    /// the picture the host paints there. Returns whether `id` is live.
    pub fn request_paint_rect(
        &mut self,
        id: NodeId,
        area: Rect,
    ) -> bool {
        let live = self.contains(id);
        if live {
            self.mark(id, Flags::PAINT_PART);
            self.partial.push((id, area));
        }
        live
    }

    /// The name of the widget a custom node holds.
    #[must_use]
    pub fn widget_name(&self, id: NodeId) -> Option<&'static str> {
        let Kind::Custom(key) = self.nodes.get(id.0)?.kind else {
            return None;
        };
        Some(self.widgets.get(key)?.widget.name())
    }

    /// Marks work `id` needs: the dirty bits of `flags` (others are
    /// ignored). Returns whether `id` is live.
    pub fn mark_dirty(&self, id: NodeId, flags: Flags) -> bool {
        let live = self.contains(id);
        self.mark(id, flags & Flags::DIRTY);
        live
    }

    /// Sets `flags` on `id` and everything below it.
    fn mark_subtree(&mut self, id: NodeId, flags: Flags) {
        let mut below = std::mem::take(&mut self.scratch);
        below.extend(self.descendants(id));
        for &node in &below {
            self.mark(node, flags);
        }
        below.clear();
        self.scratch = below;
    }

    /// Sets `flags` on `id` and [`DIRTY_BELOW`](Flags::DIRTY_BELOW) on its
    /// ancestors, stopping at one that already has it.
    fn mark(&self, id: NodeId, flags: Flags) {
        mark(&self.nodes, id, flags);
    }

    /// Makes the node `element` describes, and its children, as `parent`'s
    /// last child. Returns its ID.
    ///
    /// # Errors
    ///
    /// [`Dead`](TreeError::Dead) if `parent` was removed;
    /// [`Leaf`](TreeError::Leaf) if it's a text or custom node.
    pub fn mount(
        &mut self,
        parent: NodeId,
        element: impl IntoNode,
    ) -> Result<NodeId, TreeError> {
        self.check_parent(parent)?;
        let child = Child::from(element.into_element());
        #[cfg(feature = "reactive")]
        if Owner::current().is_none() {
            // What its closures make goes with the component it is in.
            let owner = self.owner_of(parent);
            return Ok(
                owner.with(|| self.insert_child(parent, child, None))
            );
        }
        Ok(self.insert_child(parent, child, None))
    }

    /// Makes `child` one of `parent`'s, before `before` (another of them)
    /// or last. Returns its ID, or its marker's if it is a region.
    pub(crate) fn insert_child(
        &mut self,
        parent: NodeId,
        child: Child,
        before: Option<NodeId>,
    ) -> NodeId {
        let ends = self.ends(parent);
        let id = self.build_child(parent, child, before);
        self.ends_changed(parent, ends);
        self.inside_changed(Some(parent), None);
        // It and all in it were made dirty.
        self.mark(parent, CHILDREN_CHANGED | Flags::DIRTY_BELOW);
        id
    }

    /// Makes `child`'s nodes and links them in `parent`.
    fn build_child(
        &mut self,
        parent: NodeId,
        child: Child,
        before: Option<NodeId>,
    ) -> NodeId {
        match child.0 {
            ChildKind::Node(element) => {
                self.build(element, parent, before)
            }
            #[cfg(feature = "reactive")]
            ChildKind::Region(contents) => {
                let node = Node::new(Kind::Marker, Flags::NONE);
                let id = NodeId(self.nodes.insert(node));
                self.reset_columns(id, Style::new(), Vec::new());
                self.link(parent, id, before);
                self.start_region(id, contents);
                id
            }
        }
    }

    /// Makes `element`'s nodes, from the outside in, so that those inside
    /// can find what they are in.
    fn build(
        &mut self,
        element: Element,
        parent: NodeId,
        before: Option<NodeId>,
    ) -> NodeId {
        #[cfg(feature = "reactive")]
        let element = self.finish(element, parent);
        let Element {
            kind,
            props:
                NodeProps {
                    style,
                    classes,
                    handlers,
                    flags: state,
                    access,
                    tag,
                    popup,
                    extra,
                    #[cfg(feature = "reactive")]
                    bindings,
                    ..
                },
            children,
        } = element;
        let kind = match kind {
            ElementKind::Div => Kind::Div,
            ElementKind::Text(content) => {
                Kind::Text(self.texts.insert(TextData::new(content)))
            }
            ElementKind::Custom(widget) => {
                Kind::Custom(self.widgets.insert(Held::new(widget)))
            }
            ElementKind::Surface => Kind::Surface,
            #[cfg(feature = "text-input")]
            ElementKind::Field(field) => {
                Kind::Field(self.typing.fields.insert(*field))
            }
        };
        let flags = if children.is_empty() {
            Flags::DIRTY
        } else {
            Flags::DIRTY | Flags::DIRTY_BELOW
        };
        self.uses_labels |= state.contains(Flags::LABEL);
        let mut node = Node::new(kind, flags | state);
        if access.is_checked() {
            node.insert_flags(Flags::CHECKED);
        } else if access.is_indeterminate() {
            node.insert_flags(Flags::INDETERMINATE);
        }
        let div = matches!(kind, Kind::Div).then_some(Tag::Div);
        node.tag = tag.or(div);
        let id = NodeId(self.nodes.insert(node));
        self.reset_columns(id, style, classes);
        self.link(parent, id, before);
        #[cfg(feature = "text-input")]
        if let Kind::Field(key) = kind
            && let Some(field) = self.typing.fields.get_mut(key)
        {
            field.node = Some(id);
        }
        if !handlers.is_empty() {
            self.handlers[id.slot()] = Some(Box::new(handlers));
        }
        if !access.is_empty() {
            self.access[id.slot()] = Some(Box::new(access));
        }
        if let Some(Popup { kind, open }) = popup {
            self.add_popup(id, kind);
            if open {
                self.want_open(id, true, true);
            }
        }
        if let Some(extra) = extra {
            self.add_extra(id, *extra);
        }
        #[cfg(debug_assertions)]
        for &class in self.classes(id) {
            self.check_parts(id, class);
        }
        #[cfg(feature = "reactive")]
        self.bind(id, bindings);
        for child in children {
            self.build_child(id, child, None);
        }
        id
    }

    /// Moves `child`, with everything below it, to be `parent`'s last
    /// child. Its state and its ID are kept: this is how subtrees move
    /// between parents, and to another window. What is open in it stays
    /// open.
    ///
    /// # Errors
    ///
    /// [`Dead`](TreeError::Dead) if either was removed;
    /// [`Root`](TreeError::Root) if `child` is a root;
    /// [`Cycle`](TreeError::Cycle) if `parent` is `child` or below it;
    /// [`Leaf`](TreeError::Leaf) if `parent` is a text or custom node.
    pub fn append(
        &mut self,
        parent: NodeId,
        child: NodeId,
    ) -> Result<(), TreeError> {
        self.check_move(parent, child)?;
        self.move_to(parent, child, None);
        Ok(())
    }

    /// Moves `child`, with everything below it, to just before `sibling`,
    /// as [`append`](Self::append) moves it. Before itself, it stays.
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append), with [`Root`](TreeError::Root) also if
    /// `sibling` is a root.
    pub fn insert_before(
        &mut self,
        sibling: NodeId,
        child: NodeId,
    ) -> Result<(), TreeError> {
        let node = self.node(sibling)?;
        if node.is_root {
            return Err(TreeError::Root);
        }
        let parent = node
            .parent
            .expect("a live node that isn't a root has a parent");
        self.check_move(parent, child)?;
        if sibling != child {
            self.move_to(parent, child, Some(sibling));
        }
        Ok(())
    }

    /// Takes `id`, and everything below it, out of the tree: their IDs
    /// name nothing from now on. Their data is dropped at the end of the
    /// frame ([`frame`](Self::frame)), so a handler can remove its own
    /// node, and later passes can still learn what went.
    ///
    /// # Errors
    ///
    /// [`Dead`](TreeError::Dead) if it was already removed;
    /// [`Root`](TreeError::Root) if it's a root.
    pub fn remove(&mut self, id: NodeId) -> Result<(), TreeError> {
        let node = self.node(id)?;
        if node.is_root {
            return Err(TreeError::Root);
        }
        let parent = node.parent;
        self.remove_tooltip(id);
        let refocus = self.forget_popups(id);
        self.let_go(id, false);
        let ends = parent.map(|parent| self.ends(parent));
        self.unlink(id);
        if let (Some(parent), Some(ends)) = (parent, ends) {
            self.ends_changed(parent, ends);
            self.inside_changed(Some(parent), None);
        }
        let mut doomed = std::mem::take(&mut self.scratch);
        doomed.extend(self.linked_below(id));
        #[cfg(feature = "reactive")]
        let mut owners = Vec::new();
        for &doomed in &doomed {
            self.label_changed(doomed);
            #[cfg(feature = "reactive")]
            owners.extend(self.bindings.remove(doomed));
            let kind = self.node_mut(doomed).kind;
            match kind {
                Kind::Div | Kind::Surface | Kind::Marker => {}
                Kind::Text(key) => {
                    self.texts.remove(key);
                }
                Kind::Custom(key) => {
                    self.widgets.remove(key);
                }
                #[cfg(feature = "text-input")]
                Kind::Field(key) => {
                    self.typing.fields.remove(key);
                }
            }
            self.shown.forget(doomed);
            self.store.release(self.styles[doomed.slot()]);
            self.layout.release(doomed.slot(), &mut self.store);
            self.nodes.remove(doomed.0);
        }
        doomed.clear();
        self.scratch = doomed;
        if let Some(parent) = parent {
            self.mark(parent, CHILDREN_CHANGED);
        }
        // After every closure that could read what they hold, and those
        // inside first, as their cleanups may read what is around them.
        #[cfg(feature = "reactive")]
        for owner in owners.into_iter().rev() {
            owner.cleanup();
        }
        if let Some(refocus) = refocus {
            self.focus(refocus);
        }
        Ok(())
    }

    pub(crate) fn check_parent(
        &self,
        parent: NodeId,
    ) -> Result<(), TreeError> {
        if self.node(parent)?.kind.holds_children() {
            Ok(())
        } else {
            Err(TreeError::Leaf)
        }
    }

    fn check_move(
        &self,
        parent: NodeId,
        child: NodeId,
    ) -> Result<(), TreeError> {
        self.check_parent(parent)?;
        if self.node(child)?.is_root {
            return Err(TreeError::Root);
        }
        let mut at = Some(parent);
        while let Some(id) = at {
            if id == child {
                return Err(TreeError::Cycle);
            }
            at = self.node(id)?.parent;
        }
        Ok(())
    }

    /// Moves a checked `child` under `parent`, before `before` or last.
    fn move_to(
        &mut self,
        parent: NodeId,
        child: NodeId,
        before: Option<NodeId>,
    ) {
        self.remove_tooltip(child);
        let old = self.node_mut(child).parent;
        let old_ends = old.map(|old| self.ends(old));
        let ends = self.ends(parent);
        self.let_go(child, true);
        self.unlink(child);
        self.link(parent, child, before);
        self.follow_focus(child);
        self.follow_popups(child);
        self.surroundings_changed(child);
        self.ends_changed(parent, ends);
        self.inside_changed(Some(parent), None);
        if let (Some(old), Some(ends)) = (old, old_ends) {
            self.ends_changed(old, ends);
            self.inside_changed(Some(old), None);
            self.mark(old, CHILDREN_CHANGED);
        }
        self.mark(parent, CHILDREN_CHANGED);
        self.mark(child, MOVED);
        // Text in it may be the name of what it is in now.
        if self.access_changes.wanted {
            self.mark_subtree(child, Flags::ACCESSIBILITY);
        }
    }

    /// Links a parentless `child` under `parent`, before `before` (one of
    /// `parent`'s children) or last.
    fn link(
        &mut self,
        parent: NodeId,
        child: NodeId,
        before: Option<NodeId>,
    ) {
        #[cfg(feature = "text-input")]
        {
            self.typing.relinked = true;
        }
        let prev = match before {
            Some(before) => self.node_mut(before).prev_sibling,
            None => self.node_mut(parent).last_child,
        };
        let node = self.node_mut(child);
        node.parent = Some(parent);
        node.prev_sibling = prev;
        node.next_sibling = before;
        match prev {
            Some(prev) => {
                self.node_mut(prev).next_sibling = Some(child)
            }
            None => self.node_mut(parent).first_child = Some(child),
        }
        match before {
            Some(before) => {
                self.node_mut(before).prev_sibling = Some(child)
            }
            None => self.node_mut(parent).last_child = Some(child),
        }
    }

    /// Takes `child` out of its parent's children, keeping its own.
    fn unlink(&mut self, child: NodeId) {
        let node = self.node_mut(child);
        let (Some(parent), prev, next) = (
            node.parent.take(),
            node.prev_sibling.take(),
            node.next_sibling.take(),
        ) else {
            return;
        };
        match prev {
            Some(prev) => self.node_mut(prev).next_sibling = next,
            None => self.node_mut(parent).first_child = next,
        }
        match next {
            Some(next) => self.node_mut(next).prev_sibling = prev,
            None => self.node_mut(parent).last_child = prev,
        }
    }
}

/// Sets `flags` on `id` and [`DIRTY_BELOW`](Flags::DIRTY_BELOW) on its
/// ancestors, stopping at one that already has it.
pub(crate) fn mark(nodes: &Arena<Node>, id: NodeId, flags: Flags) {
    let Some(node) = nodes.get(id.0) else {
        return;
    };
    node.insert_flags(flags);
    let mut parent = node.parent;
    while let Some(id) = parent {
        let node = nodes.get(id.0).expect("parents are live");
        if node
            .insert_flags(Flags::DIRTY_BELOW)
            .contains(Flags::DIRTY_BELOW)
        {
            break;
        }
        parent = node.parent;
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Ui {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ui")
            .field("nodes", &self.nodes.len())
            .field("windows", &self.windows.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::Duration;

    use hashbrown::HashMap;
    use scenery_text::FIRA_SANS;

    use super::*;
    use crate::style::{Dimension, Styled, px};
    use crate::{ParentBuilder, custom, div, text};

    fn new_ui() -> (Ui, NodeId) {
        let mut ui = Ui::new();
        let window = ui.add_window();
        let root = ui.content(window);
        (ui, root)
    }

    fn children(ui: &Ui, id: NodeId) -> Vec<NodeId> {
        ui.children(id).collect()
    }

    /// Lines of text aren't whole pixels tall, so boxes around them come
    /// to be a pixel taller or shorter as they move.
    #[test]
    fn moved_text_is_not_drawn_again() {
        let (mut ui, root) = new_ui();
        ui.fonts_mut().register_font(FIRA_SANS[0]);
        let red = peniko::Color::from_rgb8(255, 0, 0);
        let spacer = ui.mount(root, div().height(px(1.0))).unwrap();
        let rows = (0..20).map(|n| div().child(format!("row {n}")));
        ui.mount(root, div().child(rows)).unwrap();
        let filled = ui
            .mount(root, div().background(red).child("filled"))
            .unwrap();
        ui.frame(Duration::ZERO);
        let mut filled_again = 0;
        for tenth in 11..31 {
            let height = px(f64::from(tenth) / 10.0);
            ui.set_style(spacer, |style| style.height(height));
            let before = ui.places[filled.slot()].rect.size();
            ui.frame(Duration::ZERO);
            let drawn: Vec<_> = ui
                .nodes
                .iter()
                .map(|(key, _)| NodeId(key))
                .filter(|id| *id != spacer)
                .filter(|id| ui.places[id.slot()].recorded == ui.pass)
                .collect();
            let resized =
                ui.places[filled.slot()].rect.size() != before;
            filled_again += usize::from(resized);
            let expected = resized.then_some(filled);
            assert_eq!(drawn, Vec::from_iter(expected));
        }
        assert!(filled_again > 0, "what is filled goes by its size");
    }

    #[test]
    fn mount_builds_children_in_order() {
        let (mut ui, root) = new_ui();
        let row = ui
            .mount(
                root,
                div().child("a").child(text("b")).child(div()),
            )
            .unwrap();
        let kids = children(&ui, row);
        assert_eq!(kids.len(), 3);
        assert_eq!(ui.text(kids[0]), Some("a"));
        assert_eq!(ui.text(kids[1]), Some("b"));
        assert_eq!(ui.kind(kids[2]), Some(NodeKind::Div));
        assert_eq!(ui.parent(kids[1]), Some(row));
        assert_eq!(ui.parent(row), Some(root));
        assert_eq!(ui.parent(root), None);
    }

    #[test]
    fn descendants_are_in_preorder() {
        let (mut ui, root) = new_ui();
        let top = ui
            .mount(
                root,
                div().child(div().child("a").child("b")).child("c"),
            )
            .unwrap();
        let texts: Vec<_> = ui
            .descendants(top)
            .filter_map(|id| ui.text(id))
            .collect();
        assert_eq!(texts, ["a", "b", "c"]);
        assert_eq!(ui.descendants(top).count(), 5);
        // A subtree's walk stays inside it.
        let first = ui.children(top).next().unwrap();
        assert_eq!(ui.descendants(first).count(), 3);
    }

    #[test]
    fn moving_keeps_ids_and_data_across_roots() {
        let mut ui = Ui::new();
        let window = ui.add_window();
        let content = ui.content(window);
        let menu = ui.mount(content, div().child("Open")).unwrap();
        let item = ui.children(menu).next().unwrap();
        assert_eq!(ui.text(item), Some("Open"));

        let other = ui.add_window();
        ui.append(ui.content(other), menu).unwrap();
        assert_eq!(children(&ui, content), []);
        assert_eq!(ui.parent(menu), Some(ui.content(other)));
        assert_eq!(ui.roots().count(), 2);
    }

    #[test]
    fn insert_before_reorders_siblings() {
        let (mut ui, root) = new_ui();
        let a = ui.mount(root, "a").unwrap();
        let b = ui.mount(root, "b").unwrap();
        let c = ui.mount(root, "c").unwrap();
        ui.insert_before(a, c).unwrap();
        assert_eq!(children(&ui, root), [c, a, b]);
        ui.insert_before(b, b).unwrap();
        assert_eq!(children(&ui, root), [c, a, b]);
        ui.insert_before(b, c).unwrap();
        assert_eq!(children(&ui, root), [a, c, b]);
    }

    #[test]
    fn refused_changes_say_why_and_change_nothing() {
        let (mut ui, root) = new_ui();
        let outer = ui.mount(root, div().child(div())).unwrap();
        let inner = ui.children(outer).next().unwrap();
        let label = ui.mount(root, "label").unwrap();

        assert_eq!(ui.append(inner, outer), Err(TreeError::Cycle));
        assert_eq!(ui.append(outer, outer), Err(TreeError::Cycle));
        assert_eq!(ui.append(label, inner), Err(TreeError::Leaf));
        assert_eq!(ui.mount(label, "x"), Err(TreeError::Leaf));
        assert_eq!(ui.append(outer, root), Err(TreeError::Root));
        assert_eq!(
            ui.insert_before(root, label),
            Err(TreeError::Root)
        );
        assert_eq!(ui.remove(root), Err(TreeError::Root));

        ui.remove(label).unwrap();
        assert_eq!(ui.remove(label), Err(TreeError::Dead));
        assert_eq!(ui.append(outer, label), Err(TreeError::Dead));
        assert_eq!(ui.mount(label, "x"), Err(TreeError::Dead));

        let mut other = Ui::new();
        let window = other.add_window();
        assert_eq!(
            ui.append(other.content(window), inner),
            Err(TreeError::Dead)
        );
        assert_eq!(children(&ui, root), [outer]);
        assert_eq!(children(&ui, outer), [inner]);
    }

    struct Held(#[allow(dead_code)] Rc<()>);
    impl Widget for Held {}

    #[test]
    fn removal_takes_the_subtree_and_drops_it_at_the_frame_end() {
        let (mut ui, root) = new_ui();
        let held = Rc::new(());
        let panel = ui
            .mount(
                root,
                div()
                    .child("title")
                    .child(custom(Held(Rc::clone(&held)))),
            )
            .unwrap();
        let below: Vec<_> = ui.descendants(panel).collect();
        ui.remove(panel).unwrap();
        assert!(below.iter().all(|&id| !ui.contains(id)));
        assert_eq!(children(&ui, root), []);
        // Readable for the rest of the frame, for damage and accessibility.
        assert!(
            below
                .iter()
                .all(|&id| ui.nodes.get_removed(id.0).is_some())
        );
        assert_eq!(
            Rc::strong_count(&held),
            2,
            "kept until the frame ends"
        );
        ui.frame(Duration::ZERO);
        assert_eq!(Rc::strong_count(&held), 1);
        assert_eq!(ui.nodes.len(), 1, "the window's root");
    }

    #[test]
    fn nodes_share_styles_and_the_last_to_go_frees_one() {
        let (mut ui, root) = new_ui();
        ui.frame(Duration::ZERO);
        // The initial style; and, only laid out, the roots' that fills
        // the window.
        let before = ui.store.len();
        let red = |v: crate::Div| v.background(peniko::Color::WHITE);
        let panel = ui
            .mount(
                root,
                red(div()).child(red(div())).child(red(div())),
            )
            .unwrap();
        ui.frame(Duration::ZERO);
        assert_eq!(
            ui.store.len(),
            (before.0 + 1, before.1),
            "one entry for all three, laid out as a plain div"
        );

        let first = ui.children(panel).next().unwrap();
        ui.set_style(first, |s| s.flex_grow(1.0));
        ui.frame(Duration::ZERO);
        assert_eq!(ui.store.len(), (before.0 + 2, before.1 + 1));
        ui.set_style(first, |s| s.flex_grow(0.0));
        ui.frame(Duration::ZERO);
        assert_eq!(
            ui.store.len(),
            (before.0 + 1, before.1),
            "back to sharing"
        );

        ui.remove(panel).unwrap();
        ui.frame(Duration::ZERO);
        assert_eq!(ui.store.len(), before);
    }

    #[test]
    fn a_window_root_fills_the_window_through_its_own_style() {
        let (mut ui, root) = new_ui();
        ui.set_style(root, |s| s.width(px(10.0)));
        ui.frame(Duration::ZERO);
        assert_eq!(
            ui.style(root).unwrap().width,
            Dimension::Px(10.0),
            "what was asked for is kept"
        );
        assert_eq!(ui.rect(root).unwrap().width(), 800.0);
    }

    #[derive(Debug, PartialEq)]
    struct Counter(u32);
    impl Widget for Counter {}

    #[test]
    fn widgets_are_reached_by_type() {
        let (mut ui, root) = new_ui();
        let id = ui.mount(root, custom(Counter(1))).unwrap();
        ui.frame(Duration::ZERO);
        assert_eq!(ui.widget::<Counter>(id), Some(&Counter(1)));
        assert_eq!(ui.widget::<Held>(id).map(|_| ()), None);
        assert_eq!(ui.widget_name(id), Some("Counter"));
        ui.widget_mut::<Counter>(id).unwrap().0 = 2;
        assert_eq!(ui.widget::<Counter>(id), Some(&Counter(2)));
        assert!(ui.flags(id).unwrap().contains(Flags::PAINT));
    }

    #[test]
    fn set_text_changes_only_text_nodes() {
        let (mut ui, root) = new_ui();
        let label = ui.mount(root, "old").unwrap();
        assert!(ui.set_text(label, "new"));
        assert_eq!(ui.text(label), Some("new"));
        assert!(!ui.set_text(root, "no"));
    }

    #[test]
    fn marks_reach_up_until_an_ancestor_already_knows() {
        let (mut ui, root) = new_ui();
        let deep =
            ui.mount(root, div().child(div().child("leaf"))).unwrap();
        let middle = ui.children(deep).next().unwrap();
        let leaf = ui.children(middle).next().unwrap();
        for id in [root, deep, middle] {
            assert!(
                ui.flags(id).unwrap().contains(Flags::DIRTY_BELOW)
            );
        }
        assert!(ui.flags(leaf).unwrap().contains(Flags::DIRTY));

        // Without passes to clear them yet, a fresh UI shows the stop.
        let (mut ui, root) = new_ui();
        let a = ui.mount(root, div()).unwrap();
        assert!(ui.mark_dirty(a, Flags::PAINT | Flags::HOVER));
        let flags = ui.flags(a).unwrap();
        assert!(flags.contains(Flags::PAINT));
        assert!(
            !flags.contains(Flags::HOVER),
            "only dirty bits are marked"
        );
        assert!(ui.flags(root).unwrap().contains(Flags::DIRTY_BELOW));
    }

    /// The tree as plain maps, to check the linked one against.
    #[derive(Default)]
    struct Model {
        parent: HashMap<NodeId, Option<NodeId>>,
        children: HashMap<NodeId, Vec<NodeId>>,
        divs: Vec<NodeId>,
    }

    impl Model {
        fn add(
            &mut self,
            parent: Option<NodeId>,
            id: NodeId,
            div: bool,
        ) {
            self.parent.insert(id, parent);
            self.children.insert(id, Vec::new());
            if let Some(parent) = parent {
                self.children.get_mut(&parent).unwrap().push(id);
            }
            if div {
                self.divs.push(id);
            }
        }

        fn within(&self, id: NodeId, top: NodeId) -> bool {
            let mut at = Some(id);
            while let Some(node) = at {
                if node == top {
                    return true;
                }
                at = self.parent[&node];
            }
            false
        }

        fn detach(&mut self, id: NodeId) {
            if let Some(parent) = self.parent[&id] {
                self.children
                    .get_mut(&parent)
                    .unwrap()
                    .retain(|&c| c != id);
            }
        }

        fn drop_subtree(&mut self, id: NodeId) {
            for child in self.children.remove(&id).unwrap() {
                self.drop_subtree(child);
            }
            self.parent.remove(&id);
            self.divs.retain(|&v| v != id);
        }
    }

    /// Random mounts, moves and removals agree with the model.
    #[test]
    fn agrees_with_a_model() {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut ui = Ui::new();
        let mut model = Model::default();
        for _ in 0..2 {
            let window = ui.add_window();
            model.add(None, ui.content(window), true);
        }
        for step in 0..4_000 {
            let nodes: Vec<NodeId> =
                model.parent.keys().copied().collect();
            let any = nodes[next(nodes.len())];
            let other = nodes[next(nodes.len())];
            let parent = model.divs[next(model.divs.len())];
            match next(10) {
                0..=3 => {
                    let div = next(2) == 0;
                    let element = if div {
                        view_element()
                    } else {
                        "leaf".into_element()
                    };
                    let id = ui.mount(parent, element).unwrap();
                    model.add(Some(parent), id, div);
                }
                4 | 5 => {
                    let expected = if model.parent[&any].is_none() {
                        Err(TreeError::Root)
                    } else if model.within(parent, any) {
                        Err(TreeError::Cycle)
                    } else {
                        Ok(())
                    };
                    assert_eq!(ui.append(parent, any), expected);
                    if expected.is_ok() {
                        model.detach(any);
                        model
                            .children
                            .get_mut(&parent)
                            .unwrap()
                            .push(any);
                        model.parent.insert(any, Some(parent));
                    }
                }
                6 | 7 => {
                    let result = ui.insert_before(other, any);
                    let Some(sibling_parent) = model.parent[&other]
                    else {
                        assert_eq!(result, Err(TreeError::Root));
                        continue;
                    };
                    let expected =
                        if !model.divs.contains(&sibling_parent) {
                            Err(TreeError::Leaf)
                        } else if model.parent[&any].is_none() {
                            Err(TreeError::Root)
                        } else if model.within(sibling_parent, any) {
                            Err(TreeError::Cycle)
                        } else {
                            Ok(())
                        };
                    assert_eq!(result, expected);
                    if expected.is_ok() && any != other {
                        model.detach(any);
                        let siblings = model
                            .children
                            .get_mut(&sibling_parent)
                            .unwrap();
                        let at = siblings
                            .iter()
                            .position(|&s| s == other)
                            .unwrap();
                        siblings.insert(at, any);
                        model
                            .parent
                            .insert(any, Some(sibling_parent));
                    }
                }
                8 => {
                    if model.parent[&any].is_none() {
                        assert_eq!(
                            ui.remove(any),
                            Err(TreeError::Root)
                        );
                    } else {
                        ui.remove(any).unwrap();
                        model.detach(any);
                        model.drop_subtree(any);
                    }
                }
                _ => ui.frame(Duration::ZERO),
            }
            if step % 50 == 0 {
                check(&ui, &model);
            }
        }
        check(&ui, &model);
    }

    fn view_element() -> Element {
        div().into_element()
    }

    fn check(ui: &Ui, model: &Model) {
        assert_eq!(ui.nodes.len(), model.parent.len());
        for (&id, &parent) in &model.parent {
            assert_eq!(ui.parent(id), parent);
            assert_eq!(children(ui, id), model.children[&id]);
            let last = ui.nodes.get(id.0).unwrap().last_child;
            assert_eq!(last, model.children[&id].last().copied());
        }
    }
}
