//! What the panel's sections and the highlight have in common.

use kurbo::Rect;
use scenery_ui::devtools::TreeNode;
use scenery_ui::{NodeId, NodeKind, RwSignal};

use crate::Dock;
use crate::highlight::{Flash, Shown};

/// What more than one part of the tools sets or follows.
#[derive(Clone, Copy)]
pub(crate) struct Shared {
    pub(crate) open: RwSignal<bool>,
    pub(crate) dock: RwSignal<Dock>,
    pub(crate) picking: RwSignal<bool>,
    pub(crate) selected: RwSignal<Option<NodeId>>,
    /// The node pointed at in the panel.
    pub(crate) hovered: RwSignal<Option<NodeId>>,
    /// Several pointed at together, instead of one.
    pub(crate) alike: RwSignal<Vec<NodeId>>,
    /// Where those are.
    pub(crate) outlined: RwSignal<Vec<Rect>>,
    pub(crate) highlight: RwSignal<Option<Shown>>,
    pub(crate) flashes: RwSignal<Vec<Flash>>,
}

impl Shared {
    pub(crate) fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            dock: RwSignal::new(Dock::default()),
            picking: RwSignal::new(false),
            selected: RwSignal::new(None),
            hovered: RwSignal::new(None),
            alike: RwSignal::new(Vec::new()),
            outlined: RwSignal::new(Vec::new()),
            highlight: RwSignal::new(None),
            flashes: RwSignal::new(Vec::new()),
        }
    }

    pub(crate) fn select(self, node: Option<NodeId>) {
        self.set(self.selected, node);
    }

    /// Sets `signal` if that changes it: what the inspected window is
    /// asked in every frame rarely does, and then nothing is done again.
    pub(crate) fn set<T: PartialEq>(
        self,
        signal: RwSignal<T>,
        value: T,
    ) {
        if signal.with_untracked(|before| *before != value) {
            signal.set(value);
        }
    }
}

/// What `node` is called: its element, or what draws it.
pub(crate) fn name(node: &TreeNode) -> &'static str {
    if let Some(tag) = node.tag {
        return tag.name();
    }
    match node.kind {
        NodeKind::Div => "div",
        NodeKind::Text => "text",
        NodeKind::Custom => node.name.unwrap_or("custom"),
        NodeKind::Surface => "surface",
        NodeKind::Field => "field",
    }
}

/// The classes of `node`, and which part of a component it is, as a
/// selector has them.
pub(crate) fn dotted(node: &TreeNode) -> String {
    let classes = node.classes.iter();
    let mut words: String =
        classes.map(|class| format!(".{class}")).collect();
    if let Some(part) = node.part {
        words += &part.to_string();
    }
    words
}

/// `value` with no more decimals than are read.
pub(crate) fn round(value: f64) -> f64 {
    // Not -0.
    (value * 100.0).round() / 100.0 + 0.0
}
