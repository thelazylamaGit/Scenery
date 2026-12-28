//! What is under the movie: a track for the time, which is a timeline or a
//! slider, and the transport, with buttons, the time, the speed and the
//! volume.
//!
//! They all read and change the one clock in [`Controls`], as the player
//! does for each frame. They know nothing of the player or its window.

mod icons;
mod keys;
mod speed;
#[cfg(feature = "timeline")]
mod timeline;
#[cfg(feature = "audio")]
mod volume;

use std::time::Duration;

use scenery_ui::style::{Styled, px};
use scenery_ui::ui_events::pointer::{PointerButton, PointerEvent};
use scenery_ui::{
    Content, Div, IntoChildren, IntoNode, Memo, NodeBuilder,
    ParentBuilder, Role, RwSignal, Text, bind_with, div, show, text,
};
use scenery_ui_components::{
    Button, ButtonSize, ButtonVariant, Slider, SliderBuilder, Step,
};

use crate::time::{STEP, readout, to_millis};
use crate::{Playback, PlaybackConfig, PlaybackState};
#[cfg(feature = "timeline")]
use timeline::Timeline;
#[cfg(feature = "audio")]
pub(crate) use volume::{Device, Volume};

mod css {
    scenery_ui::include_css!("controls.css");
}

/// What shows a movie's time under it, and is dragged to change that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Track {
    /// A ruler and a playhead, zoomed from all of the movie down to a
    /// few hundredths of a second. The default, with the `timeline` feature.
    #[cfg(feature = "timeline")]
    #[default]
    Timeline,
    /// A slider, for a movie that is only to be watched. The default without
    /// that feature.
    #[cfg_attr(not(feature = "timeline"), default)]
    Slider,
}

impl Track {
    /// How tall the controls with it are, in logical pixels.
    pub(crate) const fn controls_height(self) -> f64 {
        match self {
            #[cfg(feature = "timeline")]
            Self::Timeline => BORDER + TRANSPORT + timeline::HEIGHT,
            Self::Slider => BORDER + TRANSPORT + SLIDER,
        }
    }
}

/// How tall the parts of the controls are, in logical pixels: the line over
/// them (in `controls.css`), the transport, and a slider for the time.
const BORDER: f64 = 1.0;
const TRANSPORT: f64 = 44.0;
const SLIDER: f64 = 32.0;

/// A [`Track`], with what it keeps.
#[derive(Clone, Copy, Debug)]
enum TrackState {
    #[cfg(feature = "timeline")]
    Timeline(Timeline),
    Slider,
}

/// The clock, and what else the controls set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Controls {
    pub(crate) clock: RwSignal<Playback>,
    /// How long the movie is.
    duration: Memo<Duration>,
    /// Whether the time is being dragged. It then says where playback is,
    /// so nothing else plays.
    held: RwSignal<bool>,
    /// Where playback was when K was pressed, while it is held.
    held_k: RwSignal<Option<Duration>>,
    track: TrackState,
    /// The movie's sound, if it has any.
    #[cfg(feature = "audio")]
    pub(crate) volume: Option<Volume>,
}

impl Controls {
    /// Controls for a clock at time zero, playing. They are made in a
    /// component, as their signals belong to one.
    pub(crate) fn new(config: PlaybackConfig, track: Track) -> Self {
        let clock = RwSignal::new(Playback::new(config));
        let held = RwSignal::new(false);
        let track = match track {
            #[cfg(feature = "timeline")]
            Track::Timeline => {
                TrackState::Timeline(Timeline::new(clock, held))
            }
            Track::Slider => TrackState::Slider,
        };
        Self {
            clock,
            duration: Memo::new(move |_| {
                clock.with(Playback::state).duration
            }),
            held,
            held_k: RwSignal::new(None),
            track,
            #[cfg(feature = "audio")]
            volume: None,
        }
    }

    /// The timeline, unless the track is a slider.
    #[cfg(feature = "timeline")]
    pub(crate) fn timeline(self) -> Option<Timeline> {
        match self.track {
            TrackState::Timeline(timeline) => Some(timeline),
            TrackState::Slider => None,
        }
    }

    /// Where playback is, for nodes to follow.
    fn state(self) -> PlaybackState {
        self.clock.with(Playback::state)
    }

    /// Plays or pauses with `f`, unless the time is being dragged.
    fn play(self, f: impl FnOnce(&mut Playback)) {
        if !self.held.get_untracked() {
            self.clock.update(f);
        }
    }

    /// Goes on as before with a movie of `duration`.
    pub(crate) fn set_duration(self, duration: Duration) {
        self.clock.update(|clock| clock.set_duration(duration));
        #[cfg(feature = "timeline")]
        if let Some(timeline) = self.timeline() {
            timeline.set_duration(duration);
        }
    }

    /// Lets go of all that is held: the window lost the keyboard, and may
    /// not hear of a release. What plays goes on.
    pub(crate) fn let_go(self) {
        self.held.set(false);
        self.held_k.set(None);
    }

    /// The controls' nodes.
    pub(crate) fn view(self) -> impl IntoNode {
        let controls = div().class(css::controls);
        match self.track {
            #[cfg(feature = "timeline")]
            TrackState::Timeline(timeline) => controls
                .child(self.transport())
                .child(timeline.node(|node| self.tells_time(node))),
            TrackState::Slider => {
                controls.child(self.slider()).child(self.transport())
            }
        }
    }

    /// How long the movie is, in seconds, for nodes to follow.
    fn end(self) -> f64 {
        self.duration.get().as_secs_f64()
    }

    /// `node`, telling assistive technology the time.
    fn tells_time<T: NodeBuilder>(self, node: T) -> T {
        // Said once a second while it plays, not at each frame.
        let said = Memo::new(move |_| {
            let state = self.state();
            let now = state.time.as_secs_f64();
            if state.playing { now.floor() } else { now }
        });
        node.aria_label("Time")
            .aria_value_now(move || said.get())
            .aria_value_text(move || {
                let (now, end) = (said.get(), self.end());
                format!("{now:.2} of {end:.2} seconds")
            })
    }

    /// A slider for the time.
    fn slider(self) -> Div {
        let Self { clock, held, .. } = self;
        let time = Slider::new(bind_with(
            move || self.state().time.as_secs_f64(),
            move |to: f64| {
                clock.update(|clock| clock.seek(seconds(to)))
            },
        ))
        .max(move || self.end())
        .step(Step::Any);
        div()
            .class(css::slider)
            .height(px(SLIDER))
            .child(self.tells_time(time))
            .on_pointer(move |_, event| match event {
                PointerEvent::Down(press)
                    if press.button
                        == Some(PointerButton::Primary) =>
                {
                    // On the thumb, the slider has nothing to change yet.
                    clock.update(Playback::pause);
                    held.set(true);
                }
                PointerEvent::Up(release)
                    if release.button
                        == Some(PointerButton::Primary) =>
                {
                    held.set(false);
                }
                PointerEvent::Cancel(_) => held.set(false),
                _ => {}
            })
            // Before the slider, which would go a hundredth of the way.
            .on_key_capture(move |cx, event| {
                if keys::navigate(clock, event) {
                    cx.prevent_default();
                    cx.stop_propagation();
                }
            })
    }

    fn transport(self) -> Div {
        let bar = div()
            .class(css::transport)
            .height(px(TRANSPORT))
            .role(Role::Toolbar)
            .aria_label("Playback")
            .child(self.buttons())
            .child(self.time())
            .child(div().class(css::spacer));
        #[cfg(feature = "timeline")]
        let bar = bar.child(self.timeline().map(zoom));
        let bar = bar.child(speed::control(self.clock));
        #[cfg(feature = "audio")]
        let bar = bar.child(self.volume.map(Volume::control));
        bar
    }

    /// To the start, a step back, play or pause, a step on, to the end.
    fn buttons(self) -> Div {
        let clock = self.clock;
        let playing = Memo::new(move |_| self.state().playing);
        let playing = move || playing.get();
        let play =
            show(playing, || icons::PAUSE).fallback(|| icons::PLAY);
        let play = Button::new(play)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Icon)
            .class(css::play)
            .aria_label(
                move || if playing() { "Pause" } else { "Play" },
            )
            .tooltip("Space or K")
            .on_click(move |_| self.play(Playback::toggle));
        div()
            .class(css::buttons)
            .child(
                icon_button(icons::TO_START, "Go to start")
                    .tooltip("Home")
                    .class(css::jump)
                    .on_click(move |_| {
                        clock.update(|clock| {
                            clock.seek(Duration::ZERO)
                        });
                    }),
            )
            .child(
                icon_button(icons::STEP_BACK, "Step back")
                    .tooltip("Left arrow")
                    .on_click(move |_| {
                        clock.update(|clock| clock.step_back(STEP));
                    }),
            )
            .child(play)
            .child(
                icon_button(icons::STEP_FORWARD, "Step forward")
                    .tooltip("Right arrow")
                    .on_click(move |_| {
                        clock
                            .update(|clock| clock.step_forward(STEP));
                    }),
            )
            .child(
                icon_button(icons::TO_END, "Go to end")
                    .tooltip("End")
                    .class(css::jump)
                    .on_click(move |_| {
                        clock.update(|clock| {
                            clock.seek(Duration::MAX)
                        });
                    }),
            )
    }

    /// The time, and how long all of it is.
    fn time(self) -> Div {
        // Paused, or played slowly, it is the same for several frames.
        let now = Memo::new(move |_| to_millis(self.state().time));
        div()
            .class(css::time)
            .child(unsaid(move || readout(now.get())))
            .child(
                unsaid(move || {
                    let all = to_millis(self.duration.get());
                    format!("/ {}", readout(all))
                })
                .class(css::total),
            )
    }
}

/// `Zoom 2.2×`, how far `timeline` is zoomed in, if it is.
#[cfg(feature = "timeline")]
fn zoom(timeline: Timeline) -> Text {
    unsaid(move || {
        let zoom = timeline.zoom();
        if zoom > 1.0 {
            format!("Zoom {zoom:.1}×")
        } else {
            String::new()
        }
    })
    .class(css::zoom)
}

/// A small button called `name` that shows `icon`.
fn icon_button<M>(
    icon: impl IntoChildren<M>,
    name: &'static str,
) -> Button {
    Button::new(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSmall)
        .class(css::icon_button)
        .aria_label(name)
}

/// Text that says what a slider's value does, so not to be said as well.
fn unsaid(words: impl Into<Content>) -> Text {
    text(words).role(Role::GenericContainer)
}

/// `to` seconds. Before the start is the start; past counting, the end.
fn seconds(to: f64) -> Duration {
    Duration::try_from_secs_f64(to.max(0.0)).unwrap_or(Duration::MAX)
}
