//! Input: what a host sends a [`Ui`], the handlers nodes carry, and what
//! a handler may do.
//!
//! Pointer and keyboard events are [`ui_events`]' own, modelled on the
//! W3C's; text, drag and focus events, which it lacks, are defined here.
//! An event travels as the W3C's do: down from the root to the target
//! ([`Phase::Capture`]), at the target, then back up ([`Phase::Bubble`]).

use std::any::Any;
use std::fmt;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use kurbo::{Point, Rect, Size, Vec2};
use ui_events::ScrollDelta;
use ui_events::keyboard::{KeyboardEvent, Modifiers};
use ui_events::pointer::{PointerEvent, PointerScrollEvent};

use crate::access::AccessEvent;
use crate::arena::Arena;
use crate::flags::Flags;
use crate::layout::{LayoutState, content_box};
use crate::node::{Node, NodeId};
use crate::paint::Place;
use crate::space::Spaces;
use crate::ui::{Ui, WindowId, mark};

/// Something that happened in a window, for [`Ui::input`].
#[derive(Clone, Debug)]
pub enum Input {
    /// A mouse, pen or touch did something. Positions are in the window's
    /// physical pixels; the event's own scale factor is ignored.
    ///
    /// A scroll sent this way is in the phase [`ScrollPhase::of`] its
    /// delta gives; [`Scroll`](Self::Scroll) says which it is.
    Pointer(PointerEvent),
    /// A scroll, and where it is in a gesture. Handlers are sent it as a
    /// [`PointerEvent::Scroll`]. For hosts that know the phase, which
    /// `ui_events` doesn't carry.
    Scroll(PointerScrollEvent, ScrollPhase),
    /// A key was pressed or released.
    Key(KeyboardEvent),
    /// Text was entered or is being composed.
    Text(TextEvent),
    /// Something is being dragged over the window.
    Drag(DragEvent),
    /// The window gained (`true`) or lost the keyboard.
    WindowFocus(bool),
    /// Assistive technology asks for something: a click or focus, which
    /// do as the pointer's and keyboard's would, or what a widget
    /// [said it can do](crate::Widget::accessibility).
    Access(accesskit::ActionRequest),
}

impl From<PointerEvent> for Input {
    fn from(event: PointerEvent) -> Self {
        Self::Pointer(event)
    }
}

impl From<KeyboardEvent> for Input {
    fn from(event: KeyboardEvent) -> Self {
        Self::Key(event)
    }
}

impl From<TextEvent> for Input {
    fn from(event: TextEvent) -> Self {
        Self::Text(event)
    }
}

impl From<DragEvent> for Input {
    fn from(event: DragEvent) -> Self {
        Self::Drag(event)
    }
}

/// Where a scroll is in a gesture: what lets a touchpad's content coast
/// on, or an edge spring back, when the fingers lift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScrollPhase {
    /// One scroll on its own, as each notch of a wheel is.
    #[default]
    Discrete,
    /// The fingers came down: what coasts under them stops.
    Started,
    /// The fingers moved.
    Moved,
    /// The fingers lifted, and the system moves the content on, as macOS
    /// does: the content follows, and coasts no further of its own.
    Momentum,
    /// The gesture is over: the fingers lifted, or the system's momentum
    /// ran out.
    Ended,
}

impl ScrollPhase {
    /// The phase of a scroll by `delta` that says nothing more: a notch
    /// for lines and pages, which glide, and the fingers moving for
    /// pixels, which follow at once.
    #[must_use]
    pub fn of(delta: &ScrollDelta) -> Self {
        match delta {
            ScrollDelta::PixelDelta(_) => Self::Moved,
            _ => Self::Discrete,
        }
    }
}

/// What became of an [`Input`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Outcome {
    /// The node it was sent to, if any.
    pub target: Option<NodeId>,
    /// Whether a handler called
    /// [`prevent_default`](EventCx::prevent_default), or a text field used
    /// it.
    pub default_prevented: bool,
    /// Whether the node under a drag would take it: see
    /// [`accept_drop`](EventCx::accept_drop).
    pub drop_accepted: bool,
}

/// Text arriving at the focused node, typed or through an input method.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// Text to insert, replacing any composition.
    Insert(String),
    /// Text from the clipboard: the host's answer to a request to read
    /// it, or a program's own.
    Paste(String),
    /// The text an input method is composing, shown but not yet entered.
    CompositionUpdate {
        /// All of the composed text so far.
        text: String,
        /// What is selected in it, or where its caret is, in bytes.
        selection: Option<Range<usize>>,
    },
    /// The composition ended; text it entered arrives as an
    /// [`Insert`](Self::Insert).
    CompositionEnd,
}

/// What is being dragged. Cheap to clone.
#[derive(Clone)]
pub enum DragData {
    /// Files from outside the application.
    Files(Rc<[PathBuf]>),
    /// A value of the application's own.
    Value(Rc<dyn Any>),
}

impl fmt::Debug for DragData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Files(files) => {
                f.debug_tuple("Files").field(files).finish()
            }
            Self::Value(_) => f.write_str("Value(..)"),
        }
    }
}

/// What a drag did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    /// It came over the node. Sent by the [`Ui`] before the first
    /// [`Over`](Self::Over); from a host it means the same as `Over`.
    Enter,
    /// It is over the node. One that can take it calls
    /// [`accept_drop`](EventCx::accept_drop), each time.
    Over,
    /// It left the node, or was called off.
    Leave,
    /// It was dropped on the node, which accepted it.
    Drop,
}

/// Something dragged over a window.
#[derive(Clone, Debug)]
pub struct DragEvent {
    /// What it did.
    pub kind: DragKind,
    /// Where it is in the window, in logical pixels. Handlers read
    /// [`EventCx::point`].
    pub position: Point,
    /// What is being dragged.
    pub data: DragData,
}

/// A node gaining or losing keyboard focus. Sent to that node alone; it
/// doesn't bubble, as the W3C's `focus` and `blur` don't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusEvent {
    /// It gained focus.
    Gained {
        /// Whether to show it, as CSS's `:focus-visible`.
        visible: bool,
    },
    /// It lost focus.
    Lost,
}

/// Another node shows interest in this one, or no longer does: the web's
/// `interest` and `loseinterest`. Sent to the target alone; it doesn't
/// bubble. See [`interest_for`](crate::NodeBuilder::interest_for).
///
/// A handler can [prevent](EventCx::prevent_default) either, but not
/// losing interest to Escape, or because the popover closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterestEvent {
    /// It is about to be shown. Prevented, a popover stays closed.
    Shown {
        /// The node the pointer or the keyboard is on.
        source: NodeId,
    },
    /// It is about to be lost. Prevented, a popover stays open, until the
    /// pointer or the keyboard comes and goes again.
    Lost {
        /// The node they were on.
        source: NodeId,
    },
}

/// What is in a node was scrolled, by whatever did it. Sent to that node
/// alone, once in a frame, after the frame placed what is in it; it
/// doesn't bubble, as the W3C's `scroll` on an element doesn't.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ScrollEvent {
    /// How far it is scrolled now, as
    /// [`Ui::scroll_offset`](crate::Ui::scroll_offset).
    pub offset: Vec2,
    /// How far it can be, on each axis: `offset` at the very end.
    pub end: Vec2,
}

/// Which part of its journey an event is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// On the way down to the target.
    Capture,
    /// At the target.
    Target,
    /// On the way back up.
    Bubble,
}

/// An event as it is delivered.
#[derive(Clone, Copy)]
pub(crate) enum Payload<'a> {
    Pointer(&'a PointerEvent),
    Click,
    Key(&'a KeyboardEvent),
    Text(&'a TextEvent),
    Drag(&'a DragEvent),
    Focus(FocusEvent),
    Scroll(ScrollEvent),
    Access(&'a AccessEvent),
    /// A field's text is now this.
    #[cfg(feature = "text-input")]
    Change(&'a str),
    /// Enter was pressed in a field of one line, with this text.
    #[cfg(feature = "text-input")]
    Submit(&'a str),
    /// The popover or dialog opened, or closed.
    Toggle(bool),
    Interest(InterestEvent),
    /// The window is now zoomed this far.
    Zoom(f64),
    /// A person asks for the dialog to close.
    Cancel,
}

type Callback<E> = Box<dyn FnMut(&mut EventCx<'_>, &E)>;
type ToggleCallback = Box<dyn FnMut(&mut EventCx<'_>, bool)>;
type ZoomCallback = Box<dyn FnMut(&mut EventCx<'_>, f64)>;
#[cfg(feature = "text-input")]
type TextCallback = Box<dyn FnMut(&mut EventCx<'_>, &str)>;

enum Handler {
    Pointer(Callback<PointerEvent>),
    Click(Box<dyn FnMut(&mut EventCx<'_>)>),
    Key(Callback<KeyboardEvent>),
    Text(Callback<TextEvent>),
    Drag(Callback<DragEvent>),
    Focus(Callback<FocusEvent>),
    Scroll(Callback<ScrollEvent>),
    Interest(Callback<InterestEvent>),
    Access(Callback<AccessEvent>),
    #[cfg(feature = "text-input")]
    Change(TextCallback),
    #[cfg(feature = "text-input")]
    Submit(TextCallback),
    Toggle(ToggleCallback),
    Zoom(ZoomCallback),
    Cancel(Box<dyn FnMut(&mut EventCx<'_>)>),
}

impl Handler {
    /// What it is told of.
    fn name(&self) -> &'static str {
        match self {
            Self::Pointer(_) => "pointer",
            Self::Click(_) => "click",
            Self::Key(_) => "key",
            Self::Text(_) => "text",
            Self::Drag(_) => "drag",
            Self::Focus(_) => "focus",
            Self::Scroll(_) => "scroll",
            Self::Interest(_) => "interest",
            Self::Access(_) => "access",
            #[cfg(feature = "text-input")]
            Self::Change(_) => "change",
            #[cfg(feature = "text-input")]
            Self::Submit(_) => "submit",
            Self::Toggle(_) => "toggle",
            Self::Zoom(_) => "zoom",
            Self::Cancel(_) => "cancel",
        }
    }
}

struct Listener {
    /// Whether it runs on the way down rather than on the way up.
    capture: bool,
    handler: Handler,
}

/// What a node does about events: closures, run in the order added. The
/// builders have the same methods; this adds handlers to a node already
/// made, such as a window's root, with
/// [`Ui::add_handlers`](crate::Ui::add_handlers).
///
/// ```
/// use scenery_ui::{Handlers, NodeBuilder, Ui};
///
/// let mut ui = Ui::new();
/// let window = ui.add_window();
/// let root = ui.content(window);
/// ui.add_handlers(
///     root,
///     Handlers::new().on_key(|cx, key| {
///         println!("{:?} reached the root", key.key);
///         cx.stop_propagation();
///     }),
/// );
/// ```
#[derive(Default)]
#[must_use]
pub struct Handlers {
    listeners: Vec<Listener>,
}

impl Handlers {
    /// No handlers.
    pub fn new() -> Self {
        Self::default()
    }

    fn with(mut self, capture: bool, handler: Handler) -> Self {
        self.listeners.push(Listener { capture, handler });
        self
    }

    /// Calls `f` when the node is clicked: pressed and released with the
    /// primary button or a touch, or with Enter or Space while focused.
    pub fn on_click(
        self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.with(false, Handler::Click(Box::new(f)))
    }

    /// Calls `f` with pointer events at the node or below it: presses,
    /// moves, the wheel and gestures. Also with
    /// [`Enter`](PointerEvent::Enter) and [`Leave`](PointerEvent::Leave)
    /// when a pointer comes over the node or leaves it, which don't
    /// bubble.
    pub fn on_pointer(
        self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Pointer(Box::new(f)))
    }

    /// As [`on_pointer`](Self::on_pointer), but on the way down, before
    /// the nodes below see the event.
    pub fn on_pointer_capture(
        self,
        f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
    ) -> Self {
        self.with(true, Handler::Pointer(Box::new(f)))
    }

    /// Calls `f` with keys pressed and released while the node, or one
    /// below it, has focus. A window's content root gets every key,
    /// those pressed while nothing has focus included.
    pub fn on_key(
        self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Key(Box::new(f)))
    }

    /// As [`on_key`](Self::on_key), but on the way down, before the nodes
    /// below see the key: for shortcuts that win over a focused button.
    pub fn on_key_capture(
        self,
        f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
    ) -> Self {
        self.with(true, Handler::Key(Box::new(f)))
    }

    /// Calls `f` with text entered while the node, or one below it, has
    /// focus.
    pub fn on_text(
        self,
        f: impl FnMut(&mut EventCx<'_>, &TextEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Text(Box::new(f)))
    }

    /// Calls `f` with what is dragged over the node or below it.
    pub fn on_drag(
        self,
        f: impl FnMut(&mut EventCx<'_>, &DragEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Drag(Box::new(f)))
    }

    /// Calls `f` when the node itself gains or loses focus.
    pub fn on_focus(
        self,
        f: impl FnMut(&mut EventCx<'_>, &FocusEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Focus(Box::new(f)))
    }

    /// Calls `f` when what is in the node itself was scrolled, once in a
    /// frame. What `f` changes shows in the same frame.
    ///
    /// ```
    /// use scenery_ui::style::{Overflow, Styled};
    /// use scenery_ui::{NodeBuilder, RwSignal, div};
    ///
    /// let near_end = RwSignal::new(false);
    /// let list = div().overflow_y(Overflow::Auto).on_scroll(
    ///     move |_, scroll| {
    ///         near_end.set(scroll.end.y - scroll.offset.y < 200.0);
    ///     },
    /// );
    /// # let _ = list;
    /// ```
    pub fn on_scroll(
        self,
        f: impl FnMut(&mut EventCx<'_>, &ScrollEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Scroll(Box::new(f)))
    }

    /// Calls `f` when another node shows interest in the node, or no
    /// longer does: see [`InterestEvent`].
    pub fn on_interest(
        self,
        f: impl FnMut(&mut EventCx<'_>, &InterestEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Interest(Box::new(f)))
    }

    /// Calls `f` when the node's window was [zoomed](crate::Ui::set_zoom),
    /// by a person or the program, with how far it is now: 1 for as large
    /// as it is without. Every node that has this is told, wherever it is.
    pub fn on_zoom(
        self,
        f: impl FnMut(&mut EventCx<'_>, f64) + 'static,
    ) -> Self {
        self.with(false, Handler::Zoom(Box::new(f)))
    }

    /// Calls `f` when assistive technology asks something of the node that
    /// it doesn't do by itself: to raise its number, say. Clicks, focus and
    /// scrolling are done as if by hand.
    ///
    /// A node with a [number](crate::NodeBuilder::aria_value_now) that has
    /// this is said to be able to change it:
    ///
    /// ```
    /// use scenery_ui::accesskit::{Action, ActionData};
    /// use scenery_ui::{NodeBuilder, Role, RwSignal, div};
    ///
    /// let volume = RwSignal::new(50.0);
    /// let slider = div()
    ///     .role(Role::Slider)
    ///     .aria_value_min(0.0)
    ///     .aria_value_max(100.0)
    ///     .aria_value_now(move || volume.get())
    ///     .on_access(move |_, asked| match (asked.action, &asked.data) {
    ///         (Action::Increment, _) => volume.update(|v| *v += 1.0),
    ///         (Action::Decrement, _) => volume.update(|v| *v -= 1.0),
    ///         (Action::SetValue, Some(ActionData::NumericValue(to))) => {
    ///             volume.set(*to);
    ///         }
    ///         _ => {}
    ///     });
    /// # let _ = slider;
    /// ```
    pub fn on_access(
        self,
        f: impl FnMut(&mut EventCx<'_>, &AccessEvent) + 'static,
    ) -> Self {
        self.with(false, Handler::Access(Box::new(f)))
    }

    /// Calls `f` with a field's text each time it is edited. Only fields
    /// send it, so it is their builder's alone.
    #[cfg(feature = "text-input")]
    pub(crate) fn on_change(
        self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.with(false, Handler::Change(Box::new(f)))
    }

    /// Calls `f` with a field's text when Enter is pressed on one line.
    #[cfg(feature = "text-input")]
    pub(crate) fn on_submit(
        self,
        f: impl FnMut(&mut EventCx<'_>, &str) + 'static,
    ) -> Self {
        self.with(false, Handler::Submit(Box::new(f)))
    }

    /// Calls `f` with whether the popover or dialog is open now.
    pub(crate) fn on_toggle(
        self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.with(false, Handler::Toggle(Box::new(f)))
    }

    /// Calls `f` before a person closes the dialog.
    pub(crate) fn on_cancel(
        self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.with(false, Handler::Cancel(Box::new(f)))
    }

    /// Whether anything is told of a field's edits.
    #[cfg(feature = "text-input")]
    pub(crate) fn hears_changes(&self) -> bool {
        self.listeners
            .iter()
            .any(|l| matches!(l.handler, Handler::Change(_)))
    }

    /// Whether anything is told what assistive technology asks.
    pub(crate) fn hears_access(&self) -> bool {
        self.listeners
            .iter()
            .any(|l| matches!(l.handler, Handler::Access(_)))
    }

    /// Whether anything is told of scrolling.
    pub(crate) fn hears_scrolls(&self) -> bool {
        self.listeners
            .iter()
            .any(|l| matches!(l.handler, Handler::Scroll(_)))
    }

    /// Whether anything is told of zooming.
    pub(crate) fn hears_zooms(&self) -> bool {
        self.listeners
            .iter()
            .any(|l| matches!(l.handler, Handler::Zoom(_)))
    }

    /// What each is told of, and whether on the way down.
    #[cfg(feature = "devtools")]
    pub(crate) fn names(
        &self,
    ) -> impl Iterator<Item = (&'static str, bool)> {
        self.listeners.iter().map(|l| (l.handler.name(), l.capture))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.listeners.is_empty()
    }

    pub(crate) fn append(&mut self, mut other: Self) {
        self.listeners.append(&mut other.listeners);
    }

    /// Whether the node does something when clicked.
    pub(crate) fn clickable(&self) -> bool {
        self.listeners
            .iter()
            .any(|l| matches!(l.handler, Handler::Click(_)))
    }

    /// Runs the handlers of `payload`'s kind that run on the way down
    /// (`capture`), or those that don't.
    pub(crate) fn call(
        &mut self,
        capture: bool,
        cx: &mut EventCx<'_>,
        payload: Payload<'_>,
    ) {
        for listener in &mut self.listeners {
            if listener.capture != capture {
                continue;
            }
            match (&mut listener.handler, payload) {
                (Handler::Pointer(f), Payload::Pointer(e)) => {
                    f(cx, e)
                }
                (Handler::Click(f), Payload::Click)
                | (Handler::Cancel(f), Payload::Cancel) => f(cx),
                (Handler::Toggle(f), Payload::Toggle(open)) => {
                    f(cx, open);
                }
                (Handler::Zoom(f), Payload::Zoom(zoom)) => {
                    f(cx, zoom);
                }
                (Handler::Key(f), Payload::Key(e)) => f(cx, e),
                (Handler::Text(f), Payload::Text(e)) => f(cx, e),
                (Handler::Drag(f), Payload::Drag(e)) => f(cx, e),
                (Handler::Access(f), Payload::Access(e)) => f(cx, e),
                (Handler::Focus(f), Payload::Focus(e)) => f(cx, &e),
                (Handler::Scroll(f), Payload::Scroll(e)) => {
                    f(cx, &e);
                }
                (Handler::Interest(f), Payload::Interest(e)) => {
                    f(cx, &e);
                }
                #[cfg(feature = "text-input")]
                (Handler::Change(f), Payload::Change(text))
                | (Handler::Submit(f), Payload::Submit(text)) => {
                    f(cx, text);
                }
                _ => {}
            }
        }
    }
}

impl fmt::Debug for Handlers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.listeners.iter().map(|l| l.handler.name()))
            .finish()
    }
}

/// A change to the tree that waits for the event to finish travelling.
type Deferred = Box<dyn FnOnce(&mut Ui)>;

/// What handlers asked for, carried out once the event has finished
/// travelling.
#[derive(Default)]
pub(crate) struct Requests {
    pub(crate) stopped: bool,
    pub(crate) default_prevented: bool,
    pub(crate) drop_accepted: bool,
    pub(crate) pointer: Option<CaptureRequest>,
    /// The node to focus, or `Some(None)` for none.
    pub(crate) focus: Option<Option<NodeId>>,
    /// The popover or dialog to open or close, and what was used to.
    pub(crate) toggle: Option<(NodeId, NodeId)>,
    pub(crate) deferred: Vec<Deferred>,
}

#[derive(Clone, Copy)]
pub(crate) enum CaptureRequest {
    Take(NodeId),
    Release(NodeId),
}

/// What a handler, or a [`Widget`](crate::Widget)'s event method, may
/// read and do.
///
/// The tree doesn't change while an event travels, so every handler on
/// the way sees the same one. What they ask for takes effect after it:
/// first pointer capture, then focus, then what was
/// [deferred](Self::defer), in order.
pub struct EventCx<'a> {
    pub(crate) nodes: &'a Arena<Node>,
    pub(crate) places: &'a [Place],
    pub(crate) spaces: &'a Spaces,
    pub(crate) layout: &'a LayoutState,
    /// Areas widgets asked to be drawn again, in their own space.
    pub(crate) partial: &'a mut Vec<(NodeId, Rect)>,
    pub(crate) requests: &'a mut Requests,
    pub(crate) node: NodeId,
    pub(crate) target: NodeId,
    pub(crate) phase: Phase,
    /// In the window.
    pub(crate) point: Option<Point>,
    /// What has captured the pointer.
    pub(crate) captured: Option<NodeId>,
    pub(crate) modifiers: Modifiers,
}

impl EventCx<'_> {
    fn place(&self) -> &Place {
        &self.places[self.node.slot()]
    }

    /// The node whose handler is running.
    #[must_use]
    pub fn node(&self) -> NodeId {
        self.node
    }

    /// The node the event was sent to: this node, or one below it.
    #[must_use]
    pub fn target(&self) -> NodeId {
        self.target
    }

    /// The window this node is in.
    #[must_use]
    pub fn window(&self) -> WindowId {
        let parent = |id: &NodeId| self.nodes.get(id.0)?.parent;
        let root = std::iter::successors(Some(self.node), parent)
            .last()
            .expect("the node itself is the first");
        WindowId(root)
    }

    /// Which part of its journey the event is on.
    #[must_use]
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Where the pointer is in this node's own space: logical pixels from
    /// its border box's top-left. `None` for events with no position,
    /// such as keys, and a click made with one.
    #[must_use]
    pub fn point(&self) -> Option<Point> {
        let place = self.place();
        let origin = place.rect.origin().to_vec2()
            + self.spaces.to_window(place.space);
        self.point.map(|point| point - origin)
    }

    /// Where the pointer is in the window, in logical pixels.
    #[must_use]
    pub fn window_point(&self) -> Option<Point> {
        self.point
    }

    /// The size of this node's border box.
    #[must_use]
    pub fn size(&self) -> Size {
        self.place().rect.size()
    }

    /// The size of `id`'s content box, which is what is within its
    /// padding: the `contentBoxSize` a browser's `ResizeObserver` gives.
    /// `None` if it was removed.
    #[must_use]
    pub fn content_box_size(&self, id: NodeId) -> Option<Size> {
        self.nodes.get(id.0)?;
        Some(content_box(self.layout.get(id.slot())).size())
    }

    /// The modifier keys held.
    #[must_use]
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// This node's flags: whether it is hovered, pressed or focused.
    #[must_use]
    pub fn flags(&self) -> Flags {
        self.nodes.get(self.node.0).map_or(Flags::NONE, Node::flags)
    }

    /// Stops the event here: no node further along sees it. This node's
    /// other handlers still do, and default actions still happen.
    pub fn stop_propagation(&mut self) {
        self.requests.stopped = true;
    }

    /// Stops what the [`Ui`] would do about the event itself: focusing
    /// what is pressed, moving focus on Tab, clicking on Enter and Space,
    /// closing a popover or a dialog, opening what a button does, and in a
    /// text field, typing and selecting.
    pub fn prevent_default(&mut self) {
        self.requests.default_prevented = true;
    }

    /// Sends this pointer's events to this node from now on, wherever it
    /// goes, until its last button is released. Works only while a button
    /// is down or a touch lasts. If the node loses the pointer before
    /// that, to another node or with the window's focus, it gets a
    /// [`Cancel`](PointerEvent::Cancel).
    ///
    /// To drag, take the pointer when it is pressed and follow it while
    /// you [have it](Self::has_pointer_capture), as on the web:
    ///
    /// ```
    /// use scenery_ui::ui_events::pointer::{PointerButton, PointerEvent};
    /// use scenery_ui::{NodeBuilder, RwSignal, div};
    ///
    /// let at = RwSignal::new(0.0);
    /// let strip = div().on_pointer(move |cx, event| {
    ///     match event {
    ///         PointerEvent::Down(press)
    ///             if press.button == Some(PointerButton::Primary) =>
    ///         {
    ///             cx.capture_pointer();
    ///         }
    ///         PointerEvent::Move(_) if cx.has_pointer_capture() => {}
    ///         _ => return,
    ///     }
    ///     if let Some(point) = cx.point() {
    ///         at.set((point.x / cx.size().width).clamp(0.0, 1.0));
    ///     }
    /// });
    /// # let _ = strip;
    /// ```
    pub fn capture_pointer(&mut self) {
        self.requests.pointer = Some(CaptureRequest::Take(self.node));
    }

    /// Lets go of the pointer, if this node had captured it.
    pub fn release_pointer(&mut self) {
        self.requests.pointer =
            Some(CaptureRequest::Release(self.node));
    }

    /// Whether this node has the pointer of this event: it
    /// [asked for it](Self::capture_pointer), or a touch began on it. As
    /// the web's `hasPointerCapture`, true from the moment it is asked for
    /// and still while the pointer goes up.
    #[must_use]
    pub fn has_pointer_capture(&self) -> bool {
        match self.requests.pointer {
            Some(CaptureRequest::Take(id)) => id == self.node,
            Some(CaptureRequest::Release(id)) if id == self.node => {
                false
            }
            _ => self.captured == Some(self.node),
        }
    }

    /// Moves focus to `id`, as [`Ui::focus`] does.
    pub fn focus(&mut self, id: NodeId) {
        self.requests.focus = Some(Some(id));
    }

    /// Takes focus from whatever has it.
    pub fn blur(&mut self) {
        self.requests.focus = Some(None);
    }

    /// Offers to take what is being dragged if it is dropped here: called
    /// while handling each [`DragKind::Over`].
    pub fn accept_drop(&mut self) {
        self.requests.drop_accepted = true;
    }

    /// Records this node again in the next frame, and draws all of it
    /// again.
    pub fn request_paint(&mut self) {
        mark(self.nodes, self.node, Flags::PAINT);
    }

    /// Records this node again in the next frame, but draws again only
    /// `area` of it, in its own space. For a widget where a small part
    /// changed: ask for where the part was and where it is now.
    pub fn request_paint_rect(&mut self, area: Rect) {
        mark(self.nodes, self.node, Flags::PAINT_PART);
        self.partial.push((self.node, area));
    }

    /// Measures this node again in the next frame, and records it again.
    pub fn request_layout(&mut self) {
        mark(self.nodes, self.node, Flags::LAYOUT | Flags::PAINT);
    }

    /// Has what this event changes change at once, whatever its
    /// `transition` says, as for a theme: see
    /// [`Ui::skip_transitions`].
    ///
    /// ```
    /// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, div};
    ///
    /// let light = RwSignal::new(false);
    /// let switch = div().child("Theme").on_click(move |cx| {
    ///     light.update(|on| *on = !*on);
    ///     cx.skip_transitions();
    /// });
    /// ```
    pub fn skip_transitions(&mut self) {
        self.requests.deferred.push(Box::new(Ui::skip_transitions));
    }

    /// Runs `f` with the whole [`Ui`] once the event has finished
    /// travelling: how a handler changes the tree, or another node.
    ///
    /// ```
    /// use scenery_ui::{NodeBuilder, ParentBuilder, div, text};
    ///
    /// // A row that removes itself when clicked.
    /// let row = div().child(text("Dismiss")).on_click(|cx| {
    ///     let row = cx.node();
    ///     cx.defer(move |ui| {
    ///         // Refused, harmlessly, if something else removed it.
    ///         let _ = ui.remove(row);
    ///     });
    /// });
    /// ```
    pub fn defer(&mut self, f: impl FnOnce(&mut Ui) + 'static) {
        #[cfg(feature = "reactive")]
        let f = crate::reactive::owned_here(f);
        self.requests.deferred.push(Box::new(f));
    }
}

impl fmt::Debug for EventCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventCx")
            .field("node", &self.node)
            .field("target", &self.target)
            .field("phase", &self.phase)
            .field("point", &self.point())
            .finish_non_exhaustive()
    }
}
