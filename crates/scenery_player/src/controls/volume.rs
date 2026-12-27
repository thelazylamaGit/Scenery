//! The volume: a button that shows roughly what it is, and a popover with a
//! slider and a button that mutes.

use scenery_ui::{
    Div, IntoChild, NodeBuilder, NodeRef, ParentBuilder, RwSignal,
    bind_with, div, show, text,
};
use scenery_ui_components::{
    Icon, PopoverContent, Slider, SliderBuilder,
};

use super::{css, icon_button, keys};

/// A speaker, and its two waves or a cross.
const LOUD: Icon = Icon::new(
    "M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12",
)
.stroke(2.0);
const QUIET: Icon =
    Icon::new("M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 0 1 0 7")
        .stroke(2.0);
const MUTED: Icon =
    Icon::new("M4 9v6h4l5 4V5L8 9zM17 9.5l5 5M22 9.5l-5 5")
        .stroke(2.0);

/// Whether anything can play a movie's sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Device {
    Open,
    /// None could be opened.
    Missing,
}

/// How loud a movie's sound is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Volume {
    device: Device,
    /// From 0 to 100, as the slider shows it.
    level: RwSignal<f64>,
    muted: RwSignal<bool>,
}

impl Volume {
    /// All of it. It is made in a component, as its signals belong to one.
    pub(crate) fn new(device: Device) -> Self {
        Self {
            device,
            level: RwSignal::new(100.0),
            muted: RwSignal::new(false),
        }
    }

    /// The amplitude to play at. Loudness follows amplitude roughly as a
    /// cube root, so cubing makes equal steps of the slider sound equal.
    pub(crate) fn gain(self) -> f32 {
        if self.muted.get_untracked() {
            return 0.0;
        }
        (self.level.get_untracked() / 100.0).powi(3) as f32
    }

    /// Mute, or unmute back to the level it had.
    pub(super) fn toggle_mute(self) {
        if self.device == Device::Open {
            self.muted.update(|muted| *muted = !*muted);
        }
    }

    /// The level heard.
    fn heard(self) -> f64 {
        if self.muted.get() {
            0.0
        } else {
            self.level.get()
        }
    }

    fn icon(self) -> impl IntoChild {
        let loud = move || {
            show(move || self.heard() < 50.0, || QUIET)
                .fallback(|| LOUD)
        };
        show(move || self.heard() == 0.0, || MUTED).fallback(loud)
    }

    pub(super) fn control(self) -> Div {
        if self.device == Device::Missing {
            let why = "No audio device; playing without sound";
            let button = icon_button(MUTED, "Volume").tooltip(why);
            return div().child(button.set_disabled(true));
        }
        let panel = NodeRef::new();
        // Turning it up is a request to hear it.
        let slider = bind_with(
            move || self.heard(),
            move |to| {
                self.level.set(to);
                self.muted.set(false);
            },
        );
        div()
            .child(
                icon_button(self.icon(), "Volume")
                    .popover_target(panel),
            )
            .child(
                PopoverContent::new()
                    .node_ref(panel)
                    .class([css::panel, css::volume_panel])
                    .aria_label("Volume")
                    .on_key(keys::keep_sliders_keys)
                    .child(
                        icon_button(self.icon(), "Mute")
                            .aria_pressed(move || self.muted.get())
                            .tooltip("M")
                            .on_click(move |_| self.toggle_mute()),
                    )
                    .child(
                        Slider::new(slider)
                            .aria_label("Volume")
                            .step(5.0),
                    )
                    .child(
                        text(move || format!("{:.0}%", self.heard()))
                            .class(css::percent),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use scenery_ui::harness::Harness;
    use scenery_ui::ui_events::keyboard::{Code, Key, KeyboardEvent};

    use super::*;
    use crate::PlaybackConfig;
    use crate::controls::Controls;

    #[test]
    fn m_mutes_and_turning_it_up_unmutes() {
        let mut harness = Harness::new();
        let root = harness.root();
        let mut volume = None;
        let ui = harness.ui_mut();
        let mut keys = None;
        ui.mount_view(root, || {
            let second = Duration::from_secs(1);
            let mut controls =
                Controls::new(PlaybackConfig::new(second));
            controls.volume =
                Some(*volume.insert(Volume::new(Device::Open)));
            keys = Some(controls.keys());
            controls.view()
        })
        .unwrap();
        ui.add_handlers(root, keys.unwrap());
        let volume = volume.unwrap();
        volume.level.set(50.0);
        assert_eq!(volume.gain(), 0.125);
        let m = || {
            let key = Key::Character("m".into());
            KeyboardEvent::key_down(key, Code::KeyM)
        };
        harness.input(m());
        assert_eq!((volume.gain(), volume.heard()), (0.0, 0.0));
        harness.input(m());
        assert_eq!(volume.heard(), 50.0);
    }
}
