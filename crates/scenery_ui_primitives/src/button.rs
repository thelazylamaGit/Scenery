//! What does something when it is clicked.

use scenery_ui::{
    AsNode, Child, Div, Element, IntoNode, NodeBuilder, NodeProps,
    ParentBuilder, Tag, div,
};

/// HTML's `button`, showing what is put in it: text, an icon, or both.
///
/// It can have the keyboard's focus, and Enter and Space click it as a press
/// does. Assistive technology calls it by the text in it: one that is only
/// an icon needs an [`aria_label`](NodeBuilder::aria_label).
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal};
/// use scenery_ui_primitives::Button;
///
/// let saved = RwSignal::new(false);
/// let save = Button::new()
///     .set_disabled(move || saved.get())
///     .on_click(move |_| saved.set(true))
///     .child("Save");
/// # let _ = save;
/// ```
#[derive(Debug)]
#[must_use]
pub struct Button {
    node: Div,
}

impl Button {
    /// A button with nothing in it yet.
    pub fn new() -> Self {
        Self {
            node: div().tag(Tag::Button).focusable(true),
        }
    }
}

impl Default for Button {
    fn default() -> Self {
        Self::new()
    }
}

impl AsNode for Button {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl ParentBuilder for Button {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl IntoNode for Button {
    fn into_element(self) -> Element {
        self.node.into_element()
    }
}
