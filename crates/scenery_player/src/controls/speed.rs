//! The speed: a button that shows it, and a popover with a slider for any
//! speed, a step more or less beside it, and the usual ones at a press.

use scenery_ui::{
    Div, Memo, NodeBuilder, NodeRef, ParentBuilder, RwSignal,
    bind_with, div, text,
};
use scenery_ui_components::{
    Button, ButtonSize, ButtonVariant, Icon, PopoverContent, Slider,
    SliderBuilder,
};

use super::{css, icons, keys};
use crate::Playback;

const SLOWEST: f64 = 0.1;
const FASTEST: f64 = 4.0;
const STEP: f64 = 0.05;
const PRESETS: [f64; 5] = [0.25, 0.5, 1.0, 1.5, 2.0];

pub(super) fn control(clock: RwSignal<Playback>) -> Div {
    // The clock changes at every frame, and this seldom.
    let speed = Memo::new(move |_| clock.with(Playback::speed));
    let speed = move || speed.get();
    let set = move |to| clock.update(|clock| clock.set_speed(to));
    let step = move |icon: Icon, name: &'static str, by: f64| {
        Button::new(icon)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::IconSmall)
            .aria_label(name)
            .on_click(move |_| {
                let now = clock.with_untracked(Playback::speed);
                set(stepped(now, by));
            })
    };
    let preset = move |to: f64| {
        Button::new(to.to_string())
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Small)
            .class(css::preset)
            .aria_pressed(move || speed() == to)
            .state("on", move || speed() == to)
            .on_click(move |_| set(to))
    };
    let panel = NodeRef::new();
    let slider = Slider::new(bind_with(speed, set))
        .aria_label("Playback speed")
        .min(SLOWEST)
        .max(FASTEST)
        .step(STEP);
    div()
        .child(
            Button::new(text(move || label(speed())))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .class(css::speed)
                .class_if(move || speed() != 1.0, css::changed)
                .aria_label(move || {
                    format!("Playback speed {}", label(speed()))
                })
                .popover_target(panel),
        )
        .child(
            PopoverContent::new()
                .node_ref(panel)
                .class([css::panel, css::speed_panel])
                .aria_label("Playback speed")
                .on_key(keys::keep_sliders_keys)
                .child(
                    text(move || format!("{:.2}×", speed()))
                        .class(css::speed_now),
                )
                .child(
                    div()
                        .class(css::row)
                        .child(step(icons::MINUS, "Slower", -STEP))
                        .child(slider)
                        .child(step(icons::PLUS, "Faster", STEP)),
                )
                .child(
                    div().class(css::row).child(PRESETS.map(preset)),
                ),
        )
}

/// `speed` and `by` more, in whole [`STEP`]s, which adding up would drift
/// from.
fn stepped(speed: f64, by: f64) -> f64 {
    let steps = ((speed + by) / STEP).round();
    (steps * STEP).clamp(SLOWEST, FASTEST)
}

/// `1×`, `0.25×`, `1.5×`.
fn label(speed: f64) -> String {
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_read_without_trailing_zeros() {
        assert_eq!(label(1.0), "1×");
        assert_eq!(label(0.25), "0.25×");
        assert_eq!(label(0.1 * 8.0), "0.8×");
        assert_eq!(label(10.0), "10×");
    }

    #[test]
    fn steps_come_back_to_the_speed_they_left() {
        let up = (0..10).fold(1.0, |speed, _| stepped(speed, STEP));
        let back = (0..10).fold(up, |speed, _| stepped(speed, -STEP));
        assert_eq!(back, 1.0);
        assert_eq!(stepped(FASTEST, STEP), FASTEST);
    }
}
