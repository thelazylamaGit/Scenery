//! What is under the movie: a track for the time, which is a timeline or a
//! slider, and the transport, with buttons, the timecode, the speed and the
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

use crate::timecode::{FPS, FRAME, frame_of, timecode};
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
    /// A ruler and a playhead, zoomed from all of the movie down to four
    /// frames. The default, with the `timeline` feature.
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

    /// Pauses, and lets go of all that is held: the window lost the
    /// keyboard, and may not hear of a release.
    pub(crate) fn let_go(self) {
        self.held.set(false);
        self.held_k.set(None);
        self.clock.update(Playback::pause);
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

    /// How long the movie is, in seconds.
    fn end(self) -> f64 {
        let state = self.clock.with_untracked(Playback::state);
        state.duration.as_secs_f64()
    }

    /// `node`, telling assistive technology the time.
    fn tells_time<T: NodeBuilder>(self, node: T) -> T {
        let end = self.end();
        // Said once a second while it plays, not at each frame.
        let said = Memo::new(move |_| {
            let state = self.state();
            let now = state.time.as_secs_f64();
            if state.playing { now.floor() } else { now }
        });
        node.aria_label("Time")
            .aria_value_now(move || said.get())
            .aria_value_text(move || {
                format!("{:.2} of {end:.2} seconds", said.get())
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
        .max(self.end())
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
        // A display may draw several times in one.
        let frame = Memo::new(move |_| frame_of(self.state().time));
        let bar = div()
            .class(css::transport)
            .height(px(TRANSPORT))
            .role(Role::Toolbar)
            .aria_label("Playback")
            .child(self.buttons())
            .child(self.time(frame))
            .child(div().class(css::spacer))
            .child(self.frames(frame))
            .child(speed::control(self.clock));
        #[cfg(feature = "audio")]
        let bar = bar.child(self.volume.map(Volume::control));
        bar
    }

    /// To the start, a frame back, play or pause, a frame on, to the end.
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
                icon_button(icons::FRAME_BACK, "Previous frame")
                    .tooltip("Left arrow")
                    .on_click(move |_| {
                        clock.update(|clock| clock.step_back(FRAME));
                    }),
            )
            .child(play)
            .child(
                icon_button(icons::FRAME_FORWARD, "Next frame")
                    .tooltip("Right arrow")
                    .on_click(move |_| {
                        clock.update(|clock| {
                            clock.step_forward(FRAME)
                        });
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

    /// The timecode, of the time and of all of it.
    fn time(self, frame: Memo<u64>) -> Div {
        div()
            .class(css::time)
            .child(unsaid(move || timecode(frame.get())))
            .child(
                unsaid(format!("/ {}", timecode(self.last_frame())))
                    .class(css::total),
            )
    }

    /// `frame 74 / 300 · 60 fps`, after how far the timeline is zoomed in,
    /// if it is.
    fn frames(self, frame: Memo<u64>) -> Text {
        let last = self.last_frame();
        unsaid(move || {
            let frames =
                format!("frame {} / {last} · {FPS} fps", frame.get());
            #[cfg(feature = "timeline")]
            if let Some(timeline) = self.timeline()
                && let zoom = timeline.zoom()
                && zoom > 1.0
            {
                return format!("{zoom:.1}× · {frames}");
            }
            frames
        })
        .class(css::frames)
    }

    fn last_frame(self) -> u64 {
        let state = self.clock.with_untracked(Playback::state);
        frame_of(state.duration)
    }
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
