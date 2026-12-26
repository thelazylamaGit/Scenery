//! The gallery's nodes and state, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::{Styled, var};
use scenery_ui::{
    Div, EventCx, IntoNode, NodeBuilder, Orientation, ParentBuilder,
    Role, RwSignal, bind, div, text,
};
use scenery_ui_components::{Step, button, slider, theme};
use scenery_ui_primitives as primitives;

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
        .child(buttons())
        .child(sliders())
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
        .child(choices.map(|(name, theme)| {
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
    section("Theme").child(colors.map(|(color, on_it)| {
        text(color)
            .class(css::swatch)
            .background(var(color))
            .color(var(on_it))
    }))
}

/// A part of the gallery, called `name`.
fn section(name: &'static str) -> Div {
    div()
        .class(css::section)
        .child(text(name).class(css::heading).role(Role::Heading))
}

/// A control, or a few alike, over what `about` them is shown.
fn case(about: &'static str) -> Div {
    div().class(css::case).child(text(about).class(css::about))
}

fn row() -> Div {
    div().class(css::row)
}

fn buttons() -> Div {
    let clicks = RwSignal::new(0);
    let click = move |_: &mut EventCx<'_>| clicks.update(|n| *n += 1);
    let looks = row()
        .child(button("Primary").on_click(click))
        .child(
            button("Secondary")
                .class(button::secondary)
                .on_click(click),
        )
        .child(
            button("Outline").class(button::outline).on_click(click),
        )
        .child(button("Ghost").class(button::ghost).on_click(click))
        .child(
            button("Destructive")
                .class(button::destructive)
                .on_click(click),
        );
    let sizes = row()
        .child(button("Small").class(button::small))
        .child(button("Usual"))
        .child(button("Large").class(button::large))
        .child(
            button("+")
                .class([button::icon, button::outline])
                .aria_label("Add"),
        );
    let disabled =
        row().child(button("Primary").set_disabled(true)).child(
            button("Outline")
                .class(button::outline)
                .set_disabled(true),
        );
    section("Button")
        .child(
            case("What it is for")
                .child(looks)
                .child(move || format!("Clicked {}", clicks.get())),
        )
        .child(case("Sizes").child(sizes))
        .child(case("Disabled").child(disabled))
        .child(
            case("A class of the application's own")
                .child(button("Record").class(css::record)),
        )
        .child(
            case("The primitive, with no look but this example's")
                .child(primitives::button("Plain").class(css::plain)),
        )
}

fn sliders() -> Div {
    section("Slider")
        .child(volume())
        .child(trim())
        .child(speed())
        .child(three())
        .child(beside())
        .child(case("Disabled").child(
            slider(30.0).aria_label("Disabled").set_disabled(true),
        ))
        .child(own_look())
        .child(levels())
}

/// One thumb, and what is told of a drag.
fn volume() -> Div {
    let volume = RwSignal::new(60.0);
    let kept = RwSignal::new(60.0);
    case("One thumb, in steps of 5")
        .child(
            slider(bind(volume))
                .aria_label("Volume")
                .step(5.0)
                .on_commit(move |_, value| kept.set(value)),
        )
        .child(move || {
            format!("Now {}, let go at {}", volume.get(), kept.get())
        })
}

/// Two thumbs that stay apart, with ticks and labels.
fn trim() -> Div {
    let trim = RwSignal::new([2.0, 7.5]);
    case("Two, at least 1 apart, with labels and ticks").child(
        slider(bind(trim))
            .class(css::ticked)
            .aria_label("Trim")
            .thumb_aria_labels(["Start", "End"])
            .max(10.0)
            .step(0.1)
            .step_between(1.0)
            .thumb_label(|value| format!("{value:.1}s"))
            .ticks([(0.0, "0s"), (5.0, "5s"), (10.0, "10s")]),
    )
}

/// Only the values in a list.
fn speed() -> Div {
    let speed = RwSignal::new(1.0);
    let stops = [0.25, 0.5, 1.0, 1.5, 2.0];
    case("Stops").child(
        slider(bind(speed))
            .class(css::ticked)
            .aria_label("Speed")
            .step(stops)
            .thumb_label(|value| format!("{value}×"))
            .ticks(stops.map(|stop| (stop, stop.to_string()))),
    )
}

/// A look for each segment.
fn three() -> Div {
    let shares = RwSignal::new([20.0, 45.0, 80.0]);
    case("Three, a colour for each segment").child(
        slider(bind(shares))
            .class([slider::side_by_side, css::thin, css::shares])
            .aria_label("Shares")
            .step(Step::Any),
    )
}

/// Thumbs that can meet, and be moved as one by what is between them.
fn beside() -> Div {
    let round = RwSignal::new([25.0, 60.0]);
    let thin = RwSignal::new([50.0, 50.0]);
    case("Side by side: drag between them for both")
        .child(
            slider(bind(round))
                .class(slider::side_by_side)
                .aria_label("Round"),
        )
        .child(
            slider(bind(thin))
                .class([slider::side_by_side, css::thin])
                .aria_label("Thin"),
        )
}

/// The primitive, styled by its parts.
fn own_look() -> Div {
    let value = RwSignal::new(40.0);
    case("The primitive, with no look but this example's").child(
        primitives::slider(bind(value))
            .class(css::bare)
            .aria_label("Bare"),
    )
}

/// Going up.
fn levels() -> Div {
    let level = |name, start| {
        let level = RwSignal::new(start);
        slider(bind(level))
            .aria_label(name)
            .orientation(Orientation::Vertical)
            .thumb_label(|value| value.to_string())
    };
    let range = RwSignal::new([25.0, 75.0]);
    case("Up and down").child(
        div()
            .class([css::row, css::levels])
            .child(level("Low", 30.0))
            .child(level("Middle", 55.0))
            .child(level("High", 80.0))
            .child(
                slider(bind(range))
                    .class(slider::side_by_side)
                    .aria_label("Range")
                    .orientation(Orientation::Vertical)
                    .ticks([0.0, 25.0, 50.0, 75.0, 100.0]),
            ),
    )
}
