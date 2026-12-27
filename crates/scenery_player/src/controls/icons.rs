//! The transport's shapes, filled.

use scenery_ui_components::Icon;

pub(super) const PLAY: Icon = Icon::new("M8 5.5 L19 12 L8 18.5 Z");
pub(super) const PAUSE: Icon =
    Icon::new("M6.5 5 H10 V19 H6.5 Z M14 5 H17.5 V19 H14 Z");
pub(super) const TO_START: Icon =
    Icon::new("M5 5 H7.5 V19 H5 Z M19 5.5 L9 12 L19 18.5 Z");
pub(super) const TO_END: Icon =
    Icon::new("M16.5 5 H19 V19 H16.5 Z M5 5.5 L15 12 L5 18.5 Z");
/// A chevron, then a bar.
pub(super) const FRAME_BACK: Icon = Icon::new(
    "M15.5 6 L9.5 12 L15.5 18 L17 16.5 L12.5 12 L17 7.5 Z M7 6 H9 V18 H7 Z",
);
pub(super) const FRAME_FORWARD: Icon = Icon::new(
    "M8.5 6 L14.5 12 L8.5 18 L7 16.5 L11.5 12 L7 7.5 Z M15 6 H17 V18 H15 Z",
);
pub(super) const MINUS: Icon = Icon::new("M5 12h14").stroke(2.0);
pub(super) const PLUS: Icon =
    Icon::new("M12 5v14M5 12h14").stroke(2.0);
