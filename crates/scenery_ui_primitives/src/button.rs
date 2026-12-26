//! What does something when it is clicked.

use scenery_ui::style::Styled;
use scenery_ui::{
    Base, Child, Div, Element, IntoNode, NodeBuilder, ParentBuilder,
    Role, div,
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
pub struct Button(Div);

impl Button {
    /// A button with nothing in it yet.
    pub fn new() -> Self {
        Self(div().role(Role::Button).focusable(true))
    }
}

impl Default for Button {
    fn default() -> Self {
        Self::new()
    }
}

impl Styled for Button {
    type Base = Base;

    fn base_mut(&mut self) -> &mut Base {
        self.0.base_mut()
    }
}

impl ParentBuilder for Button {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.0.children_mut()
    }
}

impl IntoNode for Button {
    fn into_element(self) -> Element {
        self.0.into_element()
    }
}
