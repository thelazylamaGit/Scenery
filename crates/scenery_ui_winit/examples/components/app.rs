//! The gallery's nodes and state, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::{Styled, var};
use scenery_ui::{
    Div, EventCx, Focusgroup, IntoNode, NodeBuilder, NodeRef,
    Orientation, ParentBuilder, Role, RwSignal, bind, bind_with, div,
    h1, h2, label, show, text,
};
use scenery_ui_components::{
    Button, ButtonSize, ButtonVariant, Checkbox, Icon,
    PopoverContent, Radio, RadioGroup, Select, SelectOption,
    SelectedContent, Separator, Slider, SliderBuilder, Step, Switch,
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

const MINUS: Icon = Icon::new("M5 12h14").stroke(2.0);
const SPEAKER: Icon =
    Icon::new("M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7")
        .stroke(2.0);
const MUTED: Icon =
    Icon::new("M4 9v6h4l5 4V5L8 9zM17 9.5l5 5M22 9.5l-5 5")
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
        .child(popovers())
        .child(selects())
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

/// What a player's buttons open.
fn popovers() -> Div {
    section("Popover")
        .child(volume_popover())
        .child(speed_popover())
}

/// A slider, and a button that keeps what it is set to while muted.
fn volume_popover() -> Div {
    let (level, muted) = (RwSignal::new(80.0), RwSignal::new(false));
    let heard = move || if muted.get() { 0.0 } else { level.get() };
    let icon = move || {
        show(move || heard() == 0.0, || MUTED).fallback(|| SPEAKER)
    };
    let panel = NodeRef::new();
    let ghost = |icon| {
        Button::new(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSmall)
    };
    case("The volume").child(
        div()
            .child(
                Button::new(icon())
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Icon)
                    .aria_label("Volume")
                    .popover_target(panel),
            )
            .child(
                PopoverContent::new()
                    .node_ref(panel)
                    .class(css::volume)
                    .aria_label("Volume")
                    .child(
                        ghost(icon())
                            .aria_label("Mute")
                            .aria_pressed(move || muted.get())
                            .on_click(move |_| {
                                muted.update(|on| *on = !*on);
                            }),
                    )
                    .child(
                        // Turning it up is a request to hear it.
                        Slider::new(bind_with(heard, move |to| {
                            level.set(to);
                            muted.set(false);
                        }))
                        .aria_label("Volume")
                        .step(5.0),
                    )
                    .child(
                        text(move || format!("{}%", heard()))
                            .class(css::percent),
                    ),
            ),
    )
}

/// Any speed by a slider, a step more or less by the buttons beside it, and
/// the usual ones at a press.
fn speed_popover() -> Div {
    const MIN: f64 = 0.1;
    const MAX: f64 = 4.0;
    const STEP: f64 = 0.05;
    let speed = RwSignal::new(1.0_f64);
    let label = move || format!("{:.2}×", speed.get());
    let panel = NodeRef::new();
    let step = |icon, name, by: f64| {
        Button::new(icon)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::IconSmall)
            .aria_label(name)
            .on_click(move |_| {
                speed.update(|speed| {
                    // In whole steps, which adding up would drift from.
                    let steps = ((*speed + by) / STEP).round();
                    *speed = (steps * STEP).clamp(MIN, MAX);
                });
            })
    };
    let preset = |to: f64| {
        Button::new(to.to_string())
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Small)
            .class(css::preset)
            .aria_pressed(move || speed.get() == to)
            .state("on", move || speed.get() == to)
            .on_click(move |_| speed.set(to))
    };
    case("The speed: a slider, steps and presets").child(
        div()
            .child(
                Button::new(text(label))
                    .variant(ButtonVariant::Outline)
                    .class(css::speed_button)
                    .class_if(
                        move || speed.get() != 1.0,
                        css::changed,
                    )
                    .popover_target(panel),
            )
            .child(
                PopoverContent::new()
                    .node_ref(panel)
                    .class(css::speed)
                    .aria_label("Playback speed")
                    .child(text(label).class(css::speed_now))
                    .child(
                        div()
                            .class(css::speed_row)
                            .child(step(MINUS, "Slower", -STEP))
                            .child(
                                Slider::new(bind(speed))
                                    .aria_label("Playback speed")
                                    .min(MIN)
                                    .max(MAX)
                                    .step(STEP),
                            )
                            .child(step(PLUS, "Faster", STEP)),
                    )
                    .child(div().class(css::speed_row).child(
                        [0.25, 0.5, 1.0, 1.5, 2.0].map(preset),
                    )),
            ),
    )
}

fn selects() -> Div {
    let format = RwSignal::new("mp4");
    let formats = [
        ("mp4", "MP4"),
        ("webm", "WebM"),
        ("gif", "GIF"),
        ("png", "PNG frames"),
    ];
    let options = move || {
        formats.map(|(format, name)| {
            SelectOption::new(format, name)
                .set_disabled(format == "gif")
        })
    };
    let color = RwSignal::new(css::teal);
    let colors = [
        ("Teal", css::teal),
        ("Amber", css::amber),
        ("Rose", css::rose),
    ];
    let colors = colors.map(|(name, color)| {
        SelectOption::new(color, move || {
            row().child(div().class([css::dot, color])).child(name)
        })
    });
    let frame = RwSignal::new(None::<u32>);
    let frames = (1..=40_u32)
        .map(|at| SelectOption::new(Some(at), format!("Frame {at}")));
    section("Select")
        .child(
            case("One of a few, by typing too")
                .child(
                    Select::new(bind(format))
                        .aria_label("Format")
                        .child(options()),
                )
                .child(move || format!("Exports {}", format.get())),
        )
        .child(
            case("Options of any nodes, and a look of its own")
                .child(
                    Select::new(bind(color))
                        .class(css::colors)
                        .aria_label("Colour")
                        .child(colors),
                ),
        )
        .child(
            case("Words beside what is chosen, and a long list")
                .child(
                    Select::new(bind(frame))
                        .aria_label("Poster")
                        .button([
                            text("Poster:")
                                .class(css::about)
                                .into_element(),
                            SelectedContent::<Option<u32>>::new()
                                .into_element(),
                        ])
                        .child(SelectOption::new(None::<u32>, "None"))
                        .child(frames),
                ),
        )
        .child(
            case("Disabled").child(
                Select::new("mp4")
                    .aria_label("Disabled")
                    .set_disabled(true)
                    .child(options()),
            ),
        )
        .child(
            case("The primitive, with no look but this example's")
                .child(
                    primitives::Select::new("One")
                        .class(css::plain_select)
                        .aria_label("Plain")
                        .child(["One", "Two", "Three"].map(|name| {
                            primitives::SelectOption::new(name, name)
                        })),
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
