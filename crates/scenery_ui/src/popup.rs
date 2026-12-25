//! What opens over the rest of a window: popovers and dialogs, as HTML
//! has them.

/// What kind of popover a node is: what closes it, and what it closes.
/// HTML's `popover` attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Popover {
    /// One at a time: it closes when another opens that isn't in it, on a
    /// press outside it, and on Escape. For menus and pickers.
    Auto,
    /// Only what opens and closes popovers closes it. For what stays, such
    /// as a toast or a panel.
    Manual,
    /// As [`Auto`](Self::Auto), but it closes only other hints, so a menu
    /// stays open under one. For tooltips.
    Hint,
}

/// What a click on a node with a
/// [`popover_target`](crate::NodeBuilder::popover_target) does. HTML's
/// `popovertargetaction` attribute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PopoverTargetAction {
    /// Opens it, or closes it if it is open.
    #[default]
    Toggle,
    /// Opens it. If it is open because of
    /// [interest](crate::NodeBuilder::interest_for), it now stays open.
    Show,
    /// Closes it.
    Hide,
}

/// What closes a dialog besides the program. HTML's `closedby` attribute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClosedBy {
    /// Escape, and a press outside it.
    Any,
    /// Escape.
    #[default]
    CloseRequest,
    /// Nothing.
    None,
}

/// How a node opens over the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Popover(Popover),
    Dialog(ClosedBy),
}

impl Kind {
    /// Whether a press elsewhere or another popover closes it.
    pub(crate) const fn is_light(self) -> bool {
        matches!(self, Self::Popover(Popover::Auto | Popover::Hint))
    }
}

/// What a description says of a node that opens over the others.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Popup {
    pub(crate) kind: Kind,
    /// Whether it opens at once.
    pub(crate) open: bool,
}
