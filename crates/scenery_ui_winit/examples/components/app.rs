//! The gallery's nodes and state, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::{Styled, var};
use scenery_ui::{
    Div, EventCx, Focusgroup, IntoNode, NodeBuilder, Orientation,
    ParentBuilder, Role, RwSignal, bind, bind_with, div, h1, h2,
    label, text,
};
use scenery_ui_components::{
    Button, ButtonSize, ButtonVariant, Checkbox, Icon, Radio,
    RadioGroup, Separator, Slider, SliderBuilder, Step, Switch,
    ThumbCollision, Toggle, ToggleVariant, ZoomIndicator, theme,
};
use scenery_ui_primitives::{
    self as primitives, SliderThumb, SliderTrack,
};

pub mod css {
    scenery_ui::include_css!("components.css");
}

const PLUS: Icon = Icon::new("M12 5v14M5 12h14").stroke(2.0);
const LOOP: Icon = Icon::new(
    "M17 2l4 4-4 4M3 11v-1a4 4 0 0 1 4-4h14M7 22l-4-4 4-4M21 13v1a4 4 0 0 1-4 4H3",
)
.stroke(2.0);

const PLAY: Icon = Icon::new("M7 4l13 8-13 8z");
const STOP: Icon = Icon::new("M6 6h12v12H6z");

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
                .child(h1().child("Components"))
                .child(themes(chosen)),
        )
        .child(palette())
        .child(buttons())
        .child(on_or_off())
        .child(separators())
        .child(sliders())
        .child(tooltips())
        .child(ZoomIndicator::new())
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
        .focusgroup(Focusgroup::Radiogroup)
        .aria_label("Theme")
        .child(choices.map(|(name, theme)| {
            let is_chosen = move || chosen.get() == theme;
            div()
                .class(css::choice)
                .class_if(is_chosen, css::chosen)
                .role(Role::RadioButton)
                .aria_checked(is_chosen)
                .focusable(true)
                .on_click(move |cx| {
                    chosen.set(theme);
                    cx.skip_transitions();
                })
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
    div().class(css::section).child(h2().child(name))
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
    let look = |name, variant| {
        Button::new(name).variant(variant).on_click(click)
    };
    let looks = row()
        .child(look("Primary", ButtonVariant::Primary))
        .child(look("Secondary", ButtonVariant::Secondary))
        .child(look("Outline", ButtonVariant::Outline))
        .child(look("Ghost", ButtonVariant::Ghost))
        .child(look("Destructive", ButtonVariant::Destructive));
    let sizes = [
        ("Small", ButtonSize::Small),
        ("Default", ButtonSize::Default),
        ("Large", ButtonSize::Large),
    ];
    let sizes = row().child(
        sizes.map(|(name, size)| Button::new(name).size(size)),
    );
    let icons = [
        ("Add a small one", ButtonSize::IconSmall),
        ("Add", ButtonSize::Icon),
        ("Add a large one", ButtonSize::IconLarge),
    ];
    let icons = row().child(icons.map(|(name, size)| {
        Button::new(PLUS)
            .variant(ButtonVariant::Outline)
            .size(size)
            .aria_label(name)
    }));
    let disabled = row()
        .child(Button::new("Primary").set_disabled(true))
        .child(
            Button::new("Outline")
                .variant(ButtonVariant::Outline)
                .set_disabled(true),
        );
    section("Button")
        .child(
            case("What it is for")
                .child(looks)
                .child(move || format!("Clicked {}", clicks.get())),
        )
        .child(case("Sizes").child(sizes).child(icons))
        .child(case("Disabled").child(disabled))
        .child(
            case("A class of the application's own")
                .child(Button::new("Record").class(css::record)),
        )
        .child(
            case("The primitive, with no look but this example's")
                .child(
                    primitives::Button::new()
                        .class(css::plain)
                        .child("Plain"),
                ),
        )
}

/// What stays as it is clicked to be.
fn on_or_off() -> Div {
    let looping = RwSignal::new(true);
    let toggle = |variant, size| {
        Toggle::new(bind(looping)).variant(variant).size(size)
    };
    let toggles = row()
        .child(
            toggle(ToggleVariant::Default, ButtonSize::Default)
                .child("Loop"),
        )
        .child(
            toggle(ToggleVariant::Outline, ButtonSize::Default)
                .child([LOOP.into_element(), "Loop".into_element()]),
        )
        .child(
            toggle(ToggleVariant::Outline, ButtonSize::Icon)
                .aria_label("Loop")
                .child(LOOP),
        );
    let (snapping, muted) =
        (RwSignal::new(true), RwSignal::new(false));
    let option = || label().class(css::option);
    section("Toggle, checkbox, switch and radio")
        .child(
            case(
                "Toggles: buttons that stay pressed, all of one loop",
            )
            .child(toggles),
        )
        .child(
            case("Checkboxes, each in its label")
                .child(
                    option()
                        .child(Checkbox::new(bind(snapping)))
                        .child("Snap to the beat"),
                )
                .child(
                    option()
                        .child(Checkbox::new(true).set_disabled(true))
                        .child("Disabled"),
                ),
        )
        .child(all_or_some())
        .child(speeds())
        .child(
            case("Switches, each in its label")
                .child(
                    option()
                        .child(Switch::new(bind(muted)))
                        .child("Mute"),
                )
                .child(
                    option()
                        .child(Switch::new(true).set_disabled(true))
                        .child("Disabled"),
                )
                .child(move || {
                    let sound =
                        if muted.get() { "off" } else { "on" };
                    format!("The sound is {sound}")
                }),
        )
}

/// A checkbox that stands for two others.
fn all_or_some() -> Div {
    let tracks = [
        ("Picture", RwSignal::new(true)),
        ("Sound", RwSignal::new(false)),
    ];
    let on = move || tracks.iter().filter(|(_, on)| on.get()).count();
    let all = bind_with(
        move || on() == tracks.len(),
        move |to| tracks.iter().for_each(|(_, on)| on.set(to)),
    );
    let option = || label().class(css::option);
    case("One for several, of which some are on")
        .child(
            option()
                .child(Checkbox::new(all).indeterminate(move || {
                    (1..tracks.len()).contains(&on())
                }))
                .child("Export all"),
        )
        .child(tracks.map(|(name, on)| {
            option()
                .class(css::inner)
                .child(Checkbox::new(bind(on)))
                .child(name)
        }))
}

fn speeds() -> Div {
    let speed = RwSignal::new(1.0);
    let option = |name, radio: Radio<f64>| {
        label().class(css::option).child(radio).child(name)
    };
    case("Radio buttons: one of several, by arrow keys too")
        .child(
            RadioGroup::new(bind(speed))
                .class(css::options)
                .aria_label("Speed")
                .child(option("Half", Radio::new(0.5)))
                .child(option("Normal", Radio::new(1.0)))
                .child(option("Double", Radio::new(2.0)))
                .child(option(
                    "Disabled",
                    Radio::new(4.0).set_disabled(true),
                )),
        )
        .child(move || format!("Plays at {}×", speed.get()))
}

fn separators() -> Div {
    let down = || Separator::new().orientation(Orientation::Vertical);
    section("Separator").child(
        case("Across, and between things side by side")
            .child("Above")
            .child(Separator::new())
            .child(
                row()
                    .child("Cut")
                    .child(down())
                    .child("Copy")
                    .child(down())
                    .child("Paste"),
            ),
    )
}

fn sliders() -> Div {
    section("Slider")
        .child(volume())
        .child(trim())
        .child(speed())
        .child(three())
        .child(beside())
        .child(
            case("Disabled").child(
                Slider::new(30.0)
                    .aria_label("Disabled")
                    .set_disabled(true),
            ),
        )
        .child(own_look())
        .child(levels())
}

fn tooltips() -> Div {
    let button = |icon| {
        Button::new(icon)
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Icon)
    };
    let playing = RwSignal::new(false);
    let transport = row()
        .class(css::transport)
        .child(
            button(PLAY)
                .aria_label("Play or pause")
                .tooltip(
                    move || {
                        if playing.get() { "Pause" } else { "Play" }
                    },
                )
                .on_click(move |_| playing.update(|on| *on = !*on)),
        )
        .child(button(STOP).tooltip("Stop"))
        .child(button(LOOP).tooltip("Loop"));
    section("Tooltip")
        .child(
            case("One waits, and the next to it doesn't")
                .child(transport),
        )
        .child(
            case("Anything in it, and a look of its own").child(
                row()
                    .child(
                        Button::new("Export")
                            .variant(ButtonVariant::Secondary)
                            .tooltip(|| {
                                row().child("Export the video").child(
                                    text("Ctrl+E")
                                        .class(css::shortcut),
                                )
                            }),
                    )
                    .child(
                        Button::new("Delete")
                            .variant(ButtonVariant::Destructive)
                            .class(css::delete)
                            .tooltip("This can't be undone"),
                    ),
            ),
        )
}

/// One thumb, and what is told of a drag.
fn volume() -> Div {
    let volume = RwSignal::new(60.0);
    let kept = RwSignal::new(60.0);
    case("One thumb, in steps of 5")
        .child(
            Slider::new(bind(volume))
                .aria_label("Volume")
                .step(5.0)
                .on_commit(move |_, value| kept.set(value)),
        )
        .child(move || {
            format!("Now {}, let go at {}", volume.get(), kept.get())
        })
}

/// Two thumbs that stop short of each other, with ticks and labels.
fn trim() -> Div {
    let trim = RwSignal::new([2.0, 7.5]);
    case("Two that stop 1 apart, with labels and ticks").child(
        Slider::new(bind(trim))
            .class(css::ticked)
            .aria_label("Trim")
            .thumb_aria_labels(["Start", "End"])
            .max(10.0)
            .step(0.1)
            .step_between(1.0)
            .thumb_collision(ThumbCollision::Stop)
            .thumb_label(|value| format!("{value:.1}s"))
            .ticks([(0.0, "0s"), (5.0, "5s"), (10.0, "10s")]),
    )
}

/// Only the values in a list.
fn speed() -> Div {
    let speed = RwSignal::new(1.0);
    let stops = [0.25, 0.5, 1.0, 1.5, 2.0];
    case("Stops").child(
        Slider::new(bind(speed))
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
        Slider::new(bind(shares))
            .class([css::thin, css::shares])
            .aria_label("Shares")
            .step(Step::Any),
    )
}

/// Thumbs that can meet, and be moved as one by what is between them.
fn beside() -> Div {
    let round = RwSignal::new([25.0, 60.0]);
    let thin = RwSignal::new([50.0, 50.0]);
    case("Two that push each other: drag between them for both")
        .child(Slider::new(bind(round)).aria_label("Round"))
        .child(
            Slider::new(bind(thin))
                .class(css::thin)
                .aria_label("Thin"),
        )
}

/// The primitive's parts, with what it sets written in its track.
fn own_look() -> Div {
    let value = RwSignal::new(40.0);
    let words = div()
        .class(css::words)
        .child("Opacity")
        .child(move || format!("{}%", value.get()));
    case("The primitive's parts, with no look but this example's")
        .child(
            primitives::Slider::new(bind(value))
                .class(css::bare)
                .aria_label("Opacity")
                .child(SliderTrack::new().child(words))
                .child(SliderThumb::new()),
        )
}

/// Going up.
fn levels() -> Div {
    let level = |name, start| {
        let level = RwSignal::new(start);
        Slider::new(bind(level))
            .class(css::level)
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
                Slider::new(bind(range))
                    .class(css::level)
                    .aria_label("Range")
                    .orientation(Orientation::Vertical)
                    .ticks([0.0, 25.0, 50.0, 75.0, 100.0]),
            ),
    )
}
