//! A radio button with a look.

use scenery_ui::{AsNode, Element, IntoNode, NodeBuilder, NodeProps};
use scenery_ui_primitives as primitives;

mod css {
    scenery_ui::include_css!("radio.css");
}

/// One of the buttons of a [`RadioGroup`](crate::RadioGroup), with the
/// theme's look: HTML's `<input type="radio">`.
///
/// It behaves as [`scenery_ui_primitives::Radio`], which it is made of. Its
/// words go beside it, in a [`label`](scenery_ui::label()):
///
/// ```
/// use scenery_ui::{
///     NodeBuilder, ParentBuilder, RwSignal, bind, label,
/// };
/// use scenery_ui_components::{Radio, RadioGroup};
///
/// let speed = RwSignal::new(1);
/// let group = RadioGroup::new(bind(speed))
///     .aria_label("Speed")
///     .child(label().child(Radio::new(1)).child("Normal"))
///     .child(label().child(Radio::new(2)).child("Double"));
/// # let _ = group;
/// ```
///
/// Another look is a class with rules for `:checked` and `::checkmark`. For
/// a square one, `border-radius` is enough, as the dot's corners follow it.
#[derive(Debug)]
#[must_use]
pub struct Radio<T> {
    radio: primitives::Radio<T>,
}

impl<T: Clone + PartialEq + 'static> Radio<T> {
    /// A radio button that chooses `value`.
    pub fn new(value: T) -> Self {
        Self {
            radio: primitives::Radio::new(value).class(css::radio),
        }
    }
}

impl<T> AsNode for Radio<T> {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.radio.props_mut()
    }
}

impl<T: Clone + PartialEq + 'static> IntoNode for Radio<T> {
    fn into_element(self) -> Element {
        self.radio.into_element()
    }
}
