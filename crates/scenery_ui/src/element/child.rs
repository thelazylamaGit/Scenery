//! What goes in a node.

use std::fmt;

use super::{Element, IntoNode};
#[cfg(feature = "reactive")]
use crate::reactive::region::Contents;

/// What goes in a div: a node, or with the `reactive` feature nodes that
/// come and go. Any [`IntoChild`] makes one.
pub struct Child(pub(crate) ChildKind);

pub(crate) enum ChildKind {
    Node(Element),
    #[cfg(feature = "reactive")]
    Region(Box<dyn Contents>),
}

#[cfg(feature = "reactive")]
impl Child {
    pub(crate) fn region(contents: Box<dyn Contents>) -> Self {
        Self(ChildKind::Region(contents))
    }
}

impl From<Element> for Child {
    fn from(element: Element) -> Self {
        Self(ChildKind::Node(element))
    }
}

impl fmt::Debug for Child {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            ChildKind::Node(element) => element.fmt(f),
            #[cfg(feature = "reactive")]
            ChildKind::Region(_) => {
                f.write_str("nodes that come and go")
            }
        }
    }
}

/// Anything that can go in a [`Div`](crate::Div): what describes a node
/// ([`IntoNode`]), and with the `reactive` feature `show` and `each`. A
/// component that returns one of those returns `impl IntoChild`.
pub trait IntoChild {
    /// What this puts in a div.
    fn into_child(self) -> Child;
}

impl<T: IntoNode> IntoChild for T {
    fn into_child(self) -> Child {
        self.into_element().into()
    }
}

impl IntoChild for Child {
    fn into_child(self) -> Child {
        self
    }
}

/// What [`ParentBuilder::child`](crate::ParentBuilder::child) takes: one of
/// [`IntoChild`], or any number of the same kind, as an array, an `Option`
/// or an iterator.
///
/// `M` tells the two apart, so callers never name it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't go in a node",
    note = "it takes a node, text, `show` or `each`, or an array, an \
            `Option` or an iterator of one of them"
)]
pub trait IntoChildren<M> {
    /// Puts them after `children`.
    fn add_to(self, children: &mut Vec<Child>);
}

/// [`IntoChildren`]'s marker for one.
#[derive(Debug)]
pub struct One(());

impl<T: IntoChild> IntoChildren<One> for T {
    fn add_to(self, children: &mut Vec<Child>) {
        children.push(self.into_child());
    }
}

/// [`IntoChildren`]'s marker for any number.
#[derive(Debug)]
pub struct Many(());

impl<T> IntoChildren<Many> for T
where
    T: IntoIterator,
    T::Item: IntoChild,
{
    fn add_to(self, children: &mut Vec<Child>) {
        children.extend(self.into_iter().map(IntoChild::into_child));
    }
}
