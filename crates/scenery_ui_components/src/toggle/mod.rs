//! A toggle with a look.

use scenery_ui::{
    AsNode, Child, Div, Element, EventCx, IntoBindable, IntoNode,
    NodeBuilder, NodeProps, ParentBuilder, div,
};
use scenery_ui_primitives as primitives;

use crate::{ButtonSize, ButtonVariant, button};

mod css {
    scenery_ui::include_css!("toggle.css");
}

/// How a [`Toggle`] looks while it is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ToggleVariant {
    /// Only its content shows until it is pointed at.
    #[default]
    Default,
    /// The same, with an edge.
    Outline,
}

/// A button that stays pressed, with the theme's look.
///
/// It behaves as [`scenery_ui_primitives::Toggle`], which it is made of,
/// and is as large as a [`Button`](crate::Button) of its size.
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind};
/// use scenery_ui_components::{ButtonSize, Toggle, ToggleVariant};
///
/// let looping = RwSignal::new(false);
/// let words = Toggle::new(bind(looping)).child("Loop");
/// let icon = Toggle::new(bind(looping))
///     .variant(ToggleVariant::Outline)
///     .size(ButtonSize::Icon)
///     .aria_label("Loop")
///     .child("∞");
/// # let _ = (words, icon);
/// ```
///
/// It goes by a button's variables, which a class can set for while it is
/// on:
///
/// ```css
/// .record:state(on) { --button: #b4232a; --button-foreground: white; }
/// ```
#[derive(Debug)]
#[must_use]
pub struct Toggle {
    toggle: primitives::Toggle,
    /// What its user set of its node.
    node: Div,
    variant: ToggleVariant,
    size: ButtonSize,
}

impl Toggle {
    /// A toggle with nothing in it yet, that is `on` or not: a `bool` to
    /// start with, a closure that returns one, or a binding:
    /// `Toggle::new(bind(looping))`. See
    /// [the primitive's](primitives::Toggle::new).
    pub fn new<M>(on: impl IntoBindable<bool, M>) -> Self {
        Self {
            toggle: primitives::Toggle::new(on),
            node: div(),
            variant: ToggleVariant::default(),
            size: ButtonSize::default(),
        }
    }

    /// Calls `f` when a person turns it on or off, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.toggle = self.toggle.on_change(f);
        self
    }

    /// This toggle, looking as `variant` while it is off.
    pub fn variant(mut self, variant: ToggleVariant) -> Self {
        self.variant = variant;
        self
    }

    /// This toggle, as large as `size`.
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

impl AsNode for Toggle {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.node.props_mut()
    }
}

impl ParentBuilder for Toggle {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.node.children_mut()
    }
}

impl IntoNode for Toggle {
    fn into_element(self) -> Element {
        let variant = match self.variant {
            ToggleVariant::Default => ButtonVariant::Ghost,
            ToggleVariant::Outline => ButtonVariant::Outline,
        };
        // Before the user's classes, which so go over them.
        self.toggle
            .class(button::looks(variant, self.size))
            .class(css::toggle)
            .merge(self.node)
            .into_element()
    }
}
