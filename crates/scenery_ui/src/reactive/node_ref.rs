//! Handles to nodes that are yet to be made.

use std::fmt;

use scenery_ui_style::{FollowTarget, IntoProp, One, Styled};

use super::RwSignal;
use crate::node::NodeId;
use crate::style::PositionAnchor;

/// Which node a builder made, for the rest of a component to refer to: a
/// handler that moves focus to it, say. As Leptos's `NodeRef`, or a Vue
/// template's `ref`.
///
/// It is made before the node and given to it with `node_ref`. It names
/// nothing until the node is made, and nothing again once it is removed.
/// It is a signal, so what reads it follows that, and it copies into
/// closures and belongs to its component as an [`RwSignal`] does.
///
/// ```
/// use scenery_ui::{
///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, div, text_input,
/// };
///
/// fn search() -> impl IntoNode {
///     let field = NodeRef::new();
///     div()
///         .child(text_input().node_ref(field))
///         .child(div().child("Search").on_click(move |cx| {
///             if let Some(field) = field.get() {
///                 cx.focus(field);
///             }
///         }))
/// }
/// ```
///
/// For one node at a time. Given to several, it names the last made.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeRef(RwSignal<Option<NodeId>>);

impl NodeRef {
    /// One that names no node yet.
    #[track_caller]
    #[must_use]
    pub fn new() -> Self {
        Self(RwSignal::new(None))
    }

    /// The node, while there is one. The closure reading it then follows
    /// which it is.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    #[must_use]
    pub fn get(&self) -> Option<NodeId> {
        self.0.get()
    }

    /// The node, while there is one, without following it.
    ///
    /// # Panics
    ///
    /// If it was dropped with what it was made for.
    #[track_caller]
    #[must_use]
    pub fn get_untracked(&self) -> Option<NodeId> {
        self.0.get_untracked()
    }

    /// As [`get`](Self::get), or `None` if it was dropped.
    pub(super) fn try_get(self) -> Option<Option<NodeId>> {
        self.0.try_get()
    }

    /// Has it name `id`, just made.
    pub(super) fn fill(self, id: NodeId) {
        self.0.set(Some(id));
    }

    /// Has it name nothing, as `id` was removed, unless it has named
    /// another since, or went with its component.
    pub(super) fn clear(self, id: NodeId) {
        if self.0.try_get_untracked() == Some(Some(id)) {
            self.0.set(None);
        }
    }
}

/// The node, for as long as there is one: read in a closure, which follows
/// it, to go from one anchor to another.
///
/// ```
/// use scenery_ui::style::{PositionAnchor, Styled};
/// use scenery_ui::{IntoNode, NodeRef, RwSignal, div};
///
/// fn highlight(
///     tabs: [NodeRef; 3],
///     chosen: RwSignal<usize>,
/// ) -> impl IntoNode {
///     div().position_anchor(move || {
///         PositionAnchor::from(tabs[chosen.get()])
///     })
/// }
/// ```
impl From<NodeRef> for PositionAnchor {
    fn from(node: NodeRef) -> Self {
        let id = node.try_get().flatten();
        id.map_or(Self::None, |id| Self::Node(id.to_bits()))
    }
}

/// [`IntoProp`]'s marker for nodes that others are placed by.
#[derive(Debug)]
pub struct Named(());

impl<S> IntoProp<S, One<PositionAnchor>, Named> for NodeRef
where
    S: Styled<Target: FollowTarget>,
{
    fn set(self, on: &mut S, kind: One<PositionAnchor>) {
        IntoProp::set(move || PositionAnchor::from(self), on, kind);
    }
}

impl Default for NodeRef {
    #[track_caller]
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("NodeRef")
            .field(&self.0.try_get_untracked().flatten())
            .finish()
    }
}
