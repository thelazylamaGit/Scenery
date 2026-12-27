//! What is under the movie: a slider for the time, and the transport, with
//! buttons, the timecode, the speed and the volume.
//!
//! They all read and change the one clock in [`Controls`], as the player
//! does for each frame. They know nothing of the player or its window.

mod icons;
mod keys;
mod speed;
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
#[cfg(feature = "audio")]
pub(crate) use volume::{Device, Volume};

mod css {
    scenery_ui::include_css!("controls.css");
}

/// How tall the controls are, in logical pixels.
pub(crate) const HEIGHT: f64 = 76.0;

/// The clock, and what else the controls set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Controls {
    pub(crate) clock: RwSignal<Playback>,
    /// Whether the time is being dragged. It then says where playback is,
    /// so nothing else plays.
    held: RwSignal<bool>,
    /// Where playback was when K was pressed, while it is held.
    held_k: RwSignal<Option<Duration>>,
    /// The movie's sound, if it has any.
    #[cfg(feature = "audio")]
    pub(crate) volume: Option<Volume>,
}

impl Controls {
    /// Controls for a clock at time zero, playing. They are made in a
    /// component, as their signals belong to one.
    pub(crate) fn new(config: PlaybackConfig) -> Self {
        Self {
            clock: RwSignal::new(Playback::new(config)),
            held: RwSignal::new(false),
            held_k: RwSignal::new(None),
            #[cfg(feature = "audio")]
            volume: None,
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
        div()
            .class(css::controls)
            .height(px(HEIGHT))
            .child(self.track())
            .child(self.transport())
    }

    /// A slider for the time.
    fn track(self) -> Div {
        let Self { clock, held, .. } = self;
        let end = self.clock.with_untracked(|clock| {
            clock.state().duration.as_secs_f64()
        });
        // Said once a second while it plays, not at each frame.
        let said = Memo::new(move |_| {
            let state = self.state();
            let now = state.time.as_secs_f64();
            if state.playing { now.floor() } else { now }
        });
        let time = Slider::new(bind_with(
            move || self.state().time.as_secs_f64(),
            move |to: f64| {
                clock.update(|clock| clock.seek(seconds(to)))
            },
        ))
        .aria_label("Time")
        .max(end)
        .step(Step::Any)
        .aria_value_now(move || said.get())
        .aria_value_text(move || {
            format!("{:.2} of {end:.2} seconds", said.get())
        });
        div()
            .class(css::track)
            .child(time)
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

    /// `frame 74 / 300 · 60 fps`.
    fn frames(self, frame: Memo<u64>) -> Text {
        let last = self.last_frame();
        unsaid(move || {
            format!("frame {} / {last} · {FPS} fps", frame.get())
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
