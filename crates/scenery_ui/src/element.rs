//! Describing nodes before they are made: the builders and [`IntoNode`].

use std::fmt;
use std::sync::Arc;

use crate::style::{BoxStyle, TextStyle};
use crate::widget::Widget;

/// A node not yet in a [`Ui`](crate::Ui), with its children: what the
/// builders make, and what [`Ui::mount`](crate::Ui::mount) puts in.
pub struct Element {
    pub(crate) kind: ElementKind,
    pub(crate) style: BoxStyle,
    pub(crate) children: Vec<Element>,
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

/// Gives a builder its box style method.
macro_rules! box_style {
    ($builder:ty) => {
        impl $builder {
            /// This node with its box style changed by `change`, from
            /// what it was (CSS's initial values to begin with).
            pub fn style(
                mut self,
                change: impl FnOnce(&mut BoxStyle),
            ) -> Self {
                change(&mut self.style);
                self
            }
        }
    };
}

/// A box that holds other nodes, as HTML's `div`; made with [`view`].
#[derive(Debug, Default)]
#[must_use]
pub struct View {
    style: BoxStyle,
    children: Vec<Element>,
}

box_style!(View);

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
            style: self.style,
            children: self.children,
        }
    }
}

/// A run of text; made with [`text`], or from a string.
#[derive(Clone, Debug)]
#[must_use]
pub struct Text {
    content: Arc<str>,
    style: BoxStyle,
    text_style: TextStyle,
}

box_style!(Text);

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
            style: self.style,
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
    style: BoxStyle,
}

box_style!(Custom);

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
            style: self.style,
            children: Vec::new(),
        }
    }
}

/// A box the host draws a movie into; made with [`movie`].
#[derive(Debug, Default)]
#[must_use]
pub struct Movie {
    style: BoxStyle,
}

box_style!(Movie);

impl IntoNode for Movie {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Movie,
            style: self.style,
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
        style: BoxStyle::INITIAL,
        text_style: TextStyle::default(),
    }
}

/// A node that is `widget`.
pub fn custom(widget: impl Widget) -> Custom {
    Custom {
        widget: Box::new(widget),
        style: BoxStyle::INITIAL,
    }
}

/// A box for a movie, which the host paints into it each frame: a
/// player's preview. Size it with its style; it measures nothing.
/// [`Ui::paint`](crate::Ui::paint) hands the host its place.
pub fn movie() -> Movie {
    Movie::default()
}
