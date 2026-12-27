//! A popover with a look.

use scenery_ui::{
    AsNode, Child, Div, Element, EventCx, IntoBindable, IntoNode,
    NodeBuilder, NodeProps, ParentBuilder, Popover, div,
};

mod css {
    scenery_ui::include_css!("popover.css");
}

/// A panel that opens over the rest of the window, beside what opened it,
/// with the theme's look: an HTML element with `popover`.
///
/// It is a [`Popover::Auto`]: a press elsewhere, Escape and another one
/// opening close it. Any button opens it that has it for its
/// [`popover_target`](NodeBuilder::popover_target):
///
/// ```
/// use scenery_ui::{
///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, RwSignal, bind,
///     div,
/// };
/// use scenery_ui_components::{Button, PopoverContent, Slider};
///
/// fn volume() -> impl IntoNode {
///     let (level, panel) = (RwSignal::new(80.0), NodeRef::new());
///     div()
///         .child(Button::new("Volume").popover_target(panel))
///         .child(
///             PopoverContent::new()
///                 .node_ref(panel)
///                 .aria_label("Volume")
///                 .child(Slider::new(bind(level)).aria_label("Level")),
///         )
/// }
/// ```
///
/// It goes under the middle of what opened it, or over that where there is
/// no room below. A class of the application's own puts it elsewhere, and
/// lays out what is in it:
///
/// ```css
/// .volume { position-area: top span-left; width: 220px; }
/// ```
///
/// Only its `display` is to be set for `:popover-open` alone, as it would
/// show while closed, or change as it fades out.
#[derive(Debug)]
#[must_use]
pub struct PopoverContent {
    node: Div,
}

impl PopoverContent {
    /// A panel with nothing in it yet.
    pub fn new() -> Self {
        Self { node: div() }
    }

    /// This panel, open or not: a `bool` to start with, a closure that
    /// returns one, or a binding, which is also set when it closes by
    /// itself. See [`Div::open`].
    pub fn open<M>(
        mut self,
        open: impl IntoBindable<bool, M>,
    ) -> Self {
        self.node = self.node.open(open);
        self
    }

    /// Calls `f` when this panel has opened or closed, by whatever did it,
    /// with whether it is open now.
    pub fn on_toggle(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.node = self.node.on_toggle(f);
        self
    }
}

impl Default for PopoverContent {
    fn default() -> Self {
        Self::new()
    }
}

impl AsNode for PopoverContent {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl ParentBuilder for PopoverContent {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl IntoNode for PopoverContent {
    fn into_element(self) -> Element {
        // Before the user's classes, which so go over it.
        div()
            .popover(Popover::Auto)
            .class(css::popover)
            .merge(self.node)
            .into_element()
    }
}
