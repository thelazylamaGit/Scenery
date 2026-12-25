//! The controls: those of `scenery_ui_primitives`, with a class.

use scenery_ui::{IntoChildren, NodeBuilder};
use scenery_ui_primitives::{self as primitives, Button, Slider};

use crate::{
    IntoSliderValue, button as button_css, slider as slider_css,
};

/// A button that shows `content`: text, an icon, or both.
///
/// It behaves as the one without a look,
/// [`scenery_ui_primitives::button`]. The [classes](mod@crate::button) say
/// what it is for:
///
/// ```
/// use scenery_ui::NodeBuilder;
/// use scenery_ui_components::button;
///
/// let save = button("Save").on_click(|_| println!("Saved"));
/// let cancel = button("Cancel").class([button::ghost, button::small]);
/// # let _ = (save, cancel);
/// ```
pub fn button<M>(content: impl IntoChildren<M>) -> Button {
    primitives::button(content).class(button_css::button)
}

/// A slider that sets `value`: a number, or an array with a thumb for each
/// of its numbers.
///
/// It behaves as the one without a look,
/// [`scenery_ui_primitives::slider`], whose [methods](Slider) it has. It is
/// as wide as what it is in, or as tall if it goes up:
///
/// ```
/// use scenery_ui::{NodeBuilder, RwSignal, bind};
/// use scenery_ui_components::slider;
///
/// let trim = RwSignal::new([1.5, 8.0]);
/// let trim = slider(bind(trim))
///     .aria_label("Trim")
///     .thumb_aria_labels(["Start", "End"])
///     .max(10.0)
///     .step(0.1)
///     .step_between(0.5)
///     .thumb_label(|value| format!("{value:.1}s"));
/// # let _ = trim;
/// ```
///
/// Its thumbs hang over its ends by half their size, and what is written by
/// its ticks hangs below: leave room for them with a margin.
pub fn slider<M, S: IntoSliderValue<M>>(
    value: S,
) -> Slider<S::Value> {
    primitives::slider(value).class(slider_css::slider)
}
