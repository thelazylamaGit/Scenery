//! What moves focus among several controls that are one stop for Tab.

use accesskit::Role;

/// A set of controls that the arrow keys go through, for
/// [`NodeBuilder::focusgroup`](crate::NodeBuilder::focusgroup): one of the
/// kinds HTML's proposed `focusgroup` has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Focusgroup {
    /// Controls side by side. Left and Right go through them and stop at
    /// the ends, which Home and End go to.
    Toolbar,
    /// Radio buttons. Any arrow goes through them, and round at the ends,
    /// and clicks the one it comes to, as HTML's do. Tab goes to the one
    /// that is [checked](crate::NodeBuilder::aria_checked), if one is.
    Radiogroup,
    /// Options in a list. Up and Down go through them and stop at the ends,
    /// which Home and End go to, and typing goes to the next that starts
    /// with what is typed. None is chosen by that. Tab goes to the one that
    /// is [selected](crate::NodeBuilder::aria_selected), if one is, and so
    /// does focus when a popover that is such a group opens.
    Listbox,
}

impl Focusgroup {
    /// What it is to assistive technology.
    pub(crate) const fn role(self) -> Role {
        match self {
            Self::Toolbar => Role::Toolbar,
            Self::Radiogroup => Role::RadioGroup,
            Self::Listbox => Role::ListBox,
        }
    }
}
