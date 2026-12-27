//! What assistive technology, such as a screen reader, is told of nodes,
//! and what it asks of widgets.

use std::fmt;
use std::sync::Arc;

use accesskit::{
    Action, ActionData, Node, Orientation, Role, Toggled,
};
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
    pub(crate) toggled: Option<Toggled>,
    pub(crate) selected: Option<bool>,
    /// Boxed, as few nodes have any.
    more: Option<Box<More>>,
}

/// What few nodes say of themselves.
#[derive(Clone, Debug, Default, PartialEq)]
struct More {
    related: Related,
    range: Range,
}

/// The number a node is for setting or showing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Range {
    pub(crate) now: Option<f64>,
    pub(crate) min: Option<f64>,
    pub(crate) max: Option<f64>,
    pub(crate) text: Option<Arc<str>>,
    pub(crate) orientation: Option<Orientation>,
}

/// One of the numbers in a [`Range`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RangePart {
    Now,
    Min,
    Max,
}

impl RangePart {
    /// `access`, saying that this is `number`.
    pub(crate) fn say(self, access: Access, number: f64) -> Access {
        match self {
            Self::Now => access.value_now(number),
            Self::Min => access.value_min(number),
            Self::Max => access.value_max(number),
        }
    }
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
    /// What it is the label of.
    pub(crate) labels: Option<NodeId>,
}

impl Related {
    pub(crate) fn nodes(self) -> impl Iterator<Item = NodeId> {
        [
            self.labelled_by,
            self.controls,
            self.popover,
            self.interest,
            self.labels,
        ]
        .into_iter()
        .flatten()
    }
}

impl Range {
    fn merge(self, over: Self) -> Self {
        Self {
            now: over.now.or(self.now),
            min: over.min.or(self.min),
            max: over.max.or(self.max),
            text: over.text.or(self.text),
            orientation: over.orientation.or(self.orientation),
        }
    }
}

impl Related {
    fn merge(self, over: Self) -> Self {
        let usual = PopoverTargetAction::default();
        Self {
            labelled_by: over.labelled_by.or(self.labelled_by),
            controls: over.controls.or(self.controls),
            popover: over.popover.or(self.popover),
            action: match over.action == usual {
                true => self.action,
                false => over.action,
            },
            interest: over.interest.or(self.interest),
            labels: over.labels.or(self.labels),
        }
    }
}

impl Access {
    /// This, with all that `over` says going over it.
    pub(crate) fn merge(self, over: Self) -> Self {
        Self {
            role: over.role.or(self.role),
            label: over.label.or(self.label),
            toggled: over.toggled.or(self.toggled),
            selected: over.selected.or(self.selected),
            more: match (self.more, over.more) {
                (Some(more), Some(over)) => Some(Box::new(More {
                    related: more.related.merge(over.related),
                    range: more.range.merge(over.range),
                })),
                (more, over) => over.or(more),
            },
        }
    }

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

    /// Whether it is ticked, or on; or if it is a button, pressed. A
    /// `bool`, or [`Toggled::Mixed`] for what stands for several of which
    /// only some are.
    pub fn toggled(mut self, toggled: impl Into<Toggled>) -> Self {
        self.toggled = Some(toggled.into());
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

    /// What shows while the pointer or the keyboard is on it.
    pub(crate) fn interest_for(self, node: Option<NodeId>) -> Self {
        self.relate(|related| related.interest = node)
    }

    /// The number it is set to, or shows: a slider's, say.
    pub fn value_now(self, now: f64) -> Self {
        self.change(|more| more.range.now = Some(now))
    }

    /// The least that number can be.
    pub fn value_min(self, min: f64) -> Self {
        self.change(|more| more.range.min = Some(min))
    }

    /// The most that number can be.
    pub fn value_max(self, max: f64) -> Self {
        self.change(|more| more.range.max = Some(max))
    }

    /// What is said for that number: "3 seconds", say.
    pub fn value_text(self, text: impl Into<Arc<str>>) -> Self {
        self.change(|more| more.range.text = Some(text.into()))
    }

    /// Which way it goes.
    pub fn orientation(self, orientation: Orientation) -> Self {
        self.change(|more| {
            more.range.orientation = Some(orientation);
        })
    }

    /// The other nodes it names.
    pub(crate) fn related(&self) -> Related {
        self.more
            .as_ref()
            .map_or_else(Related::default, |m| m.related)
    }

    /// The number it is for, if it said anything of one.
    pub(crate) fn range(&self) -> Option<&Range> {
        self.more.as_ref().map(|more| &more.range)
    }

    /// This, with `change` made to the nodes it names.
    pub(crate) fn relate(
        self,
        change: impl FnOnce(&mut Related),
    ) -> Self {
        self.change(|more| change(&mut more.related))
    }

    fn change(mut self, change: impl FnOnce(&mut More)) -> Self {
        let mut more = self.more.take().unwrap_or_default();
        change(&mut more);
        self.more = (*more != More::default()).then_some(more);
        self
    }

    /// Whether it is CSS's `:checked`: on, and of those that can be, or
    /// a chosen option.
    pub(crate) fn is_checked(&self) -> bool {
        if self.role == Some(Role::ListBoxOption) {
            return self.selected == Some(true);
        }
        let can_be = matches!(
            self.role,
            Some(Role::CheckBox | Role::RadioButton | Role::Switch)
        );
        can_be && self.toggled == Some(Toggled::True)
    }

    /// Whether it is CSS's `:indeterminate`: a checkbox neither on nor
    /// off.
    pub(crate) fn is_indeterminate(&self) -> bool {
        self.role == Some(Role::CheckBox)
            && self.toggled == Some(Toggled::Mixed)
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

/// Something assistive technology asks of a node, or of an
/// [item](AccessCx::item) of a widget: one of the actions it said it has.
/// See [`NodeBuilder::on_access`](crate::NodeBuilder::on_access) and
/// [`Widget::access`](crate::Widget::access).
#[derive(Clone, Debug, PartialEq)]
pub struct AccessEvent {
    /// What to do.
    pub action: Action,
    /// What with, for actions that need it, such as the value to set.
    pub data: Option<ActionData>,
    /// The key of the item to do it to; `None` for the node itself.
    pub item: Option<u64>,
}
