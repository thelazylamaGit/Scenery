//! What controls that are on or off have in common.

use std::fmt;

use scenery_ui::ui_events::keyboard::{Key, KeyState, NamedKey};
use scenery_ui::{
    Bindable, Binding, Div, Element, EventCx, IntoNode, NodeBuilder,
    ParentBuilder, div,
};

type Listener = Box<dyn FnMut(&mut EventCx<'_>, bool)>;

/// A control that a click turns on or off.
pub(crate) struct OnOff {
    /// What its user set of its node.
    pub(crate) node: Div,
    on: Binding<bool>,
    on_change: Vec<Listener>,
}

impl OnOff {
    pub(crate) fn new(on: Bindable<bool>) -> Self {
        Self {
            node: div(),
            on: on.into_binding(),
            on_change: Vec::new(),
        }
    }

    pub(crate) fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.on_change.push(Box::new(f));
        self
    }

    /// The node `make` makes, given what says whether it is on, with what
    /// the user set over it.
    pub(crate) fn into_element(
        self,
        make: impl FnOnce(Binding<bool>) -> Div,
    ) -> Element {
        let Self {
            node,
            on,
            mut on_change,
        } = self;
        make(on.clone())
            .on_click(move |cx| {
                let to = !on.get();
                on.set(to);
                for f in &mut on_change {
                    f(cx, to);
                }
            })
            .merge(node)
            .into_element()
    }
}

impl fmt::Debug for OnOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnOff")
            .field("node", &self.node)
            .field("on", &self.on)
            .finish_non_exhaustive()
    }
}

/// `node`, which Space clicks but Enter doesn't, as with HTML's checkboxes and
/// radio buttons.
pub(crate) fn without_enter(node: Div) -> Div {
    node.focusable(true).on_key(|cx, event| {
        if event.state == KeyState::Down
            && event.key == Key::Named(NamedKey::Enter)
        {
            cx.prevent_default();
        }
    })
}
