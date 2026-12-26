//! A box to tick.

use scenery_ui::style::Part;
use scenery_ui::{
    AsNode, Base, Child, Element, EventCx, IntoBindable, IntoNode,
    NodeBuilder, NodeRef, ParentBuilder, Role, div,
};

use crate::on_off::{OnOff, without_enter};

mod css {
    scenery_ui::include_css!("checkbox.css");
}

/// HTML's `<input type="checkbox">`: a box a person ticks, for one of
/// several things to choose, or a part of a form.
///
/// A stylesheet finds it as `:checked` while it is ticked, and what shows
/// in it only then as `::checkmark`. What is put in it goes in that: an
/// icon, or nothing if the stylesheet draws it.
///
/// A click ticks it, and Space while it has focus. It has no text, so put
/// it in a [`label`](scenery_ui::label()), which a click on ticks it too:
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, bind, label};
/// use scenery_ui_primitives::{Checkbox, Icon};
///
/// const TICK: Icon = Icon::new("M5 12l5 5L20 7").stroke(3.0);
///
/// let snapping = RwSignal::new(true);
/// let row = label()
///     .child(Checkbox::new(bind(snapping)).child(TICK))
///     .child("Snap to the beat");
/// # let _ = row;
/// ```
#[derive(Debug)]
#[must_use]
pub struct Checkbox(OnOff);

impl Checkbox {
    /// A checkbox that is `checked` or not: a `bool` to start with, a
    /// closure that returns one, or a binding, by `bind` or `bind_with`.
    /// See [`IntoBindable`].
    ///
    /// With a closure it is only ever as that says, so a click shows once
    /// [`on_change`](Self::on_change) has made it so.
    pub fn new<M>(checked: impl IntoBindable<bool, M>) -> Self {
        Self(OnOff::new(checked.into_bindable()))
    }

    /// Calls `f` when a person ticks it or unticks it, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        Self(self.0.on_change(f))
    }
}

impl AsNode for Checkbox {
    type Node = Base;

    fn node_mut(&mut self) -> &mut Base {
        self.0.node.node_mut()
    }
}

impl ParentBuilder for Checkbox {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.0.node.children_mut()
    }
}

impl IntoNode for Checkbox {
    fn into_element(mut self) -> Element {
        let root = NodeRef::new();
        let mark = div()
            .class(css::checkmark)
            .part_of(root, Part::Checkmark)
            .child(std::mem::take(self.children_mut()));
        self.0.into_element(|checked| {
            without_enter(div())
                .class(css::checkbox)
                .node_ref(root)
                .role(Role::CheckBox)
                .aria_checked(move || checked.get())
                .child(mark)
        })
    }
}
