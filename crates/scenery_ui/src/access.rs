//! What assistive technology, such as a screen reader, is told of nodes,
//! and what it asks of widgets.

use std::fmt;
use std::sync::Arc;

use accesskit::{Action, ActionData, Node, Role};
use kurbo::Size;

use crate::node::NodeId;
use crate::popup::PopoverTargetAction;

/// What a node says of itself to assistive technology, over what is known
/// without: its text, whether it is disabled, and what can be done with
/// it. The builders have the same methods; this changes a node already
/// made, with [`Ui::set_access`](crate::Ui::set_access).
///
/// A node that doesn't say its role has one by what it is: text is a
/// [`Label`](Role::Label), what can be both focused and clicked a
/// [`Button`](Role::Button), a div with a label a [`Group`](Role::Group),
/// and a custom or surface node with one an [`Image`](Role::Image). Other
/// nodes are left out, though what is in them isn't.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct Access {
    pub(crate) role: Option<Role>,
    pub(crate) label: Option<Arc<str>>,
    pub(crate) toggled: Option<bool>,
    pub(crate) selected: Option<bool>,
    /// Boxed, as few nodes have any.
    related: Option<Box<Related>>,
}

/// The other nodes a node names.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Related {
    pub(crate) labelled_by: Option<NodeId>,
    pub(crate) controls: Option<NodeId>,
    /// The popover or dialog it opens.
    pub(crate) popover: Option<NodeId>,
    /// What a click does to that.
    pub(crate) action: PopoverTargetAction,
    /// What shows while the pointer or the keyboard is on it.
    pub(crate) interest: Option<NodeId>,
}

impl Related {
    pub(crate) fn nodes(self) -> impl Iterator<Item = NodeId> {
        [self.labelled_by, self.controls, self.popover, self.interest]
            .into_iter()
            .flatten()
    }
}

impl Access {
    /// Nothing over what is known.
    pub fn new() -> Self {
        Self::default()
    }

    /// What kind of thing it is.
    pub fn role(mut self, role: Role) -> Self {
        self.role = Some(role);
        self
    }

    /// What it is called.
    pub fn label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Whether it is ticked, or on.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// Whether it is the chosen one of several.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// What it is called: the text in `node`, such as a dialog's title.
    pub fn labelled_by(self, node: NodeId) -> Self {
        self.relate(|related| related.labelled_by = Some(node))
    }

    /// What it changes: the panel a tab shows, say.
    pub fn controls(self, node: NodeId) -> Self {
        self.relate(|related| related.controls = Some(node))
    }

    /// The other nodes it names.
    pub(crate) fn related(&self) -> Related {
        self.related.as_deref().copied().unwrap_or_default()
    }

    /// This, with `change` made to the nodes it names.
    pub(crate) fn relate(
        mut self,
        change: impl FnOnce(&mut Related),
    ) -> Self {
        let mut related = self.related();
        change(&mut related);
        self.related = (related != Related::default())
            .then(|| Box::new(related));
        self
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether what has `role` is called by the text in it, unless it has a
/// label. That text is then only its name, and nothing of its own.
pub(crate) fn named_by_content(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::DefaultButton
            | Role::Heading
            | Role::Label
            | Role::Link
            | Role::ListBoxOption
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::MenuListOption
            | Role::RadioButton
            | Role::Switch
            | Role::Tab
            | Role::Tooltip
    )
}

/// What a widget describes itself with: see
/// [`Widget::accessibility`](crate::Widget::accessibility).
pub struct AccessCx<'a> {
    pub(crate) size: Size,
    pub(crate) node: &'a mut Node,
    pub(crate) items: &'a mut Vec<(u64, Node)>,
}

impl AccessCx<'_> {
    /// The size of its border box.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// What is said of the widget itself, to add to. It starts with what
    /// its node says, its place, and its node's click and focus.
    pub fn node(&mut self) -> &mut Node {
        self.node
    }

    /// Adds something in the widget that is no node of the tree, such as
    /// one keyframe of a track, after those before it.
    ///
    /// `key` tells it from the widget's others, and is the same each time
    /// for the same one. `item`'s bounds are in the widget's own space.
    /// What is asked of it arrives with its key, in
    /// [`AccessEvent::item`].
    pub fn item(&mut self, key: u64, item: Node) {
        debug_assert!(
            self.items.iter().all(|(other, _)| *other != key),
            "two items have the key {key}"
        );
        self.items.push((key, item));
    }
}

impl fmt::Debug for AccessCx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessCx")
            .field("size", &self.size)
            .field("node", &self.node)
            .field("items", &self.items)
            .finish()
    }
}

/// Something assistive technology asks of a widget, or of an
/// [item](AccessCx::item) of it: one of the actions it said it has. See
/// [`Widget::access`](crate::Widget::access).
#[derive(Clone, Debug, PartialEq)]
pub struct AccessEvent {
    /// What to do.
    pub action: Action,
    /// What with, for actions that need it, such as the value to set.
    pub data: Option<ActionData>,
    /// The key of the item to do it to; `None` for the widget itself.
    pub item: Option<u64>,
}
