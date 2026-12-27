//! A button that stays pressed.

use scenery_ui::{
    AsNode, Child, Element, EventCx, IntoBindable, IntoNode,
    NodeBuilder, NodeProps, ParentBuilder, Tag, div,
};

use crate::on_off::OnOff;

/// A button that stays pressed until it is clicked again: Bits UI's
/// `Toggle`, HTML's `button` with `aria-pressed`. For a mode, such as bold
/// letters or a loop.
///
/// A stylesheet finds it as `:state(on)` while it is pressed. It has focus
/// and keys as a [`Button`](crate::Button) does, and is called by the text
/// in it: one that is only an icon needs an
/// [`aria_label`](NodeBuilder::aria_label). Either is to stay the same
/// whether it is on or not, as that is told too.
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, bind};
/// use scenery_ui_primitives::Toggle;
///
/// let looping = RwSignal::new(false);
/// let toggle = Toggle::new(bind(looping)).child("Loop");
/// # let _ = toggle;
/// ```
#[derive(Debug)]
#[must_use]
pub struct Toggle {
    on_off: OnOff,
}

impl Toggle {
    /// A toggle with nothing in it yet, that is `on` or not: a `bool` to
    /// start with, a closure that returns one, or a binding, by `bind` or
    /// `bind_with`. See [`IntoBindable`].
    ///
    /// With a closure it is only ever as that says, so a click shows once
    /// [`on_change`](Self::on_change) has made it so.
    pub fn new<M>(on: impl IntoBindable<bool, M>) -> Self {
        Self {
            on_off: OnOff::new(on.into_bindable()),
        }
    }

    /// Calls `f` when a person turns it on or off, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.on_off = self.on_off.on_change(f);
        self
    }
}

impl AsNode for Toggle {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.on_off.node.props_mut()
    }
}

impl ParentBuilder for Toggle {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.on_off.node.children_mut()
    }
}

impl IntoNode for Toggle {
    fn into_element(self) -> Element {
        self.on_off.into_element(|on| {
            let shown = on.clone();
            div()
                .tag(Tag::Button)
                .focusable(true)
                .aria_pressed(move || on.get())
                .state("on", move || shown.get())
        })
    }
}
