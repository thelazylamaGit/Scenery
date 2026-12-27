//! What keys do to the controls, by where they are on the keyboard.

use std::time::Duration;

use scenery_ui::ui_events::keyboard::{
    Code, KeyState, KeyboardEvent, Modifiers,
};
use scenery_ui::{EventCx, Handlers, RwSignal};

use super::Controls;
use crate::Playback;
use crate::timecode::FRAME;

/// How far the arrow keys go with Shift.
const SHIFT_STEP: Duration = Duration::from_secs(1);

impl Controls {
    /// What is to hear the window's keys, on its root.
    ///
    /// Those that play win over what has the keyboard, so Space doesn't also
    /// press the button that was last clicked: Enter does.
    pub(crate) fn keys(self) -> Handlers {
        Handlers::new()
            .on_key_capture(move |cx, event| {
                if self.transport_key(event) {
                    cx.prevent_default();
                    cx.stop_propagation();
                }
            })
            .on_key(move |_, event| {
                navigate(self.clock, event);
                #[cfg(feature = "timeline")]
                if let Some(timeline) = self.timeline()
                    && event.state == KeyState::Down
                    && !is_shortcut(event)
                {
                    timeline.key(event);
                }
            })
    }

    /// Does what `event` does if it plays, or mutes. Returns whether it is
    /// one of those keys.
    fn transport_key(self, event: &KeyboardEvent) -> bool {
        // Whatever is held with it by then.
        if event.state == KeyState::Up && event.code == Code::KeyK {
            self.held_k.set(None);
        }
        if is_shortcut(event) {
            return false;
        }
        // Held down, it would flicker between the two.
        let pressed = event.state == KeyState::Down && !event.repeat;
        match event.code {
            Code::Space if pressed => self.play(Playback::toggle),
            Code::KeyK if pressed => {
                let now = self.clock.with_untracked(Playback::state);
                self.held_k.set(Some(now.time));
                self.play(Playback::toggle);
            }
            code @ (Code::KeyJ | Code::KeyL)
                if event.state == KeyState::Down =>
            {
                let forwards = code == Code::KeyL;
                if let Some(at) = self.held_k.get_untracked() {
                    self.play(|clock| step_from(clock, at, forwards));
                } else if pressed && forwards {
                    self.play(Playback::play_forwards);
                } else if pressed {
                    self.play(Playback::play_backwards);
                }
            }
            #[cfg(feature = "audio")]
            Code::KeyM if pressed => {
                if let Some(volume) = self.volume {
                    volume.toggle_mute();
                }
            }
            Code::Space | Code::KeyJ | Code::KeyK | Code::KeyL => {}
            _ => return false,
        }
        true
    }
}

/// Steps a frame while K is held. K itself may have played since, so the
/// first step is from where it was pressed, at `at`.
fn step_from(clock: &mut Playback, at: Duration, forwards: bool) {
    if clock.state().playing {
        clock.seek(at);
    }
    if forwards {
        clock.step_forward(FRAME);
    } else {
        clock.step_back(FRAME);
    }
}

/// Goes to another time for the arrow keys, Home and End. Returns whether
/// `event` is one of those keys, pressed.
pub(super) fn navigate(
    clock: RwSignal<Playback>,
    event: &KeyboardEvent,
) -> bool {
    if event.state != KeyState::Down || is_shortcut(event) {
        return false;
    }
    let step = if event.modifiers.contains(Modifiers::SHIFT) {
        SHIFT_STEP
    } else {
        FRAME
    };
    match event.code {
        Code::ArrowLeft => {
            clock.update(|clock| clock.step_back(step))
        }
        Code::ArrowRight => {
            clock.update(|clock| clock.step_forward(step));
        }
        Code::Home => {
            clock.update(|clock| clock.seek(Duration::ZERO))
        }
        Code::End => clock.update(|clock| clock.seek(Duration::MAX)),
        _ => return false,
    }
    true
}

/// Keeps the keys that sliders have for the ones in a popover: they are not
/// to move the time as well.
pub(super) fn keep_sliders_keys(
    cx: &mut EventCx<'_>,
    event: &KeyboardEvent,
) {
    if matches!(
        event.code,
        Code::ArrowLeft | Code::ArrowRight | Code::Home | Code::End
    ) {
        cx.stop_propagation();
    }
}

/// Whether `event` is some other shortcut, of the window or the system.
fn is_shortcut(event: &KeyboardEvent) -> bool {
    event.modifiers.intersects(
        Modifiers::CONTROL | Modifiers::ALT | Modifiers::META,
    )
}
