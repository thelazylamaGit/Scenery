//! Controls for `scenery_ui` with all their behaviour and no look: roles
//! and names for assistive technology, focus, keys and dragging.
//!
//! For an application with a look of its own. `scenery_ui_components` has
//! the same controls styled, with a theme.
//!
//! They use nothing of `scenery_ui` that an application couldn't.

mod button;
mod slider;

pub use button::{Button, button};
pub use slider::{
    IntoSliderValue, Slider, SliderValue, Step, Tick, slider,
};
