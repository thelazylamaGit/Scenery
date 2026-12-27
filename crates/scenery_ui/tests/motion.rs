//! What moves on its own, looked into as it runs: at stepped times, with
//! no window.

#[path = "support/pixels.rs"]
mod pixels;

use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_ui::devtools::{FrameReport, MotionKind, Moves};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    AnimatedValue, ColorScheme, Display, Easing, Overflow, Property,
    ScrollbarWidth, Styled, Tailwind, Transition, Visibility,
    ms as style_ms, pct, px,
};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::{NodeBuilder, NodeId, ParentBuilder, div};

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// The number `value` is.
fn number(value: &AnimatedValue) -> f64 {
    match value {
        AnimatedValue::Number(number) => *number,
        other => panic!("{other:?} is no number"),
    }
}

/// A list 100 pixels tall of 1,000 pixels of rows, the mouse on it.
fn list(h: &mut Harness) -> NodeId {
    let list = h.mount(
        div()
            .width(px(100.0))
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .child(div().height(px(1000.0))),
    );
    h.frame();
    h.move_to((50.0, 50.0));
    list
}

#[test]
fn motions_slow_down_and_hold_where_they_are() {
    let offset = |h: &Harness, id| {
        h.ui().scroll_offset(id).expect("it scrolls").y
    };
    let run = |rate: f64, frames: u64| {
        let mut h = Harness::new();
        let list = list(&mut h);
        h.ui_mut().set_motion_rate(rate);
        h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
        h.frame();
        h.wait(ms(40 * frames));
        (offset(&h, list), h, list)
    };
    let (whole, ..) = run(1.0, 1);
    let (half, mut h, list) = run(0.5, 2);
    assert!(whole > 0.0);
    assert_eq!(half, whole);

    // Held, it stays, and the window can sleep.
    h.ui_mut().set_motion_rate(0.0);
    h.wait(ms(1000));
    assert_eq!(offset(&h, list), whole);
    assert_eq!(h.ui().next_frame(), None);

    // Let go on, it does, to its end.
    h.ui_mut().set_motion_rate(1.0);
    assert_eq!(h.ui().next_frame(), Some(h.now()));
    h.settle();
    assert!(offset(&h, list) > whole);
}

#[test]
fn a_running_motion_says_what_it_moves_and_where_it_is() {
    let mut h = Harness::new();
    let list = list(&mut h);
    assert_eq!(h.ui().motions().count(), 0);
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    let of = |h: &Harness| h.ui().motion(list, Moves::ScrollY);

    // Made by the notch, it starts with the next frame.
    let made = of(&h).expect("it glides");
    assert_eq!(made.kind, MotionKind::Glide);
    assert_eq!((made.start, made.end), (None, None));
    assert_eq!((number(&made.from), number(&made.value)), (0.0, 0.0));
    h.wait(ms(10));
    let start = h.now();
    assert_eq!(of(&h).expect("it glides").start, Some(start));

    h.wait(ms(100));
    let glide = of(&h).expect("it glides");
    let (value, to) = (number(&glide.value), number(&glide.to));
    assert!(0.0 < value && value < to);
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    assert_eq!(offset.y, value);
    let motions = h.ui().motions().collect::<Vec<_>>();
    assert_eq!(motions, std::slice::from_ref(&glide));

    let end = glide.end.expect("it has started");
    h.wait(end - h.now());
    assert_eq!(of(&h), None);
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    assert_eq!(offset.y, to);
}

#[test]
fn a_frame_says_which_nodes_it_did_again() {
    let mut h = Harness::new();
    h.ui_mut().report_frames(true);
    let list = list(&mut h);
    let cell =
        h.mount(div().child(div().width(px(10.0)).height(px(10.0))));
    h.frame();
    h.frame();
    assert!(did(&h).did_nothing_again(), "nothing changed");

    // What scrolls moves as one: none of it is done again.
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.frame();
    h.wait(ms(100));
    assert!(h.ui().motion(list, Moves::ScrollY).is_some());
    assert!(did(&h).did_nothing_again(), "it only scrolled");
    h.settle();

    // A colour is styled and drawn, a width also laid out.
    let inner = h.ui().children(cell).next().expect("it has one");
    h.ui_mut().set_style(inner, |s| s.background(Color::BLACK));
    h.frame();
    let cost = did(&h);
    assert_eq!(cost.restyled, [inner]);
    assert_eq!(cost.recorded, [inner]);
    assert_eq!(cost.laid_out, []);
    h.ui_mut().set_style(inner, |s| s.width(px(20.0)));
    h.frame();
    let cost = did(&h);
    assert_eq!(cost.restyled, [inner]);
    assert_eq!(cost.recorded, [inner]);
    assert!(cost.laid_out.contains(&inner));
}

#[test]
fn a_strip_shows_a_motion_going_on() {
    let mut h = Harness::new();
    h.resize(Size::new(100.0, 100.0));
    let list = h.mount(
        div()
            .width(px(100.0))
            .height(px(100.0))
            .overflow(Overflow::Scroll)
            .scrollbar_width(ScrollbarWidth::None)
            .child(div().height(px(100.0)).background(Color::BLACK))
            .child(div().height(px(900.0))),
    );
    h.frame();
    h.move_to((50.0, 50.0));
    h.scroll(ScrollDelta::LineDelta(0.0, -1.0));
    h.frame();
    let strip = pixels::strip(&mut h, 4, ms(80));
    assert_eq!((strip.width, strip.height), (400, 100));
    // How much of the black is left in each frame.
    let left = [0, 1, 2, 3].map(|frame| {
        (0..100)
            .filter(|&y| strip.at(frame * 100 + 50, y)[0] == 0)
            .count()
    });
    assert_eq!(left[0], 100);
    assert!(left.is_sorted_by(|a, b| a > b), "{left:?}");
    let offset = h.ui().scroll_offset(list).expect("it scrolls");
    // It scrolls in whole pixels.
    assert_eq!(left[3], 100 - offset.y.round() as usize);
}

mod css {
    scenery_ui::css!(
        "
        .fades {
            width: 50px; height: 50px;
            background: black;
            transition: opacity 100ms linear;
        }
        .fades:hover { opacity: 0; }
        .late { transition-delay: 40ms; }
        .at-once { transition-duration: 0s; }
        .ringed { outline: 2px solid red; }

        .button {
            width: 50px; height: 50px;
            background: #000000;
            transition: background 100ms linear;
        }
        .button:hover { background: #ffffff; }
        .button:active { background: #ff0000; }

        :root { --quick: 100ms; }
        .calm { transition: opacity var(--quick) linear; }
        .calm:hover { opacity: 0; }
        .calm .inside { width: 10px; }
        @media (prefers-reduced-motion: reduce) {
            :root { --quick: 0ms; }
            .button { transition: none; }
            .calm .inside { width: 20px; }
        }

        .grows {
            width: 50px; height: 50px;
            transition: width 100ms linear;
        }
        .grows:hover { width: 100px; }

        .reddens {
            color: #000000; font-size: 10px;
            transition: color 100ms linear, font-size 100ms linear;
        }
        .reddens:hover { color: #ff0000; font-size: 20px; }
        .moves {
            transition: all 60ms ease-out;
        }
        .moves-off { transition: all 60ms linear allow-discrete; }
        @starting-style { .moves-off { opacity: 0; width: 5px; } }
        .moves-ink { transition: color 90ms, border-color 40ms 20ms; }
        .underlined {
            border: 1px solid black;
            transition: border-bottom 100ms linear;
        }
        .underlined:hover { border-color: red; }
        .bordered { border: 1px solid; padding: 0.2em; }

        .card {
            width: 50px; height: 50px;
            background: black;
            transition:
                opacity 100ms linear,
                display 100ms allow-discrete;
        }
        .card.away { display: none; opacity: 0; }
        .panel.away { display: none; }
        .appears { transition: opacity 100ms linear; }
        @starting-style {
            .appears { opacity: 0; }
            .appears.dark { opacity: 0.2; }
        }
        .slides {
            height: 50px;
            transition: width 100ms linear, visibility 100ms linear;
            @starting-style { width: 0; visibility: hidden; }
            width: 100px;
        }
        .follows { width: 2em; height: 10px; background: currentcolor; }
        "
    );
}

/// The mouse on and off a node at the window's corner.
const ON: (f64, f64) = (5.0, 5.0);
const OFF: (f64, f64) = (500.0, 500.0);

/// What `property` of `id` is moving to and has reached, as numbers.
fn moving(h: &Harness, id: NodeId, property: Property) -> (f64, f64) {
    let motion = h.ui().motion(id, Moves::Property(property));
    let motion = motion.expect("it moves");
    assert_eq!(motion.kind, MotionKind::Transition);
    (number(&motion.to), number(&motion.value))
}

fn opacity(h: &Harness, id: NodeId) -> f64 {
    h.ui().style(id).expect("it's live").opacity
}

/// The channels of `id`'s background.
fn background(h: &Harness, id: NodeId) -> [f32; 4] {
    let style = h.ui().style(id).expect("it's live");
    style.background_color.expect("it has one").components
}

fn assert_near(is: f64, should: f64) {
    assert!((is - should).abs() < 1e-4, "{is} isn't {should}");
}

/// What `h`'s last frame did, once it was asked to collect that.
fn did(h: &Harness) -> &FrameReport {
    h.ui().frame_report().expect("frames are reported")
}

/// Mounts `node` at the window's corner and frames it.
fn at_corner(node: scenery_ui::Div) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.ui_mut().report_frames(true);
    let id = h.mount(node);
    h.frame();
    (h, id)
}

#[test]
fn a_side_of_a_border_moves_without_the_others() {
    let node = div().class(css::underlined).width(px(10.0));
    let (mut h, id) = at_corner(node.height(px(10.0)));
    h.move_to(ON);
    h.frame();
    h.wait(ms(50));
    let colors = h.ui().style(id).expect("it's live").border_color;
    let red = |color: Option<Color>| {
        color.expect("it has a border").components[0]
    };
    assert_eq!(red(colors.top), 1.0);
    assert_near(red(colors.bottom).into(), 0.5);
}

#[test]
fn a_hover_moves_a_property_to_its_end_and_then_rests() {
    let (mut h, id) = at_corner(div().class(css::fades));
    assert_eq!(h.ui().next_frame(), None);
    h.move_to(ON);
    h.frame();
    let motion =
        h.ui().motion(id, Moves::Property(Property::Opacity));
    let motion = motion.expect("it fades");
    assert_eq!(motion.start, Some(h.now()));
    assert_eq!(motion.end, Some(h.now() + ms(100)));
    assert_eq!(opacity(&h, id), 1.0);
    assert_eq!(h.ui().next_frame(), Some(h.now()));

    h.wait(ms(25));
    assert_eq!(moving(&h, id, Property::Opacity), (0.0, 0.75));
    assert_eq!(opacity(&h, id), 0.75);
    h.wait(ms(75));
    assert_eq!(opacity(&h, id), 0.0);
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn a_fade_draws_nothing_again() {
    let faded = div()
        .class(css::fades)
        .class(css::ringed)
        .child(div().width(px(10.0)).height(px(10.0)));
    let (mut h, id) = at_corner(faded);
    h.move_to(ON);
    h.frame();
    assert_eq!(did(&h).restyled, [id]);
    assert_eq!(did(&h).recorded, []);
    for _ in 0..12 {
        h.wait(ms(10));
        assert!(did(&h).did_nothing_again());
    }
    assert_eq!(opacity(&h, id), 0.0);
}

#[test]
fn going_back_takes_as_long_as_it_had_gone() {
    let (mut h, id) = at_corner(div().class(css::fades));
    h.move_to(ON);
    h.frame();
    h.wait(ms(40));
    h.move_to(OFF);
    h.frame();
    let motion =
        h.ui().motion(id, Moves::Property(Property::Opacity));
    let motion = motion.expect("it fades back");
    assert_near(number(&motion.value), 0.6);
    assert_eq!(motion.end, Some(h.now() + ms(40)));
    h.wait(ms(20));
    assert_near(opacity(&h, id), 0.8);

    // And again, from there: over the 0.8 of the way that is.
    h.move_to(ON);
    h.frame();
    let motion =
        h.ui().motion(id, Moves::Property(Property::Opacity));
    let motion = motion.expect("it fades again");
    let left = motion.end.expect("it started") - h.now();
    assert_near(left.as_secs_f64(), 0.08);
    h.wait(left);
    assert_near(opacity(&h, id), 0.0);
}

#[test]
fn another_end_starts_from_what_shows() {
    let (mut h, id) = at_corner(div().class(css::button));
    h.move_to(ON);
    h.frame();
    h.wait(ms(50));
    let half = background(&h, id);
    assert!(0.1 < half[0] && half[0] < 0.9, "{half:?}");
    h.press();
    h.frame();
    assert_eq!(background(&h, id), half);
    let motion = h
        .ui()
        .motion(id, Moves::Property(Property::BackgroundColor));
    let end = motion.expect("it moves").end;
    assert_eq!(end, Some(h.now() + ms(100)));
    h.wait(ms(50));
    let now = background(&h, id);
    assert!(now[0] > half[0] && now[1] < half[1], "{now:?}");
    h.settle();
    assert_eq!(background(&h, id), [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn a_delay_waits_without_frames() {
    let late = div().class(css::fades).class(css::late);
    let (mut h, id) = at_corner(late);
    h.move_to(ON);
    h.frame();
    let begins = h.now() + ms(40);
    assert_eq!(h.ui().next_frame(), Some(begins));
    h.wait(ms(30));
    assert_eq!(opacity(&h, id), 1.0);
    assert_eq!(h.ui().next_frame(), Some(begins));
    h.wait(ms(10));
    assert_eq!(h.ui().next_frame(), Some(h.now()));
    h.wait(ms(50));
    assert_near(opacity(&h, id), 0.5);
}

#[test]
fn a_duration_of_none_starts_nothing() {
    let at_once = div().class(css::fades).class(css::at_once);
    let (mut h, id) = at_corner(at_once);
    h.move_to(ON);
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(opacity(&h, id), 0.0);
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn a_transition_set_from_code_goes_by_the_new_style() {
    let (mut h, id) =
        at_corner(div().width(px(10.0)).height(px(10.0)));
    // Set along with what it moves, it moves it.
    let fades = Transition::new(Property::Opacity, style_ms(100.0))
        .easing(Easing::LINEAR);
    h.ui_mut()
        .set_style(id, |s| s.opacity(0.0).transition([fades]));
    h.frame();
    h.wait(ms(50));
    assert_near(opacity(&h, id), 0.5);
    // Taken away, it stops there.
    h.ui_mut().set_style(id, |s| s.transition([]));
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(opacity(&h, id), 0.0);
}

#[test]
fn what_was_not_there_has_nothing_to_move_from() {
    let hidden = div().class(css::fades).display(Display::None);
    let (mut h, id) = at_corner(hidden);
    let show = |h: &mut Harness, display, opacity| {
        h.ui_mut()
            .set_style(id, |s| s.display(display).opacity(opacity));
        h.frame();
        h.ui().motions().count()
    };
    assert_eq!(show(&mut h, Display::Block, 0.5), 0);
    assert_eq!(show(&mut h, Display::Block, 1.0), 1);
    // Gone, nor does it go on.
    assert_eq!(show(&mut h, Display::None, 1.0), 0);
    assert_eq!(show(&mut h, Display::Block, 0.5), 0);
    assert_eq!(show(&mut h, Display::Block, 1.0), 1);
    h.ui_mut().remove(id).expect("it's live");
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn a_width_lays_out_on_its_way() {
    let (mut h, id) = at_corner(div().class(css::grows));
    h.move_to(ON);
    h.frame();
    assert_eq!(h.rect(id).width(), 50.0);
    h.wait(ms(50));
    assert_near(h.rect(id).width(), 75.0);
    assert!(did(&h).laid_out.contains(&id));
    h.wait(ms(50));
    assert_eq!(h.rect(id).width(), 100.0);
    h.wait(ms(10));
    assert!(did(&h).did_nothing_again());
}

/// Each frame's place is another calculation in the same property.
#[test]
fn a_place_between_a_percentage_and_pixels_moves_on_its_way() {
    let moves = Transition::new(Property::Left, style_ms(100.0));
    let (mut h, id) = at_corner(
        div()
            .absolute()
            .width(px(10.0))
            .height(px(10.0))
            .left(pct(0.0) + px(10.0))
            .transition([moves.easing(Easing::LINEAR)]),
    );
    let whole = h.rect(h.root()).width();
    h.ui_mut().set_style(id, |s| s.left(pct(100.0) + px(-10.0)));
    h.frame();
    // Not by halves: in the middle it is a percentage alone.
    for fifth in 1..=5 {
        h.wait(ms(20));
        let moved = f64::from(fifth) / 5.0 * (whole - 20.0);
        assert_near(h.rect(id).x0, 10.0 + moved);
    }
}

#[test]
fn what_is_in_a_node_follows_what_it_shows() {
    let parent = div()
        .class(css::reddens)
        .child(div().class(css::follows))
        .child("words");
    let (mut h, id) = at_corner(parent);
    let follows = h.ui().children(id).next().expect("it has one");
    assert_eq!(h.rect(follows).width(), 20.0);
    h.move_to(ON);
    h.frame();
    assert_eq!(h.rect(follows).width(), 20.0);
    h.wait(ms(50));
    assert_near(h.rect(follows).width(), 30.0);
    let text = h.ui().text_style(follows).expect("it's live");
    assert_near(text.font_size, 15.0);
    let color = text.color;
    assert!(0.1 < color.components[0] && color.components[0] < 0.9);
    assert_eq!(background(&h, follows), color.components);
    h.settle();
    assert_eq!(h.rect(follows).width(), 40.0);
    assert_eq!(background(&h, follows), [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn what_moves_itself_follows_what_it_is_in_to_the_end() {
    let slow = Transition::new(Property::Opacity, style_ms(300.0));
    let inner = div().transition([slow]).child("words");
    let (mut h, id) =
        at_corner(div().class(css::reddens).child(inner));
    let inner = h.ui().children(id).next().expect("it has one");
    let red = |h: &Harness| {
        let text = h.ui().text_style(inner).expect("it's live");
        text.color.components[0]
    };
    for stops_early in [false, true] {
        h.move_to(ON);
        h.ui_mut().set_style(inner, |s| s.opacity(0.0));
        h.frame();
        h.wait(ms(50));
        assert!(0.1 < red(&h) && red(&h) < 0.9);
        if stops_early {
            h.ui_mut().set_style(id, |s| s.transition([]));
        }
        h.wait(ms(50));
        assert_eq!(red(&h), 1.0);
        assert_eq!(h.ui().motions().count(), 1);
        h.settle();
        assert_eq!(red(&h), 1.0);
        h.move_to(OFF);
        h.ui_mut().set_style(inner, |s| s.opacity(1.0));
        h.settle();
    }
}

#[test]
fn the_middle_of_a_fade_is_half_as_strong() {
    let faded = div().class(css::fades).class(css::ringed);
    let (mut h, _) = at_corner(div().padding(px(10.0)).child(faded));
    h.move_to((30.0, 30.0));
    h.frame();
    h.wait(ms(50));
    let middle = pixels::draw(&h);
    let near = |is: [u8; 4], should: [u8; 4]| {
        assert!(
            is.iter().zip(should).all(|(a, b)| a.abs_diff(b) <= 1),
            "{is:?} isn't {should:?}"
        );
    };
    near(middle.at(35, 35), [128, 128, 128, 255]);
    // Its outline, around it, fades with it.
    near(middle.at(9, 35), [255, 128, 128, 255]);
    near(middle.at(5, 35), [255, 255, 255, 255]);
}

/// Numbers that look random, the same each run.
struct Random(u32);

impl Random {
    fn below(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525);
        self.0 = self.0.wrapping_add(1_013_904_223);
        (self.0 >> 16) % end
    }
}

/// Nodes in each other, three to a node, `deep` deep.
fn nested(
    deep: u32,
    moves: bool,
    random: &mut Random,
) -> scenery_ui::Div {
    let mut node = div();
    if random.below(2) == 0 {
        node = node.class(css::bordered);
    }
    let class = random.below(4);
    if moves && class < 3 {
        let classes = [css::moves, css::moves_ink, css::moves_off];
        node = node.class(classes[class as usize]);
    }
    if deep == 0 {
        return node.child("words");
    }
    for _ in 0..3 {
        node = node.child(nested(deep - 1, moves, random));
    }
    node
}

/// Every node below `id`, and it.
fn all_in(h: &Harness, id: NodeId) -> Vec<NodeId> {
    let mut all = vec![id];
    let mut at = 0;
    while at < all.len() {
        all.extend(h.ui().children(all[at]));
        at += 1;
    }
    all
}

/// Sets something of `id` to something, both as `random` has it.
fn change(h: &mut Harness, id: NodeId, random: &mut Random) {
    let what = random.below(8);
    let step = random.below(4);
    let color = [Color::BLACK, Color::WHITE][(step % 2) as usize]
        .with_alpha(0.25 * step as f32);
    let size = 10.0 + 4.0 * f64::from(step);
    h.ui_mut().set_style(id, |s| match what {
        0 => s.color(color),
        1 => s.font_size(px(size)),
        2 => s.background(color),
        3 => s.opacity(0.25 * f64::from(step)),
        4 => s.width(px(10.0 * size)),
        5 => s.display(
            [Display::Block, Display::None][usize::from(step == 0)],
        ),
        6 => s.translate((px(size), pct(-size))),
        _ => s.border_radius(px(size)),
    });
}

#[test]
fn whatever_moved_comes_to_rest_as_if_it_had_not() {
    let mut moved = 0;
    for seed in 0..200 {
        let [mut moving, mut still] = [true, false].map(|moves| {
            let mut h = Harness::new();
            let top = nested(3, moves, &mut Random(seed));
            let top = h.mount(top);
            h.frame();
            (h, top)
        });
        let nodes = [&moving, &still].map(|(h, top)| all_in(h, *top));
        let mut random = Random(seed + 1000);
        for _ in 0..12 {
            for _ in 0..=random.below(3) {
                let at = random.below(nodes[0].len() as u32) as usize;
                let seed = random.below(1 << 16);
                change(
                    &mut moving.0,
                    nodes[0][at],
                    &mut Random(seed),
                );
                change(&mut still.0, nodes[1][at], &mut Random(seed));
            }
            still.0.frame();
            moving.0.frame();
            moved += moving.0.ui().motions().count();
            moving.0.wait(ms(random.below(80).into()));
        }
        moving.0.settle();
        assert_eq!(moving.0.ui().motions().count(), 0);
        for (&a, &b) in nodes[0].iter().zip(&nodes[1]) {
            assert_eq!(moving.0.rect(a), still.0.rect(b), "{seed}");
            assert_eq!(
                moving.0.ui().text_style(a),
                still.0.ui().text_style(b),
                "{seed}"
            );
            let background = |h: &Harness, id| {
                h.ui()
                    .style(id)
                    .map(|s| (s.background_color, s.opacity))
            };
            assert_eq!(
                background(&moving.0, a),
                background(&still.0, b),
                "{seed}"
            );
        }
        let [a, b] = [&moving.0, &still.0].map(pixels::draw);
        assert!(a.rgba == b.rgba, "drawn apart with seed {seed}");
    }
    assert!(moved > 1000, "only {moved} moved");
}

#[test]
fn a_stylesheet_answers_a_wish_for_less_motion() {
    let mut h = Harness::new();
    h.ui_mut().add_stylesheet(&css::STYLESHEET);
    let calm = div()
        .class(css::calm)
        .height(px(50.0))
        .child(div().class(css::inside).height(px(5.0)));
    let calm = h.mount(calm);
    let button = h.mount(div().class(css::button));
    h.frame();
    let inside = h.ui().children(calm).next().expect("it has one");
    let motions = |h: &Harness| h.ui().motions().count();

    h.move_to((5.0, 55.0));
    h.frame();
    h.wait(ms(50));
    assert_eq!(motions(&h), 1);
    // Asked for while one runs, it goes to its end.
    h.ui_mut().set_reduced_motion(true);
    assert!(h.ui().reduced_motion());
    assert_eq!(h.ui().next_frame(), Some(h.now()));
    h.frame();
    assert_eq!(motions(&h), 0);
    assert_eq!(background(&h, button), [1.0; 4]);
    assert_eq!(h.rect(inside).width(), 20.0);
    // By a variable, too.
    h.move_to(ON);
    h.frame();
    assert_eq!((motions(&h), opacity(&h, calm)), (0, 0.0));

    // Told again, nothing is to do.
    h.ui_mut().set_reduced_motion(true);
    assert_eq!(h.ui().next_frame(), None);
    h.ui_mut().set_reduced_motion(false);
    h.move_to((5.0, 55.0));
    h.frame();
    assert_eq!(motions(&h), 2);
    assert_eq!(h.rect(inside).width(), 10.0);
}

mod schemes {
    scenery_ui::css!(
        ":root { --ink: white; }
         .fixed { background: white; }
         .rule { background: white; }
         .follows { background: var(--ink); }
         @media (prefers-color-scheme: dark) {
            :root { --ink: black; }
            .rule { background: black; }
         }"
    );
}

#[test]
fn stylesheets_follow_the_colours_the_user_prefers() {
    let mut h = Harness::new();
    h.ui_mut().add_stylesheet(&schemes::STYLESHEET);
    let ids = [schemes::fixed, schemes::follows, schemes::rule]
        .map(|class| h.mount(div().class(class).height(px(5.0))));
    let shown = |h: &mut Harness| {
        h.frame();
        ids.map(|id| background(h, id))
    };
    let (white, black) = ([1.0; 4], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(h.ui().color_scheme(), ColorScheme::Light);
    assert_eq!(shown(&mut h), [white, white, white]);
    h.ui_mut().set_color_scheme(ColorScheme::Dark);
    assert_eq!(shown(&mut h), [white, black, black]);
    // Told again, nothing is to do.
    h.ui_mut().set_color_scheme(ColorScheme::Dark);
    assert_eq!(h.ui().next_frame(), None);
    h.ui_mut().set_color_scheme(ColorScheme::Light);
    assert_eq!(shown(&mut h), [white, white, white]);
}

#[test]
fn changes_can_skip_their_transitions_for_a_frame() {
    let (mut h, id) = at_corner(div().class(css::button));
    h.move_to(ON);
    h.frame();
    h.wait(ms(50));
    // One on its way is overtaken, too.
    h.press();
    h.ui_mut().skip_transitions();
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(background(&h, id), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(h.ui().next_frame(), None);
    // Only for that frame.
    h.release();
    h.frame();
    assert_eq!(h.ui().motions().count(), 1);
}

/// A box that takes 100 ms to show or hide, after `delay`, and one in it
/// that says nothing of it.
fn hiding(h: &mut Harness, delay: f64) -> (NodeId, NodeId) {
    let inner = div()
        .width(px(20.0))
        .height(px(20.0))
        .background(Color::BLACK);
    let outer = h.mount(
        div()
            .width(px(20.0))
            .height(px(20.0))
            .transition([Transition::new(
                Property::Visibility,
                style_ms(100.0),
            )
            .delay(style_ms(delay))])
            .child(inner),
    );
    h.frame();
    let inner = h.ui().children(outer).next().expect("its child");
    (outer, inner)
}

fn show(h: &mut Harness, id: NodeId, visibility: Visibility) {
    h.ui_mut().set_style(id, |s| s.visibility(visibility));
    h.frame();
}

/// Whether the box inside draws, checking that the pointer agrees.
fn shows(h: &mut Harness, inner: NodeId) -> bool {
    let hovered = h.move_to((10.0, 10.0)).target == Some(inner);
    let draws = !h.paint().is_empty();
    assert_eq!(hovered, draws, "what is drawn is what is found");
    draws
}

#[test]
fn what_hides_shows_until_its_transition_ends() {
    use Visibility::{Hidden, Visible};
    let mut h = Harness::new();
    let (outer, inner) = hiding(&mut h, 0.0);
    show(&mut h, outer, Hidden);
    h.wait(ms(90));
    assert!(shows(&mut h, inner));
    // Another change of its style on the way changes nothing of it.
    h.ui_mut().set_style(outer, |s| s.opacity(0.5));
    h.ui_mut().set_style(outer, |s| s.color(Color::WHITE));
    h.frame();
    assert!(shows(&mut h, inner));
    h.wait(ms(10));
    assert!(!shows(&mut h, inner));
    assert_eq!(h.ui().next_frame(), None);

    // It shows from the start of the way back.
    show(&mut h, outer, Visible);
    h.wait(ms(1));
    assert!(shows(&mut h, inner));
    h.settle();
    assert!(shows(&mut h, inner));

    // Turned on the way, it never stops showing.
    show(&mut h, outer, Hidden);
    h.wait(ms(50));
    show(&mut h, outer, Visible);
    for _ in 0..30 {
        h.wait(ms(10));
        assert!(shows(&mut h, inner));
    }
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn showing_waits_for_its_delay() {
    use Visibility::{Hidden, Visible};
    let mut h = Harness::new();
    let (outer, inner) = hiding(&mut h, 200.0);
    show(&mut h, outer, Hidden);
    h.wait(ms(290));
    assert!(shows(&mut h, inner));
    h.wait(ms(10));
    assert!(!shows(&mut h, inner));
    show(&mut h, outer, Visible);
    h.wait(ms(190));
    assert!(!shows(&mut h, inner));
    h.wait(ms(20));
    assert!(shows(&mut h, inner));
}

#[test]
fn hiding_is_at_once_without_a_transition_or_once_gone() {
    use Visibility::{Hidden, Visible};
    let mut h = Harness::new();
    let (outer, inner) = hiding(&mut h, 0.0);
    h.ui_mut().skip_transitions();
    show(&mut h, outer, Hidden);
    assert!(!shows(&mut h, inner));
    assert_eq!(h.ui().next_frame(), None);

    show(&mut h, outer, Visible);
    h.settle();
    show(&mut h, outer, Hidden);
    h.ui_mut().set_style(outer, |s| s.display(Display::None));
    h.settle();
    h.ui_mut().set_style(outer, |s| s.display(Display::Block));
    h.settle();
    assert!(!shows(&mut h, inner));
}

/// Whether `id` takes any room.
fn is_there(h: &Harness, id: NodeId) -> bool {
    h.rect(id).height() > 0.0
}

fn set_away(h: &mut Harness, id: NodeId, away: bool) {
    h.ui_mut().set_class(id, css::away, away);
    h.frame();
}

#[test]
fn what_goes_away_stays_until_its_transition_ends() {
    let (mut h, id) = at_corner(div().class(css::card));
    set_away(&mut h, id, true);
    let display = Moves::Property(Property::Display);
    let motion = h.ui().motion(id, display).expect("it's held");
    assert_eq!(motion.from, AnimatedValue::Display(Display::Block));
    assert_eq!(motion.to, AnimatedValue::Display(Display::None));
    assert_eq!(motion.value, motion.from);
    h.wait(ms(50));
    assert_near(opacity(&h, id), 0.5);
    assert!(is_there(&h, id));
    // A change of something else on the way leaves it be.
    h.ui_mut().set_style(id, |s| s.color(Color::WHITE));
    h.ui_mut().set_style(id, |s| s.padding(px(1.0)));
    h.wait(ms(40));
    assert!(is_there(&h, id));
    assert_eq!(h.move_to(ON).target, Some(id));
    h.wait(ms(10));
    assert!(!is_there(&h, id));
    assert_ne!(h.move_to(ON).target, Some(id));
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(h.ui().next_frame(), None);

    // With no starting style, it is back at once.
    set_away(&mut h, id, false);
    assert!(is_there(&h, id));
    assert_eq!(h.ui().motions().count(), 0);
    assert_eq!(opacity(&h, id), 1.0);
}

#[test]
fn coming_back_on_the_way_turns_round() {
    let card = div().class(css::card).class(css::appears);
    let (mut h, id) = at_corner(card);
    h.settle();
    h.ui_mut().set_style(id, |s| {
        s.transition([
            Transition::new(Property::Opacity, style_ms(100.0))
                .easing(Easing::LINEAR),
            Transition::new(Property::Display, style_ms(100.0))
                .allow_discrete(),
        ])
    });
    set_away(&mut h, id, true);
    h.wait(ms(40));
    // From what shows, not from its starting style.
    set_away(&mut h, id, false);
    assert_near(opacity(&h, id), 0.6);
    assert_eq!(h.ui().motions().count(), 1);
    h.wait(ms(40));
    assert_near(opacity(&h, id), 1.0);
    assert!(is_there(&h, id));
    assert_eq!(h.ui().next_frame(), None);
}

#[test]
fn going_away_is_at_once_unless_it_is_allowed_to_wait() {
    // `all` lists it, but not as one that may.
    let (mut h, id) = at_corner(div().class(css::card).transition([
        Transition::new(
            scenery_ui::style::Properties::ALL,
            style_ms(100.0),
        ),
    ]));
    set_away(&mut h, id, true);
    assert!(!is_there(&h, id));
    assert_eq!(h.ui().motions().count(), 0);

    let (mut h, id) = at_corner(div().class(css::card));
    h.ui_mut().skip_transitions();
    set_away(&mut h, id, true);
    assert!(!is_there(&h, id));
    assert_eq!(h.ui().next_frame(), None);

    // Taken away on the way, as with other transitions.
    let (mut h, id) = at_corner(div().class(css::card));
    set_away(&mut h, id, true);
    h.wait(ms(50));
    assert!(is_there(&h, id));
    h.ui_mut().set_style(id, |s| s.transition([]));
    h.frame();
    assert!(!is_there(&h, id));
    assert_eq!(h.ui().motions().count(), 0);
}

#[test]
fn a_node_appears_from_its_starting_style() {
    let mut h = Harness::new();
    let id = h.mount(div().class(css::card).class(css::appears));
    h.frame();
    assert_eq!(moving(&h, id, Property::Opacity), (1.0, 0.0));
    assert_eq!(opacity(&h, id), 0.0);
    h.wait(ms(50));
    assert_near(opacity(&h, id), 0.5);
    h.settle();
    // Once there, no other change starts from it.
    h.ui_mut().set_class(id, css::dark, true);
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);

    // The more specific rule wins, and what is set in Rust over both.
    set_away(&mut h, id, true);
    h.settle();
    set_away(&mut h, id, false);
    assert_near(opacity(&h, id), 0.2);
    let set = div().class(css::appears).opacity(0.7);
    let set = h.mount(set);
    h.frame();
    assert_eq!(opacity(&h, set), 0.7);

    // Nor when they are skipped.
    let id = h.mount(div().class(css::appears));
    h.ui_mut().skip_transitions();
    h.frame();
    assert_eq!(opacity(&h, id), 1.0);
}

#[test]
fn a_starting_style_moves_lengths_and_visibility() {
    let mut h = Harness::new();
    let id = h.mount(div().class(css::slides));
    h.frame();
    assert_eq!(h.rect(id).width(), 0.0);
    let motion =
        h.ui().motion(id, Moves::Property(Property::Visibility));
    let motion = motion.expect("it shows from hidden");
    assert_eq!(
        motion.value,
        AnimatedValue::Visibility(Visibility::Hidden)
    );
    h.wait(ms(50));
    assert_near(h.rect(id).width(), 50.0);
    assert_eq!(h.move_to(ON).target, Some(id));
    h.settle();
    assert_eq!(h.rect(id).width(), 100.0);
}

#[test]
fn what_is_in_a_node_that_opens_appears_with_it() {
    let mut h = Harness::new();
    let inner = div().class(css::appears).height(px(5.0));
    let closed = div()
        .class(css::panel)
        .class(css::away)
        .child(div().class(css::appears).height(px(5.0)));
    let panel = h.mount(
        div()
            .class(css::panel)
            .class(css::away)
            .child(div().child(inner))
            .child(closed),
    );
    h.frame();
    assert_eq!(h.ui().motions().count(), 0);
    let nodes = all_in(&h, panel);
    let (inner, closed) = (nodes[3], nodes[2]);

    set_away(&mut h, panel, false);
    assert_eq!(opacity(&h, inner), 0.0);
    // Not what is still away in it.
    assert_eq!(h.ui().motions().count(), 1);
    h.wait(ms(50));
    assert_near(opacity(&h, inner), 0.5);
    h.settle();
    set_away(&mut h, closed, false);
    assert_eq!(h.ui().motions().count(), 1);
    assert_eq!(opacity(&h, inner), 1.0);
    h.settle();

    // Closed from its own style, too, which changes nothing else.
    for display in [Display::None, Display::Block] {
        h.ui_mut().set_style(panel, |s| s.display(display));
        h.frame();
    }
    assert_eq!(h.ui().motions().count(), 2);
    assert_eq!(opacity(&h, inner), 0.0);
}
