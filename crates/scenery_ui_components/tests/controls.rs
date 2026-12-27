//! What the components add to the primitives they are made of.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Display, FlexDirection, Part, Styled, px};
use scenery_ui::{
    IntoNode, NodeBuilder, NodeId, Orientation, ParentBuilder,
    RwSignal, bind, div,
};
use scenery_ui_components::{
    Button, ButtonSize, ButtonVariant, Checkbox, Separator, Slider,
    Switch, Toggle, ZoomIndicator, theme,
};

mod css {
    scenery_ui::css!(
        "@layer app {
           .mine { height: 50px; background: #123456; }
         }
         .record { --button: #b4232a; }"
    );
}

fn show<N: IntoNode>(view: impl FnOnce() -> N) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    h.ui_mut().add_stylesheet(&theme::STYLESHEET);
    let top = h.root();
    let root = h.ui_mut().mount_view(top, view).unwrap();
    h.frame();
    (h, root)
}

fn background(h: &Harness, id: NodeId) -> Option<Color> {
    h.ui().style(id).unwrap().background_color
}

#[test]
fn sizes_are_as_high_as_they_say_and_icons_square() {
    for (size, height, is_square) in [
        (ButtonSize::Default, 32.0, false),
        (ButtonSize::Small, 26.0, false),
        (ButtonSize::Large, 40.0, false),
        (ButtonSize::Icon, 32.0, true),
        (ButtonSize::IconSmall, 26.0, true),
        (ButtonSize::IconLarge, 40.0, true),
    ] {
        let (h, button) = show(|| Button::new("Record").size(size));
        let rect = h.rect(button);
        assert_eq!(rect.height(), height, "{size:?}");
        if is_square {
            assert_eq!(rect.width(), height, "{size:?}");
        }
    }
}

#[test]
fn a_users_class_goes_over_the_variant_and_the_size() {
    let (h, button) = show(|| {
        Button::new("Mine")
            .class(css::mine)
            .variant(ButtonVariant::Destructive)
            .size(ButtonSize::Small)
    });
    assert_eq!(h.rect(button).height(), 50.0);
    let mine = Color::from_rgb8(0x12, 0x34, 0x56);
    assert_eq!(background(&h, button), Some(mine));
}

#[test]
fn a_class_makes_a_variant_with_the_buttons_variables() {
    let (h, button) =
        show(|| Button::new("Record").class(css::record));
    let red = Color::from_rgb8(0xb4, 0x23, 0x2a);
    assert_eq!(background(&h, button), Some(red));
}

#[test]
fn a_button_hears_clicks_unless_it_is_disabled() {
    let clicks = Rc::new(Cell::new(0));
    let is_off = RwSignal::new(false);
    let (mut h, button) = show(|| {
        let clicks = Rc::clone(&clicks);
        Button::new("Save")
            .set_disabled(move || is_off.get())
            .on_click(move |_| clicks.set(clicks.get() + 1))
    });
    h.click(button);
    is_off.set(true);
    h.frame();
    h.click(button);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_slider_writes_a_label_in_each_thumb() {
    let value = RwSignal::new([20.0, 60.0]);
    let (mut h, slider) = show(|| {
        Slider::new(bind(value)).thumb_label(|v| format!("{v} s"))
    });
    let written = |h: &Harness| {
        let ui = h.ui();
        ui.descendants(slider)
            .filter_map(|id| ui.text(id))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(written(&h), ["20 s", "60 s"]);
    value.set([30.0, 60.0]);
    h.frame();
    assert_eq!(written(&h), ["30 s", "60 s"]);
    let ui = h.ui();
    let label = Some((slider, Part::from("thumb-label")));
    let labels: Vec<_> = ui
        .descendants(slider)
        .filter(|&id| ui.part(id) == label)
        .map(|id| ui.part(ui.parent(id).unwrap()).unwrap().1)
        .collect();
    let thumbs = [1, 2].map(Part::SliderThumb);
    assert_eq!(labels, thumbs, "each in its own");
}

#[test]
fn a_toggle_looks_like_a_button_until_it_is_on() {
    let on = RwSignal::new(false);
    let (mut h, toggle) =
        show(|| Toggle::new(bind(on)).size(ButtonSize::Icon));
    let size = h.rect(toggle).size();
    assert_eq!(size, Size::new(32.0, 32.0));
    let off = background(&h, toggle);
    on.set(true);
    h.settle();
    assert_ne!(background(&h, toggle), off);

    let (mut h, mine) =
        show(|| Toggle::new(bind(on)).class(css::mine));
    h.settle();
    let color = Color::from_rgb8(0x12, 0x34, 0x56);
    assert_eq!(
        background(&h, mine),
        Some(color),
        "over `:state(on)`"
    );
}

#[test]
fn a_separator_is_as_long_as_what_it_is_in() {
    let line = |orientation| {
        let (h, row) = show(move || {
            div()
                .display(Display::Flex)
                .flex_direction(match orientation {
                    Orientation::Vertical => FlexDirection::Row,
                    Orientation::Horizontal => FlexDirection::Column,
                })
                .width(px(100.0))
                .height(px(50.0))
                .child(Separator::new().orientation(orientation))
        });
        h.rect(h.ui().children(row).next().unwrap()).size()
    };
    assert_eq!(line(Orientation::Horizontal), Size::new(100.0, 1.0));
    assert_eq!(line(Orientation::Vertical), Size::new(1.0, 50.0));
}

#[test]
fn a_switchs_thumb_slides_and_a_checkbox_is_filled() {
    let on = RwSignal::new(false);
    let (mut h, switch) = show(|| Switch::new(bind(on)));
    let is_thumb = |h: &Harness, id| {
        h.ui()
            .part(id)
            .is_some_and(|(_, part)| part.is(Part::SliderThumb(0)))
    };
    let thumb = h
        .ui()
        .descendants(switch)
        .find(|&id| is_thumb(&h, id))
        .unwrap();
    assert_eq!(h.rect(thumb).x0, 2.0);
    on.set(true);
    h.settle();
    assert_eq!(h.rect(thumb).x1, h.rect(switch).x1 - 2.0);

    let (mut h, checkbox) = show(|| Checkbox::new(bind(on)));
    let ticked = background(&h, checkbox);
    on.set(false);
    h.settle();
    assert_ne!(background(&h, checkbox), ticked);
}

/// A window with an indicator in it, and the indicator.
fn zoomable() -> (Harness, NodeId) {
    let (h, app) = show(|| div().child(ZoomIndicator::new()));
    let indicator = h.ui().children(app).next().unwrap();
    (h, indicator)
}

fn set_zoom(h: &mut Harness, zoom: f64) {
    let window = h.window();
    h.ui_mut().set_zoom(window, zoom);
    h.frame();
}

/// Goes on until `done`, a frame at a time, as a window that is drawn
/// does. Returns how long that took, for a test to go by instead of
/// repeating a duration that is the component's to choose.
fn go_on_until(
    h: &mut Harness,
    done: impl Fn(&Harness) -> bool,
) -> Duration {
    let from = h.now();
    while !done(h) {
        h.wait(Duration::from_millis(10));
        let took = h.now() - from;
        assert!(took < Duration::from_secs(60), "it never came");
    }
    h.now() - from
}

fn go_on(h: &mut Harness, time: Duration) {
    let until = h.now() + time;
    go_on_until(h, |h| h.now() >= until);
}

fn opacity(h: &Harness, id: NodeId) -> f64 {
    h.ui().style(id).unwrap().opacity
}

fn shows(h: &Harness, id: NodeId) -> bool {
    h.ui().style(id).unwrap().display != Display::None
}

fn says(h: &Harness, id: NodeId) -> String {
    let ui = h.ui();
    ui.descendants(id)
        .find_map(|id| ui.text(id))
        .unwrap()
        .into()
}

#[test]
fn a_zoom_shows_for_a_while() {
    let (mut h, indicator) = zoomable();
    assert!(!shows(&h, indicator), "nothing was zoomed yet");
    set_zoom(&mut h, 1.1);
    assert!(shows(&h, indicator));
    assert_eq!(says(&h, indicator), "110%");
    let shown_for = go_on_until(&mut h, |h| !shows(h, indicator));
    assert_eq!(h.ui().next_frame(), None, "the window can sleep");

    set_zoom(&mut h, 1.2);
    go_on(&mut h, shown_for * 3 / 4);
    set_zoom(&mut h, 1.0 / 3.0);
    assert_eq!(says(&h, indicator), "33%");
    go_on(&mut h, shown_for * 3 / 4);
    assert!(shows(&h, indicator), "it counts from the last change");
    go_on_until(&mut h, |h| !shows(h, indicator));
}

#[test]
fn a_zoom_shows_at_once_and_fades_out() {
    let (mut h, indicator) = zoomable();
    set_zoom(&mut h, 1.1);
    assert_eq!(opacity(&h, indicator), 1.0);
    go_on_until(&mut h, |h| opacity(h, indicator) < 1.0);
    assert!(opacity(&h, indicator) > 0.0, "it fades");
    set_zoom(&mut h, 1.2);
    assert_eq!(
        opacity(&h, indicator),
        1.0,
        "at once, though fading out"
    );
}

#[test]
fn a_zoom_can_be_put_back_and_its_size_stays_the_same() {
    let (mut h, indicator) = zoomable();
    let mut sizes = Vec::new();
    // As many digits in each.
    for zoom in [5.0, 1.5, 2.0] {
        set_zoom(&mut h, zoom);
        sizes.push(h.rect(indicator).size() * zoom);
    }
    for size in &sizes {
        let by = *size - sizes[0];
        assert!(
            by.width.abs().max(by.height.abs()) < 2.0,
            "{sizes:?}"
        );
    }
    let shown_for = go_on_until(&mut h, |h| !shows(h, indicator));
    set_zoom(&mut h, 1.5);
    let reset = h.ui().children(indicator).next().unwrap();
    let on_it = h.rect(reset).center();
    h.move_to(on_it);
    go_on(&mut h, shown_for * 3);
    assert!(shows(&h, indicator), "it stays while pointed at");
    h.click(reset);
    h.frame();
    assert_eq!(h.ui().zoom(h.window()), 1.0);
    assert!(!shows(&h, indicator), "at once, though pointed at");
    h.move_to((1.0, 190.0));
    for fades in [false, true] {
        set_zoom(&mut h, 1.1);
        if fades {
            go_on_until(&mut h, |h| opacity(h, indicator) < 1.0);
        }
        assert!(shows(&h, indicator), "fading out: {fades}");
        set_zoom(&mut h, 1.0);
        assert!(!shows(&h, indicator), "fading out: {fades}");
    }
}

#[test]
fn what_follows_the_system_is_as_light_as_what_is_light() {
    let css = include_str!("../src/theme.css");
    let variables = |class: &str| -> Vec<&str> {
        let (_, rest) = css.split_once(class).expect("it has it");
        let (block, _) = rest.split_once('}').expect("it ends");
        block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect()
    };
    let light = variables(".light {");
    assert!(light.len() > 10);
    assert_eq!(variables(".system {"), light);
}
