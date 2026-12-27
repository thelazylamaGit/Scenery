//! The macros that include stylesheets. They pass on to
//! `scenery_ui_macros`, adding where `scenery_ui` is, which only a macro
//! written here knows.

/// Includes a CSS file's classes as constants, compiled into the program.
///
/// The path is relative to the file this is written in. Put it in a
/// module of its own, which gets a [`Class`](crate::style::Class)
/// constant for each class, `.play-button`'s being `play_button`, and the
/// [`Stylesheet`](crate::style::Stylesheet) itself as `STYLESHEET`:
///
/// ```ignore
/// mod css {
///     scenery_ui::include_css!("controls.css");
/// }
///
/// div().class(css::play_button)
/// ```
///
/// Names keep the case they have in CSS. A class that is a Rust keyword,
/// such as `.type`, is `css::r#type`, and `.self`, `.super`, `.crate`
/// and `.Self` get an underscore after them, as Rust has no raw form of
/// those.
///
/// [`css!`](crate::css) does the same for CSS written in the Rust file.
///
/// # What it takes
///
/// - **Properties:** those [`Styled`](crate::style::Styled) has, the
///   shorthands for them (`padding`, `border`, `flex`, `transition` and
///   the like), and custom properties, whose value is a colour, a length,
///   a number, a time, an easing or another's `var(..)`. In `transition`,
///   variables are taken as the duration, the easing, then the delay.
/// - **Selectors:** classes, `:hover`, `:active`, `:focus-visible`,
///   `:disabled`, `:first-child`, `:last-child`, what is around a node
///   (`.row:hover .delete`, `.bar > .button`), and `:root` for the
///   sheets [added](crate::Ui::add_stylesheet) to a `Ui`. `:is(..)` and
///   `:not(..)` list what one node may be, or mustn't:
///   `.button:hover:not(:disabled, .busy)`. `:state(name)` is a state a
///   component [has of its own](crate::NodeBuilder::state).
/// - **Parts of a component,** by a class of its root:
///   `.volume::slider-thumb`, `.ink::part(area)`, and their states after
///   them. `::slider-track`, `::slider-fill`,
///   `::slider-fill-over`, `::slider-thumb`, `::slider-segment`, `::slider-tick` and `::slider-tick-label` are a
///   slider's; `::slider-thumb(2)` and `::slider-segment(1)` are one of
///   several, from 1. `::checkmark` is a checkbox's, and a switch has
///   the slider's track, fill and thumb. `::part(name)` is one a component
///   [names itself](crate::NodeBuilder::part_of).
/// - **Scrollbar parts** on a class or root: `::scrollbar` (size and
///   visibility), `::scrollbar-thumb` (size and outer margin),
///   `::scrollbar-track` and `::scrollbar-button` (display and color).
///   All take a background, border radius, opacity and transitions, and
///   `:hover`, `:active`, `:scrolling`, `:vertical` and `:horizontal`.
///   `::scrollbar:hover::scrollbar-thumb` is a part by the state of its
///   bar. A vertical bar takes its size from `width`, a horizontal one
///   from `height`; a thumb's percentage is of its bar.
/// - **`@media`** with `min-width` and `max-width`, of the window, and
///   `prefers-reduced-motion`, which the host
///   [tells](crate::Ui::set_reduced_motion).
/// - **`@layer`**, named or not, one in another, and `@layer base, look;`
///   to give their order. Each belongs to its sheet.
/// - **`@starting-style`**, around rules or in one: what a node's
///   transitions start from when it appears, new or no longer
///   `display: none`. To fade out as well, list `display` in its
///   `transition` with `allow-discrete`, which keeps it there until then.
///
/// As in CSS, a rule in no `@layer` wins over all that are in one, then
/// the more specific selector does, then the later rule, and what is set
/// on a node in Rust beats every rule. Between sheets, that of the class
/// a node was given later wins; for rules in layers, before anything else
/// is compared.
///
/// # Errors
///
/// Anything else doesn't compile, with an error naming its line. Neither
/// do two classes whose constants would have one name.
#[macro_export]
macro_rules! include_css {
    ($path:literal $(,)?) => {
        $crate::__private::include_css!($crate::__private, $path);
    };
}

/// Makes constants of the classes in a string of CSS, as
/// [`include_css!`](crate::include_css) does of a file's.
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder, Ui, div};
///
/// mod css {
///     scenery_ui::css!(
///         r"
///         .button {
///             padding: 2px 8px;
///             background: #16181d;
///         }
///         .button:hover {
///             background: #272b34;
///         }
///         "
///     );
/// }
///
/// let mut ui = Ui::new();
/// let window = ui.add_window();
/// let button = div().class(css::button).child("Play");
/// ui.mount(ui.content(window), button)?;
/// # Ok::<_, scenery_ui::TreeError>(())
/// ```
#[macro_export]
macro_rules! css {
    ($css:literal $(,)?) => {
        $crate::__private::css!($crate::__private, $css);
    };
}
