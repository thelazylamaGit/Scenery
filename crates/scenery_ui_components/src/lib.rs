//! Styled controls for [`scenery_ui`], with a [`theme`].
//!
//! Everything about their look is CSS in a `@layer`, so an application's
//! own rules go over it however specific either is. To change it, from the
//! least to the most: a variable of the [`theme`], a class with a rule for
//! the control or [a part](scenery_ui::style::Part) of it, or the controls
//! without a look, in `scenery_ui_primitives`.

mod controls;

pub use controls::{button, slider};
pub use scenery_ui_primitives::{
    Button, IntoSliderValue, Slider, SliderValue, Step, Tick,
};

/// The colours and sizes every control goes by, as variables under
/// [shadcn](https://ui.shadcn.com/docs/theming)'s names.
///
/// Add its sheet to the window. It is dark, and what has the class
/// [`light`](theme::light) is light, with all in it:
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
/// | `--border`, `--input` | Edges, and those of a control |
/// | `--ring` | What has the keyboard's focus |
/// | `--radius` | How round corners are |
pub mod theme {
    scenery_ui::include_css!("theme.css");
}

/// Classes for a [`button()`]: what it is for, and how large it is. Without
/// one it is for what matters most.
///
/// Each sets the variables the button goes by, so states follow, and a
/// class of an application's own can do the same: `--button` and
/// `--button-hover` for its colour, `--button-foreground` for what is in
/// it, `--button-border` for its edge.
///
/// | Class | For |
/// | --- | --- |
/// | `secondary` | What matters less |
/// | `outline` | The same, with an edge |
/// | `ghost` | A toolbar: nothing shows until it is pointed at |
/// | `destructive` | What can't be undone |
/// | `small`, `large` | Other sizes |
/// | `icon` | A square one, for an icon alone |
pub mod button {
    scenery_ui::include_css!("button.css");
}

/// The classes of a [`slider()`]: `slider`, which it has, and
/// `side_by_side`, for one whose thumbs can have the same value. They lie
/// next to each other then, rather than cover each other, and stay within
/// the track.
///
/// Its colours are its parts', so another look is rules for those:
///
/// ```css
/// .loud::slider-fill { background: var(--destructive); }
///
/// /* What a press would move, and what is being moved. */
/// .loud::slider-thumb:state(target) { background: white; }
/// .loud::slider-segment:state(dragging) { background: white; }
/// ```
///
/// Segments are drawn in their `color`, and thicken in it when used.
///
/// `--slider-thumb-width`, `--slider-thumb-height` and
/// `--slider-thumb-radius`, on the slider, are its thumbs' shape, and
/// `--slider-track` is how thick its track is. How far from the track it can be
/// pressed is its own `height`, or its `width` if it goes up.
pub mod slider {
    scenery_ui::include_css!("slider.css");
}
