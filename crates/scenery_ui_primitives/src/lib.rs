//! Controls for `scenery_ui` with all their behaviour and no look: roles
//! and names for assistive technology, focus, keys and dragging.
//!
//! Each is made of parts, a type for each, put together with
//! [`child`](scenery_ui::ParentBuilder::child):
//!
//! ```
//! use scenery_ui::{NodeBuilder, ParentBuilder, RwSignal, bind};
//! use scenery_ui_primitives::{
//!     Slider, SliderBuilder, SliderThumb, SliderTrack,
//! };
//!
//! let speed = RwSignal::new(1.0);
//! let slider = Slider::new(bind(speed))
//!     .aria_label("Speed")
//!     .max(4.0)
//!     .step(0.25)
//!     .child(SliderTrack::new())
//!     .child(SliderThumb::new());
//! # let _ = slider;
//! ```
//!
//! For an application with a look of its own. `scenery_ui_components` has
//! the same controls styled, with a theme.
//!
//! They use nothing of `scenery_ui` that an application couldn't.

mod button;
mod checkbox;
mod icon;
mod on_off;
mod radio;
mod select;
mod slider;
mod switch;
mod toggle;

pub use button::Button;
pub use checkbox::Checkbox;
pub use icon::Icon;
pub use radio::{Radio, RadioGroup};
pub use select::{
    OptionContent, Select, SelectOption, SelectedContent,
};
pub use slider::{
    Slider, SliderBuilder, SliderSettings, SliderThumb, SliderTrack,
    SliderValue, Step, ThumbCollision, Tick,
};
pub use switch::Switch;
pub use toggle::Toggle;
