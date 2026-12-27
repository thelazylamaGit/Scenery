//! Node identity, and the record every node keeps.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};

use scenery_ui_style::Tag;

use crate::arena::{Arena, Key};
#[cfg(feature = "text-input")]
use crate::field::Field;
use crate::flags::Flags;
use crate::text::TextData;
use crate::widget::Held;

/// A node in a [`Ui`](crate::Ui): 8 bytes, `Copy`, and 8 as an `Option`
/// too.
///
/// An ID names its node until the node is removed, and after that names
/// nothing: never a node made later, and never a node of another `Ui`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub(crate) Key<Node>);

impl NodeId {
    /// The node's key as the 64 bits cephal names it by: keys pass to
    /// layout unchanged.
    pub(crate) fn to_bits(self) -> u64 {
        self.0.to_bits()
    }

    /// The node cephal named by `bits`, from [`to_bits`](Self::to_bits).
    pub(crate) fn from_bits(bits: u64) -> Self {
        Self(
            Key::from_bits(bits)
                .expect("cephal names only our nodes"),
        )
    }

    /// The node's slot in the arena: its index in the per-node columns.
    pub(crate) fn slot(self) -> usize {
        self.0.index() as usize
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("NodeId").field(&self.0).finish()
    }
}

/// What a node is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// A box that holds other nodes, as HTML's `div`.
    Div,
    /// A run of text.
    Text,
    /// A [`Widget`](crate::Widget) of the application's own.
    Custom,
    /// A box the host paints into, such as a movie's.
    Surface,
    /// Text to type into, from
    #[cfg_attr(
        feature = "text-input",
        doc = "[`text_input`](crate::text_input)."
    )]
    #[cfg_attr(not(feature = "text-input"), doc = "`text_input`.")]
    Field,
}

/// A node's kind, with the key to its data in that kind's column.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Div,
    Text(Key<TextData>),
    Custom(Key<Held>),
    Surface,
    #[cfg(feature = "text-input")]
    Field(Key<Field>),
    /// Where the nodes a region puts in go. It is linked among its
    /// siblings, but no pass sees it and no one is given its ID.
    #[cfg_attr(
        not(feature = "reactive"),
        expect(dead_code, reason = "only `show` and `each` make it")
    )]
    Marker,
}

impl Kind {
    pub(crate) fn public(self) -> Option<NodeKind> {
        Some(match self {
            Self::Div => NodeKind::Div,
            Self::Text(_) => NodeKind::Text,
            Self::Custom(_) => NodeKind::Custom,
            Self::Surface => NodeKind::Surface,
            #[cfg(feature = "text-input")]
            Self::Field(_) => NodeKind::Field,
            Self::Marker => return None,
        })
    }

    /// Whether it may hold children.
    pub(crate) fn holds_children(self) -> bool {
        matches!(self, Self::Div)
    }
}

/// What every node has: its links, its kind and its flags. Plain data, so
/// passes can read nodes from several threads later; what only some kinds
/// have lives in their columns.
pub(crate) struct Node {
    pub(crate) parent: Option<NodeId>,
    pub(crate) first_child: Option<NodeId>,
    pub(crate) last_child: Option<NodeId>,
    pub(crate) prev_sibling: Option<NodeId>,
    pub(crate) next_sibling: Option<NodeId>,
    pub(crate) kind: Kind,
    /// The element it is, unless it is text or draws itself.
    pub(crate) tag: Option<Tag>,
    /// Atomic so a pass holding the tree shared, on any thread, can mark
    /// work. Relaxed throughout: the frame's passes run one after another,
    /// and that ordering is what readers rely on.
    flags: AtomicU32,
    /// Whether this is one of a window's roots, which never move.
    pub(crate) is_root: bool,
}

impl Node {
    pub(crate) fn new(kind: Kind, flags: Flags) -> Self {
        Self {
            parent: None,
            first_child: None,
            last_child: None,
            prev_sibling: None,
            next_sibling: None,
            kind,
            tag: None,
            flags: AtomicU32::new(flags.bits()),
            is_root: false,
        }
    }

    /// Whether it only [marks](Kind::Marker) a place among its siblings.
    #[inline]
    pub(crate) fn is_marker(&self) -> bool {
        matches!(self.kind, Kind::Marker)
    }

    /// Whether CSS counts it among its siblings: a tooltip is beside a node
    /// but a part of it.
    #[inline]
    pub(crate) fn is_sibling(&self) -> bool {
        !self.is_marker() && self.tag != Some(Tag::Tooltip)
    }

    pub(crate) fn flags(&self) -> Flags {
        Flags::from_bits(self.flags.load(Ordering::Relaxed))
    }

    /// Sets `flags`, and returns the flags as they were.
    pub(crate) fn insert_flags(&self, flags: Flags) -> Flags {
        Flags::from_bits(
            self.flags.fetch_or(flags.bits(), Ordering::Relaxed),
        )
    }

    /// Clears `flags`, and returns the flags as they were.
    pub(crate) fn remove_flags(&self, flags: Flags) -> Flags {
        Flags::from_bits(
            self.flags.fetch_and(!flags.bits(), Ordering::Relaxed),
        )
    }
}

/// The first node that `is` picks, from `at` in the direction of `step`.
#[inline]
pub(crate) fn first_that(
    nodes: &Arena<Node>,
    is: impl Fn(&Node) -> bool,
    mut at: Option<NodeId>,
    step: impl Fn(&Node) -> Option<NodeId>,
) -> Option<NodeId> {
    while let Some(id) = at {
        let node = nodes.get(id.0).expect("linked nodes are live");
        if is(node) {
            break;
        }
        at = step(node);
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_fits_a_cache_line() {
        assert_eq!(size_of::<NodeId>(), 8);
        assert_eq!(size_of::<Option<NodeId>>(), 8);
        assert!(size_of::<Node>() <= 64, "{}", size_of::<Node>());
    }

    #[test]
    fn nodes_can_be_read_from_other_threads() {
        fn sync<T: Sync + Send>() {}
        sync::<Node>();
    }
}
