//! The gallery's nodes and state, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::{Styled, var};
use scenery_ui::{
    Div, IntoNode, NodeBuilder, ParentBuilder, Role, RwSignal, div,
    text,
};
use scenery_ui_components::theme;

mod css {
    scenery_ui::include_css!("components.css");
}

/// The theme everything is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
    /// This example's own, in `components.css`.
    Violet,
}

/// The whole window.
pub fn components_app() -> impl IntoNode {
    let chosen = RwSignal::new(Theme::Dark);
    div()
        .class(css::app)
        .class_if(move || chosen.get() == Theme::Light, theme::light)
        .class_if(move || chosen.get() == Theme::Violet, css::violet)
        .child(
            div()
                .class(css::bar)
                .child(
                    text("Components")
                        .class(css::title)
                        .role(Role::Heading),
                )
                .child(themes(chosen)),
        )
        .child(palette())
}

/// Chooses the theme.
fn themes(chosen: RwSignal<Theme>) -> Div {
    let choices = [
        ("Dark", Theme::Dark),
        ("Light", Theme::Light),
        ("Violet", Theme::Violet),
    ];
    div()
        .class(css::themes)
        .role(Role::RadioGroup)
        .aria_label("Theme")
        .children(choices.map(|(name, theme)| {
            let is_chosen = move || chosen.get() == theme;
            div()
                .class(css::choice)
                .class_if(is_chosen, css::chosen)
                .role(Role::RadioButton)
                .aria_checked(is_chosen)
                .focusable(true)
                .on_click(move |_| chosen.set(theme))
                .child(name)
        }))
}

/// The theme's colours, each with what goes on it.
fn palette() -> Div {
    let colors = [
        ("background", "foreground"),
        ("card", "card-foreground"),
        ("popover", "popover-foreground"),
        ("primary", "primary-foreground"),
        ("secondary", "secondary-foreground"),
        ("muted", "muted-foreground"),
        ("accent", "accent-foreground"),
        ("destructive", "destructive-foreground"),
    ];
    div()
        .class(css::section)
        .child(text("Theme").class(css::heading).role(Role::Heading))
        .children(colors.map(|(color, on_it)| {
            text(color)
                .class(css::swatch)
                .background(var(color))
                .color(var(on_it))
        }))
}
