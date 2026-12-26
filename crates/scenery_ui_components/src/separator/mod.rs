//! A line between two things.

use scenery_ui::{
    AsNode, Base, Div, Element, IntoNode, NodeBuilder, Orientation,
    ParentBuilder, div, hr,
};

mod css {
    scenery_ui::include_css!("separator.css");
}

/// HTML's `hr`, with the theme's look: a line between two things.
///
/// It goes across, or up and down between things side by side, and is as
/// long as the flex container it is in:
///
/// ```
/// use scenery_ui::Orientation;
/// use scenery_ui_components::Separator;
///
/// let across = Separator::new();
/// let down = Separator::new().orientation(Orientation::Vertical);
/// # let _ = (across, down);
/// ```
#[derive(Debug)]
#[must_use]
pub struct Separator {
    node: Div,
    orientation: Orientation,
}

impl Separator {
    /// A line across.
    pub fn new() -> Self {
        Self {
            node: div(),
            orientation: Orientation::Horizontal,
        }
    }

    /// This line, going `orientation`.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }
}

impl Default for Separator {
    fn default() -> Self {
        Self::new()
    }
}

impl AsNode for Separator {
    type Node = Base;

    fn node_mut(&mut self) -> &mut Base {
        self.node.node_mut()
    }
}

impl IntoNode for Separator {
    fn into_element(self) -> Element {
        let vertical = self.orientation == Orientation::Vertical;
        // Before the user's classes, which so go over them.
        hr().class(css::separator)
            .class(vertical.then_some(css::vertical))
            .aria_orientation(self.orientation)
            .merge(self.node)
            .into_element()
    }
}
