//! What does something when it is clicked.

use scenery_ui::style::Styled;
use scenery_ui::{
    Base, Child, Div, Element, IntoChildren, IntoNode, NodeBuilder,
    ParentBuilder, Role, div,
};

/// HTML's `button`, made with [`button`].
#[derive(Debug)]
#[must_use]
pub struct Button(Div);

/// A button that shows `content`: text, an icon, or both.
///
/// It can have the keyboard's focus, and Enter and Space click it as a press
/// does. Assistive technology calls it by the text in it: one that is only
/// an icon needs an [`aria_label`](NodeBuilder::aria_label).
///
/// ```
/// use scenery_ui::{NodeBuilder, RwSignal};
/// use scenery_ui_primitives::button;
///
/// let saved = RwSignal::new(false);
/// let save = button("Save")
///     .set_disabled(move || saved.get())
///     .on_click(move |_| saved.set(true));
/// # let _ = save;
/// ```
pub fn button<M>(content: impl IntoChildren<M>) -> Button {
    Button(div().role(Role::Button).focusable(true).child(content))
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
