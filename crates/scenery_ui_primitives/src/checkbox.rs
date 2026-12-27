//! A box to tick.

use scenery_ui::style::Part;
use scenery_ui::{
    AsNode, Binding, Child, Element, EventCx, IntoBindable, IntoNode,
    NodeBuilder, NodeProps, NodeRef, ParentBuilder, Role, Toggled,
    div,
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
pub struct Checkbox {
    on_off: OnOff,
    indeterminate: Option<Binding<bool>>,
}

impl Checkbox {
    /// A checkbox that is `checked` or not: a `bool` to start with, a
    /// closure that returns one, or a binding, by `bind` or `bind_with`.
    /// See [`IntoBindable`].
    ///
    /// With a closure it is only ever as that says, so a click shows once
    /// [`on_change`](Self::on_change) has made it so.
    pub fn new<M>(checked: impl IntoBindable<bool, M>) -> Self {
        Self {
            on_off: OnOff::new(checked.into_bindable()),
            indeterminate: None,
        }
    }

    /// This checkbox, showing that it is neither ticked nor not, or
    /// not showing that: HTML's `indeterminate`. For one that stands for
    /// several, of which some are ticked. Takes what [`new`](Self::new)
    /// does.
    ///
    /// A stylesheet then finds it as `:indeterminate`, and not as
    /// `:checked`. It shows `::checkmark` too. Whether it is `checked` is
    /// apart from this, and is what a click turns round, as in HTML. That
    /// also sets a binding given here to `false`.
    ///
    /// ```
    /// use scenery_ui::{RwSignal, bind_with};
    /// use scenery_ui_primitives::Checkbox;
    ///
    /// let (bold, italic) = (RwSignal::new(true), RwSignal::new(false));
    /// let all = bind_with(
    ///     move || bold.get() && italic.get(),
    ///     move |on| {
    ///         bold.set(on);
    ///         italic.set(on);
    ///     },
    /// );
    /// let checkbox = Checkbox::new(all)
    ///     .indeterminate(move || bold.get() != italic.get());
    /// # let _ = checkbox;
    /// ```
    pub fn indeterminate<M>(
        mut self,
        indeterminate: impl IntoBindable<bool, M>,
    ) -> Self {
        self.indeterminate =
            Some(indeterminate.into_bindable().into_binding());
        self
    }

    /// Calls `f` when a person ticks it or unticks it, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.on_off = self.on_off.on_change(f);
        self
    }
}

impl AsNode for Checkbox {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.on_off.node.props_mut()
    }
}

impl ParentBuilder for Checkbox {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.on_off.node.children_mut()
    }
}

impl IntoNode for Checkbox {
    fn into_element(mut self) -> Element {
        let root = NodeRef::new();
        let mark = div()
            .class(css::checkmark)
            .part_of(root, Part::Checkmark)
            .child(std::mem::take(self.children_mut()));
        let mixed = self.indeterminate;
        self.on_off.into_element(|checked| {
            let node = without_enter(div())
                .class(css::checkbox)
                .node_ref(root)
                .role(Role::CheckBox)
                .child(mark);
            let Some(mixed) = mixed else {
                return node.aria_checked(move || checked.get());
            };
            let shown = mixed.clone();
            node.aria_checked(move || match shown.get() {
                true => Toggled::Mixed,
                false => checked.get().into(),
            })
            .on_click(move |_| mixed.set(false))
        })
    }
}
