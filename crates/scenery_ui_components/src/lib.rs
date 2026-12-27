//! Styled controls for [`scenery_ui`], with a [`theme`].
//!
//! Everything about their look is CSS in a `@layer`, so an application's
//! own rules go over it however specific either is. To change it, from the
//! least to the most: a variable of the [`theme`], a class with a rule for
//! the control or [a part](scenery_ui::style::Part) of it, or the controls
//! without a look, in `scenery_ui_primitives`.

mod button;
mod checkbox;
mod popover;
mod radio;
mod select;
mod separator;
mod slider;
mod switch;
mod toggle;
mod zoom_indicator;

pub use button::{Button, ButtonSize, ButtonVariant};
pub use checkbox::Checkbox;
pub use popover::PopoverContent;
pub use radio::Radio;
pub use scenery_ui_primitives::{
    Icon, OptionContent, RadioGroup, SelectedContent, SliderBuilder,
    SliderSettings, SliderValue, Step, ThumbCollision, Tick,
};
pub use select::{Select, SelectOption};
pub use separator::Separator;
pub use slider::Slider;
pub use switch::Switch;
pub use toggle::{Toggle, ToggleVariant};
pub use zoom_indicator::ZoomIndicator;

/// The colours and sizes every control goes by, as variables under
/// [shadcn](https://ui.shadcn.com/docs/theming)'s names, and the look of
/// any node's [`tooltip`](scenery_ui::NodeBuilder::tooltip).
///
/// Add its sheet to the window. It is dark, whatever the user prefers. What
/// has the class [`light`](theme::light) is light, with all in it, and what
/// has the class [`system`](theme::system) is light when the user prefers
/// that:
///
/// ```
/// use scenery_ui::{NodeBuilder, RwSignal, Ui, div};
/// use scenery_ui_components::theme;
///
/// let mut ui = Ui::new();
/// let window = ui.add_window();
/// ui.add_stylesheet(&theme::STYLESHEET);
/// let light = RwSignal::new(true);
/// let app = div().class_if(move || light.get(), theme::light);
/// ui.mount(ui.content(window), app)?;
/// # Ok::<_, scenery_ui::TreeError>(())
/// ```
///
/// An application's own theme is a stylesheet that sets the variables that
/// differ, on `:root` or by a class.
///
/// | Variable | For |
/// | --- | --- |
/// | `--background`, `--foreground` | The window, and what is on it |
/// | `--card`, `--card-foreground` | A panel |
/// | `--popover`, `--popover-foreground` | What opens over the rest |
/// | `--primary`, `--primary-foreground` | What matters most, and what is on it |
/// | `--secondary`, `--secondary-foreground` | What matters less |
/// | `--muted`, `--muted-foreground` | What is in the background, and small print |
/// | `--accent`, `--accent-foreground` | What is pointed at or chosen |
/// | `--destructive`, `--destructive-foreground` | What can't be undone |
/// | `--warning` | Text to take note of |
/// | `--border`, `--input` | Edges, and those of a control |
/// | `--ring` | What has the keyboard's focus |
/// | `--radius` | How round corners are |
pub mod theme {
    scenery_ui::include_css!("theme.css");
}
