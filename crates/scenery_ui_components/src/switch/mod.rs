//! A switch with a look.

use scenery_ui::{
    AsNode, Element, EventCx, IntoBindable, IntoNode, NodeBuilder,
    NodeProps,
};
use scenery_ui_primitives as primitives;

mod css {
    scenery_ui::include_css!("switch.css");
}

/// HTML's `<input type="checkbox" switch>`, with the theme's look.
///
/// It behaves as [`scenery_ui_primitives::Switch`], which it is made of.
/// Its words go beside it, in a [`label`](scenery_ui::label()):
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, bind, label};
/// use scenery_ui_components::Switch;
///
/// let muted = RwSignal::new(false);
/// let row = label().child("Mute").child(Switch::new(bind(muted)));
/// # let _ = row;
/// ```
///
/// Another look is a class with rules for `:checked`, `::slider-track` and
/// `::slider-thumb`.
#[derive(Debug)]
#[must_use]
pub struct Switch {
    switch: primitives::Switch,
}

impl Switch {
    /// A switch that is `on` or not: a `bool` to start with, a closure that
    /// returns one, or a binding: `Switch::new(bind(muted))`. See
    /// [the primitive's](primitives::Switch::new).
    pub fn new<M>(on: impl IntoBindable<bool, M>) -> Self {
        Self {
            switch: primitives::Switch::new(on).class(css::switch),
        }
    }

    /// Calls `f` when a person turns it on or off, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.switch = self.switch.on_change(f);
        self
    }
}

impl AsNode for Switch {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.switch.props_mut()
    }
}

impl IntoNode for Switch {
    fn into_element(self) -> Element {
        self.switch.into_element()
    }
}
