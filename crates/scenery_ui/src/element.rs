//! Describing nodes before they are made: the builders and [`IntoNode`].
//!
//! A builder is its [`NodeProps`], which every kind of node has, and what
//! only its own kind has, as a [`Div`]'s children. The traits in `builder`
//! give all of them the same methods, and each becomes an [`Element`],
//! which a [`Ui`](crate::Ui) makes a node of.

use std::fmt;
use std::sync::Arc;

#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::widget::Widget;

/// Has a builder say that its node is its `props`.
macro_rules! holds_props {
    ($builder:ident) => {
        impl scenery_ui_style::AsNode for $builder {
            type Props = crate::element::NodeProps;

            fn props_mut(&mut self) -> &mut Self::Props {
                &mut self.props
            }
        }
    };
}

mod builder;
mod child;
mod custom;
mod dialog;
mod div;
mod label;
mod props;
mod text;
#[cfg(feature = "text-input")]
mod text_input;
mod tooltip;
mod value;

pub use builder::{NodeBuilder, ParentBuilder};
pub(crate) use child::ChildKind;
pub use child::{Child, IntoChild, IntoChildren};
pub use custom::{Custom, Surface, canvas, custom, surface};
pub use dialog::{Dialog, dialog};
pub use div::{Div, div, h1, h2, h3, h4, h5, h6, hr, li, p, ul};
pub use label::{Label, label};
pub(crate) use props::Extra;
pub use props::NodeProps;
pub use text::{Content, Text, text};
#[cfg(feature = "text-input")]
pub use text_input::{TextInput, text_input};
pub use tooltip::Tooltip;
pub use value::{Condition, Number, Tristate};

/// A node not yet in a [`Ui`](crate::Ui), with its children: what the
/// builders make, and what [`Ui::mount`](crate::Ui::mount) puts in.
pub struct Element {
    pub(crate) kind: ElementKind,
    pub(crate) props: NodeProps,
    pub(crate) children: Vec<Child>,
}

pub(crate) enum ElementKind {
    Div,
    Text(Arc<str>),
    Custom(Box<dyn Widget>),
    Surface,
    #[cfg(feature = "text-input")]
    Field(Box<Field>),
}

impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = match &self.kind {
            ElementKind::Div => f.debug_struct("Div"),
            ElementKind::Text(content) => {
                let mut out = f.debug_struct("Text");
                out.field("content", content);
                out
            }
            ElementKind::Custom(widget) => {
                let mut out = f.debug_struct("Custom");
                out.field("widget", &widget.name());
                out
            }
            ElementKind::Surface => f.debug_struct("Surface"),
            #[cfg(feature = "text-input")]
            ElementKind::Field(_) => f.debug_struct("TextInput"),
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
