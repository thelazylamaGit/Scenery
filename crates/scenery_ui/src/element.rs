//! Describing nodes before they are made: the builders and [`IntoNode`].

use std::fmt;
use std::sync::Arc;

use ui_events::keyboard::KeyboardEvent;
use ui_events::pointer::PointerEvent;

use crate::event::{
    DragEvent, EventCx, FocusEvent, Handlers, TextEvent,
};
use crate::flags::Flags;
use crate::style::{BoxStyle, TextStyle};
use crate::widget::Widget;

/// A node not yet in a [`Ui`](crate::Ui), with its children: what the
/// builders make, and what [`Ui::mount`](crate::Ui::mount) puts in.
pub struct Element {
    pub(crate) kind: ElementKind,
    pub(crate) base: Base,
    pub(crate) children: Vec<Element>,
}

/// What a description of any kind of node holds.
#[derive(Debug, Default)]
pub(crate) struct Base {
    pub(crate) style: BoxStyle,
    pub(crate) handlers: Handlers,
    /// State it starts with: focusable, a focus scope, disabled.
    pub(crate) flags: Flags,
}

pub(crate) enum ElementKind {
    View,
    Text(Arc<str>, TextStyle),
    Custom(Box<dyn Widget>),
    Movie,
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = match &self.kind {
            ElementKind::View => f.debug_struct("View"),
            ElementKind::Text(content, _) => {
                let mut out = f.debug_struct("Text");
                out.field("content", content);
                out
            }
            ElementKind::Custom(widget) => {
                let mut out = f.debug_struct("Custom");
                out.field("widget", &widget.name());
                out
            }
            ElementKind::Movie => f.debug_struct("Movie"),
        };
        if !self.children.is_empty() {
            out.field("children", &self.children);
        }
        out.finish_non_exhaustive()
    }
}

/// Anything that describes a node: the builders, and strings for text.
pub trait IntoNode {
    /// The node this describes.
    fn into_element(self) -> Element;
}

impl IntoNode for Element {
    fn into_element(self) -> Element {
        self
    }
}

/// Gives a builder what every kind of node has: its box style, its
/// handlers and its state.
macro_rules! common {
    ($builder:ty) => {
        impl $builder {
            /// This node with its box style changed by `change`, from
            /// what it was (CSS's initial values to begin with).
            pub fn style(
                mut self,
                change: impl FnOnce(&mut BoxStyle),
            ) -> Self {
                change(&mut self.base.style);
                self
            }

            /// This node, able to have keyboard focus or not (as by
            /// default): reached with Tab, in the tree's order, and by
            /// pressing it.
            pub fn focusable(self, focusable: bool) -> Self {
                self.flag(Flags::FOCUSABLE, focusable)
            }

            /// This node, keeping Tab among the nodes in it once one has
            /// focus, or not (as by default): for popovers and dialogs.
            pub fn focus_scope(self, scope: bool) -> Self {
                self.flag(Flags::FOCUS_SCOPE, scope)
            }

            /// This node, with everything in it, ignoring input or not
            /// (as by default): see
            /// [`Ui::set_disabled`](crate::Ui::set_disabled).
            pub fn disabled(self, disabled: bool) -> Self {
                self.flag(Flags::DISABLED, disabled)
            }

            fn flag(mut self, flag: Flags, on: bool) -> Self {
                self.base.flags = if on {
                    self.base.flags | flag
                } else {
                    self.base.flags.difference(flag)
                };
                self
            }

            fn handlers(
                mut self,
                add: impl FnOnce(Handlers) -> Handlers,
            ) -> Self {
                self.base.handlers =
                    add(std::mem::take(&mut self.base.handlers));
                self
            }

            /// Calls `f` when this node is clicked: see
            /// [`Handlers::on_click`].
            pub fn on_click(
                self,
                f: impl FnMut(&mut EventCx<'_>) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_click(f))
            }

            /// Calls `f` with pointer events at this node or below
            /// it: see
            /// [`Handlers::on_pointer`].
            pub fn on_pointer(
                self,
                f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_pointer(f))
            }

            /// Calls `f` with pointer events before the nodes below
            /// see them: see
            /// [`Handlers::on_pointer_capture`].
            pub fn on_pointer_capture(
                self,
                f: impl FnMut(&mut EventCx<'_>, &PointerEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_pointer_capture(f))
            }

            /// Calls `f` with keys while this node, or one below
            /// it, has focus: see
            /// [`Handlers::on_key`].
            pub fn on_key(
                self,
                f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_key(f))
            }

            /// Calls `f` with keys before the nodes below see them: see
            /// [`Handlers::on_key_capture`].
            pub fn on_key_capture(
                self,
                f: impl FnMut(&mut EventCx<'_>, &KeyboardEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_key_capture(f))
            }

            /// Calls `f` with text entered at this node or below it: see
            /// [`Handlers::on_text`].
            pub fn on_text(
                self,
                f: impl FnMut(&mut EventCx<'_>, &TextEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_text(f))
            }

            /// Calls `f` with what is dragged over this node or
            /// below it: see
            /// [`Handlers::on_drag`].
            pub fn on_drag(
                self,
                f: impl FnMut(&mut EventCx<'_>, &DragEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_drag(f))
            }

            /// Calls `f` when this node gains or loses focus: see
            /// [`Handlers::on_focus`].
            pub fn on_focus(
                self,
                f: impl FnMut(&mut EventCx<'_>, &FocusEvent) + 'static,
            ) -> Self {
                self.handlers(|h| h.on_focus(f))
            }
        }
    };
}

/// A box that holds other nodes, as HTML's `div`; made with [`view`].
#[derive(Debug, Default)]
#[must_use]
pub struct View {
    base: Base,
    children: Vec<Element>,
}

common!(View);

impl View {
    /// This view with `child` after its other children.
    pub fn child(mut self, child: impl IntoNode) -> Self {
        self.children.push(child.into_element());
        self
    }

    /// This view with `children` after its other children.
    pub fn children<I>(mut self, children: I) -> Self
    where
        I: IntoIterator,
        I::Item: IntoNode,
    {
        self.children
            .extend(children.into_iter().map(IntoNode::into_element));
        self
    }
}

impl IntoNode for View {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::View,
            base: self.base,
            children: self.children,
        }
    }
}

/// A run of text; made with [`text`], or from a string.
#[derive(Debug)]
#[must_use]
pub struct Text {
    content: Arc<str>,
    base: Base,
    text_style: TextStyle,
}

common!(Text);

impl Text {
    /// This text with its text style changed by `change`.
    pub fn text_style(
        mut self,
        change: impl FnOnce(&mut TextStyle),
    ) -> Self {
        change(&mut self.text_style);
        self
    }
}

impl IntoNode for Text {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Text(self.content, self.text_style),
            base: self.base,
            children: Vec::new(),
        }
    }
}

impl IntoNode for &str {
    fn into_element(self) -> Element {
        text(self).into_element()
    }
}

impl IntoNode for String {
    fn into_element(self) -> Element {
        text(self).into_element()
    }
}

impl IntoNode for Arc<str> {
    fn into_element(self) -> Element {
        text(self).into_element()
    }
}

/// A node that is a [`Widget`]; made with [`custom`].
#[must_use]
pub struct Custom {
    widget: Box<dyn Widget>,
    base: Base,
}

common!(Custom);

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Custom")
            .field("widget", &self.widget.name())
            .finish_non_exhaustive()
    }
}

impl IntoNode for Custom {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Custom(self.widget),
            base: self.base,
            children: Vec::new(),
        }
    }
}

/// A box the host draws a movie into; made with [`movie`].
#[derive(Debug, Default)]
#[must_use]
pub struct Movie {
    base: Base,
}

common!(Movie);

impl IntoNode for Movie {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Movie,
            base: self.base,
            children: Vec::new(),
        }
    }
}

/// An empty box to put other nodes in.
pub fn view() -> View {
    View::default()
}

/// A run of text showing `content`.
pub fn text(content: impl Into<Arc<str>>) -> Text {
    Text {
        content: content.into(),
        base: Base::default(),
        text_style: TextStyle::default(),
    }
}

/// A node that is `widget`.
pub fn custom(widget: impl Widget) -> Custom {
    Custom {
        widget: Box::new(widget),
        base: Base::default(),
    }
}

/// A box for a movie, which the host paints into it each frame: a
/// player's preview. Size it with its style; it measures nothing.
/// [`Ui::paint`](crate::Ui::paint) hands the host its place.
pub fn movie() -> Movie {
    Movie::default()
}
