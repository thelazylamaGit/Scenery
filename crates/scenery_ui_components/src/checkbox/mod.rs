//! A checkbox with a look.

use scenery_ui::{
    AsNode, Element, EventCx, IntoBindable, IntoNode, NodeBuilder,
    NodeProps, ParentBuilder,
};
use scenery_ui_primitives::{self as primitives, Icon};

mod css {
    scenery_ui::include_css!("checkbox.css");
}

const TICK: Icon = Icon::new("M5 12.5l4.5 4.5L19 7.5").stroke(3.0);
const DASH: Icon = Icon::new("M6 12h12").stroke(3.0);

/// HTML's `<input type="checkbox">`, with the theme's look.
///
/// It behaves as [`scenery_ui_primitives::Checkbox`], which it is made of.
/// Its words go beside it, in a [`label`](scenery_ui::label()):
///
/// ```
/// use scenery_ui::{ParentBuilder, RwSignal, bind, label};
/// use scenery_ui_components::Checkbox;
///
/// let snapping = RwSignal::new(true);
/// let row = label()
///     .child(Checkbox::new(bind(snapping)))
///     .child("Snap to the beat");
/// # let _ = row;
/// ```
///
/// Another look is a class with rules for `:checked`,
/// `:indeterminate` and `::checkmark`.
#[derive(Debug)]
#[must_use]
pub struct Checkbox {
    checkbox: primitives::Checkbox,
}

impl Checkbox {
    /// A checkbox that is `checked` or not: a `bool` to start with, a
    /// closure that returns one, or a binding:
    /// `Checkbox::new(bind(snapping))`. See
    /// [the primitive's](primitives::Checkbox::new).
    pub fn new<M>(checked: impl IntoBindable<bool, M>) -> Self {
        let checkbox = primitives::Checkbox::new(checked);
        Self {
            checkbox: checkbox.class(css::checkbox).child([
                TICK.class(css::tick),
                DASH.class(css::dash),
            ]),
        }
    }

    /// This checkbox, showing that it is neither ticked nor not, for one
    /// that stands for several. See
    /// [the primitive's](primitives::Checkbox::indeterminate).
    pub fn indeterminate<M>(
        mut self,
        indeterminate: impl IntoBindable<bool, M>,
    ) -> Self {
        self.checkbox = self.checkbox.indeterminate(indeterminate);
        self
    }

    /// Calls `f` when a person ticks it or unticks it, with which. What a
    /// program sets isn't told. A binding has been set by then.
    pub fn on_change(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.checkbox = self.checkbox.on_change(f);
        self
    }
}

impl AsNode for Checkbox {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.checkbox.props_mut()
    }
}

impl IntoNode for Checkbox {
    fn into_element(self) -> Element {
        self.checkbox.into_element()
    }
}
