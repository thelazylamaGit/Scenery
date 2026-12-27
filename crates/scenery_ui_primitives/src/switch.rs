//! A switch.

use scenery_ui::style::Part;
use scenery_ui::{
    AsNode, Element, EventCx, IntoBindable, IntoNode, NodeBuilder,
    NodeProps, NodeRef, ParentBuilder, Role, div,
};

use crate::on_off::{OnOff, without_enter};

mod css {
    scenery_ui::include_css!("switch.css");
}

/// HTML's `<input type="checkbox" switch>`: something a person turns on or
/// off, which happens at once.
///
/// A stylesheet finds it as `:checked` while it is on. Its parts are those
/// of the draft of CSS's form controls: `::slider-track`, with
/// `::slider-fill` in it, which is as wide as it while it is on, and
/// `::slider-thumb`, at its end while it is on and else at its start.
///
/// A click changes it, and Space while it has focus. It has no text, so put
/// it in a [`label`](scenery_ui::label()), which a click on changes it too:
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, bind, label};
/// use scenery_ui_primitives::Switch;
///
/// let muted = RwSignal::new(false);
/// let row = label().child("Mute").child(Switch::new(bind(muted)));
/// # let _ = row;
/// ```
#[derive(Debug)]
#[must_use]
pub struct Switch {
    on_off: OnOff,
}

impl Switch {
    /// A switch that is `on` or not: a `bool` to start with, a closure that
    /// returns one, or a binding, by `bind` or `bind_with`. See
    /// [`IntoBindable`].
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

impl AsNode for Switch {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.on_off.node.props_mut()
    }
}

impl IntoNode for Switch {
    fn into_element(self) -> Element {
        self.on_off.into_element(|on| {
            let root = NodeRef::new();
            let part =
                |class, part| div().class(class).part_of(root, part);
            let fill = part(css::fill, Part::SliderFill);
            without_enter(div())
                .class(css::switch)
                .node_ref(root)
                .role(Role::Switch)
                .aria_checked(move || on.get())
                .child(
                    part(css::track, Part::SliderTrack).child(fill),
                )
                .child(part(css::thumb, Part::SliderThumb(1)))
        })
    }
}
