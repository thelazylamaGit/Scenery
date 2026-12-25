//! Stylesheets through the public API: what each selector picks, what
//! wins, and which nodes a change styles again.

use kurbo::Size;
use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Class, Dimension, Display, Styled, px};
use scenery_ui::{
    Div, Flags, NodeBuilder, NodeId, ParentBuilder, div,
};

mod list {
    scenery_ui::include_css!("list.css");
}

mod order {
    scenery_ui::css!(
        "
        .a { background: red; }
        .b { background: blue; }
        .a.b:hover { background: white; }
        .a { width: 1px; }
        .a { width: 2px; }
        "
    );
}

mod theme {
    scenery_ui::css!(
        "
        :root { --card: red; --line: var(--card); }
        .light { --card: white; }
        .card { background: var(--card); color: var(--line); }
        "
    );
}

/// A value of every type a property takes, as each is written in Rust in
/// its own way.
mod every {
    scenery_ui::css!(
        "
        .kind {
            display: flex; position: relative; top: 1px; left: 10%;
            right: auto; z-index: 2; flex-direction: column;
            flex-wrap: wrap; align-items: center; align-self: end;
            justify-content: space-between; flex: 1; width: 2em;
            margin: 1rem; padding: var(--a, 2px); overflow: hidden;
            text-overflow: ellipsis; visibility: visible;
            pointer-events: none; cursor: ew-resize; opacity: 50%;
            box-shadow: inset 0 1px 2px 3px #123, 0 0 var(--b) red,
                1px 1px var(--c);
            outline: 1px solid currentcolor; background: #1234;
            color: var(--ink); font-family: 'Fira Code';
            font-size: 12px; font-weight: bold; font-style: italic;
            line-height: 1.5; letter-spacing: -0.5px;
            font-variant-numeric: tabular-nums; text-align: center;
            white-space: nowrap; border-color: inherit;
            --b: 4px; --c: blue; --d: 1.5; --e: var(--b);
        }
        .kind:hover { box-shadow: none; cursor: none; }
        "
    );
}

/// Another sheet with a class of the same name.
mod other {
    scenery_ui::css!(".a { background: black; }");
}

/// Classes whose names mean something else in Rust.
mod awkward {
    scenery_ui::css!(
        "
        .type { width: 1px; }
        .self { width: 2px; }
        .None, .Some { background: var(--a, red); }
        "
    );
}

/// Rules in layers, and one in none.
mod layered {
    scenery_ui::css!(
        "
        @layer base, look;
        @layer look { .a { background: blue; } }
        @layer base { .a.a.a:first-child { background: red; } }
        @layer base { .a { width: 1px; } }
        .a { width: 2px; }
        .own { background: white; }
        "
    );
}

mod lists {
    scenery_ui::css!(
        "
        .button { width: 20px; height: 20px; }
        .button:hover:not(:disabled, .busy) { background: blue; }
        .row:not(.shut) > .button:is(.a, .b) { width: 40px; }
        "
    );
}

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

fn child(h: &Harness, of: NodeId, at: usize) -> NodeId {
    h.ui().children(of).nth(at).expect("it has that many")
}

fn background(h: &Harness, id: NodeId) -> Option<Color> {
    h.ui().style(id).expect("a live node").background_color
}

fn radius(h: &Harness, id: NodeId) -> f64 {
    let style = h.ui().style(id).expect("a live node");
    style.border_radius.top_left
}

fn restyles(h: &Harness, id: NodeId) -> bool {
    h.ui()
        .flags(id)
        .expect("a live node")
        .contains(Flags::STYLE)
}

fn item() -> Div {
    div().class(list::item).child(div().class(list::delete))
}

/// A list of `count` items, after its first frame.
fn items(count: usize) -> (Harness, NodeId) {
    let mut h = Harness::new();
    let items = (0..count).map(|_| item());
    let list = h.mount(div().class(list::list).children(items));
    h.frame();
    (h, list)
}

#[test]
fn classes_can_be_named_as_rust_keywords_are() {
    let mut h = Harness::new();
    let node = h.mount(div().class(awkward::r#type));
    let other = h.mount(div().class(awkward::self_));
    let red = h.mount(div().class(awkward::None));
    h.frame();
    let width =
        |id| h.ui().style(id).expect("a live node").width.clone();
    assert_eq!(width(node), Dimension::Px(1.0));
    assert_eq!(width(other), Dimension::Px(2.0));
    assert_eq!(background(&h, red), Some(RED));
}

#[test]
fn values_of_every_type_can_be_compiled() {
    let mut h = Harness::new();
    let node = h.mount(div().class(every::kind));
    h.frame();
    let style = h.ui().style(node).expect("a live node");
    let shadows = style.box_shadow.as_deref().expect("it has some");
    assert_eq!(shadows.len(), 3);
    assert_eq!((shadows[1].blur, shadows[1].color), (4.0, RED));
    assert_eq!((shadows[2].blur, shadows[2].color), (0.0, BLUE));
    let text = h.ui().text_style(node).expect("a live node");
    assert_eq!(&*text.font_family, "\"Fira Code\"");
}

#[test]
fn a_class_is_its_rules() {
    let (h, list) = items(2);
    assert_eq!(h.ui().style(list).unwrap().display, Display::Flex);
    assert_eq!(h.rect(child(&h, list, 1)).y0, 11.0);
    assert_eq!(background(&h, child(&h, list, 0)), Some(RED));
    assert_eq!(format!("{:?}", list::delete), ".delete");
}

#[test]
fn a_class_given_later_restyles_only_its_node() {
    let (mut h, list) = items(3);
    let (a, b) = (child(&h, list, 0), child(&h, list, 1));
    assert!(h.ui_mut().set_class(b, list::selected, true));
    assert!(restyles(&h, b) && !restyles(&h, a));
    h.frame();
    assert_eq!(background(&h, b), Some(BLUE));
    h.ui_mut().set_class(b, list::selected, false);
    h.frame();
    assert_eq!(background(&h, b), Some(RED));
}

#[test]
fn a_child_selector_looks_no_further() {
    let mut h = Harness::new();
    let selected = || item().class(list::selected);
    let list = h.mount(
        div()
            .class(list::list)
            .child(selected())
            .child(div().child(selected())),
    );
    h.frame();
    let deeper = child(&h, child(&h, list, 1), 0);
    assert_eq!(background(&h, child(&h, list, 0)), Some(BLUE));
    assert_eq!(background(&h, deeper), Some(RED));
}

#[test]
fn hovering_a_node_restyles_what_a_rule_names_in_it() {
    let (mut h, list) = items(2);
    let (a, b) = (child(&h, list, 0), child(&h, list, 1));
    let (delete_a, delete_b) = (child(&h, a, 0), child(&h, b, 0));
    h.move_to((50.0, 5.0));
    assert!(restyles(&h, delete_a));
    assert!(!restyles(&h, a), "it has no `:hover` rule of its own");
    assert!(!restyles(&h, delete_b));
    h.frame();
    assert_eq!(background(&h, delete_a), Some(Color::WHITE));
    assert_eq!(background(&h, delete_b), None);
    h.move_to((50.0, 16.0));
    h.frame();
    assert_eq!(background(&h, delete_a), None);
    assert_eq!(background(&h, delete_b), Some(Color::WHITE));
}

#[test]
fn first_and_last_follow_the_children() {
    let (mut h, list) = items(3);
    let nodes: Vec<_> = h.ui().children(list).collect();
    let [a, b, c] = nodes[..] else {
        panic!("three items");
    };
    let rounded = |h: &Harness| {
        [a, b, c].map(|id| h.ui().contains(id) && radius(h, id) > 0.0)
    };
    assert_eq!(rounded(&h), [true, false, true]);

    let d = h.ui_mut().mount(list, item()).unwrap();
    assert!(!restyles(&h, a) && !restyles(&h, b));
    h.frame();
    assert_eq!(rounded(&h), [true, false, false]);
    assert_eq!(radius(&h, d), 4.0);

    h.ui_mut().insert_before(a, d).unwrap();
    h.frame();
    assert_eq!(rounded(&h), [false, false, true]);

    h.ui_mut().remove(d).unwrap();
    h.ui_mut().remove(c).unwrap();
    h.frame();
    assert_eq!(rounded(&h), [true, true, false]);
}

#[test]
fn the_more_specific_wins_then_the_later() {
    let mut h = Harness::new();
    let both = h.mount(
        div()
            .class([order::b, order::a])
            .height(px(10.0))
            .min_width(px(10.0)),
    );
    h.frame();
    assert_eq!(
        background(&h, both),
        Some(BLUE),
        "later in the sheet"
    );
    let width = &h.ui().style(both).unwrap().width;
    assert_eq!(*width, scenery_ui::style::Dimension::Px(2.0));
    h.move_to((5.0, 5.0));
    h.frame();
    assert_eq!(background(&h, both), Some(Color::WHITE));
    h.ui_mut().set_style(both, |s| s.background(RED));
    h.frame();
    assert_eq!(
        background(&h, both),
        Some(RED),
        "Rust beats any rule"
    );
}

#[test]
fn between_sheets_the_class_given_later_wins() {
    let mut h = Harness::new();
    let of = |classes: [Class; 2]| div().class(classes);
    let ab = h.mount(of([order::a, other::a]));
    let ba = h.mount(of([other::a, order::a]));
    h.frame();
    assert_ne!(order::a, other::a);
    assert_eq!(background(&h, ab), Some(Color::BLACK));
    assert_eq!(background(&h, ba), Some(RED));
}

#[test]
fn rules_in_no_layer_go_over_all_that_are() {
    let mut h = Harness::new();
    let both = |a: Class, b: Class| div().class([a, b]);
    let a = h.mount(div().class(layered::a));
    // Whichever class was given first.
    let own = h.mount(both(order::a, layered::a));
    let other = h.mount(both(layered::a, order::a));
    h.frame();
    assert_eq!(background(&h, a), Some(BLUE), "the later layer");
    let width = |h: &Harness, id| h.rect(id).width();
    assert_eq!(width(&h, a), 2.0);
    assert_eq!(background(&h, own), Some(RED));
    assert_eq!(background(&h, other), Some(RED));
}

#[test]
fn between_sheets_layers_go_by_the_class_given_later() {
    mod more {
        scenery_ui::css!(
            "@layer first { .b { background: black; } }"
        );
    }
    let mut h = Harness::new();
    let given = |classes: [Class; 2]| div().class(classes);
    let last = h.mount(given([layered::a, more::b]));
    let first = h.mount(given([more::b, layered::a]));
    h.frame();
    assert_eq!(background(&h, last), Some(Color::BLACK));
    assert_eq!(background(&h, first), Some(BLUE));
}

#[test]
fn what_a_node_must_not_be_is_followed() {
    let mut h = Harness::new();
    let button = || div().class([lists::button, lists::a]);
    let row = h.mount(div().class(lists::row).child(button()));
    let button = child(&h, row, 0);
    h.frame();
    assert_eq!(h.rect(button).width(), 40.0);
    h.ui_mut().set_class(row, lists::shut, true);
    h.frame();
    assert_eq!(h.rect(button).width(), 20.0);
    h.ui_mut().set_class(row, lists::shut, false);
    h.ui_mut().set_class(button, lists::a, false);
    h.frame();
    assert_eq!(h.rect(button).width(), 20.0);

    h.move_to((5.0, 5.0));
    h.frame();
    assert_eq!(background(&h, button), Some(BLUE));
    h.ui_mut().set_class(button, lists::busy, true);
    h.frame();
    assert_eq!(background(&h, button), None);
    h.ui_mut().set_class(button, lists::busy, false);
    h.ui_mut().set_disabled(button, true);
    h.frame();
    assert_eq!(background(&h, button), None);
}

#[test]
fn a_theme_is_the_roots_rules_and_a_class() {
    let mut h = Harness::new();
    let card = h.mount(div().class(theme::card));
    h.frame();
    assert_eq!(background(&h, card), None, "not added yet");
    h.ui_mut().add_stylesheet(&theme::STYLESHEET);
    h.frame();
    assert_eq!(background(&h, card), Some(RED));
    assert_eq!(h.ui().text_style(card).unwrap().color, RED);
    let root = h.root();
    h.ui_mut().set_class(root, theme::light, true);
    h.frame();
    assert_eq!(background(&h, card), Some(Color::WHITE));
}

#[test]
fn media_follows_the_windows_width() {
    let (mut h, list) = items(1);
    let delete = child(&h, child(&h, list, 0), 0);
    let display = |h: &Harness| h.ui().style(delete).unwrap().display;
    assert_eq!(display(&h), Display::Block);
    h.resize(Size::new(400.0, 300.0));
    assert!(!restyles(&h, delete), "the same rules hold");
    h.frame();
    h.resize(Size::new(300.0, 300.0));
    h.frame();
    assert_eq!(display(&h), Display::None);
    h.resize(Size::new(301.0, 300.0));
    h.frame();
    assert_eq!(display(&h), Display::Block);
}

#[test]
fn moving_a_node_changes_what_it_is_in() {
    let (mut h, list) = items(1);
    let outside = h.mount(
        div().child(div().child(item().class(list::selected))),
    );
    h.frame();
    let moved = child(&h, outside, 0);
    let selected = child(&h, moved, 0);
    assert_eq!(background(&h, selected), Some(RED));
    h.ui_mut().append(list, selected).unwrap();
    h.frame();
    assert_eq!(background(&h, selected), Some(BLUE));
    let delete = child(&h, selected, 0);
    h.ui_mut().append(moved, delete).unwrap();
    h.frame();
    let width = &h.ui().style(delete).unwrap().width;
    assert_eq!(*width, scenery_ui::style::Dimension::Auto);
}

/// Hot reload must find it from wherever the program runs.
#[cfg(feature = "hot-reload")]
#[test]
fn a_sheet_from_a_file_knows_where_it_is() {
    let file = list::STYLESHEET.file().expect("it is from a file");
    let file = std::path::Path::new(file);
    assert!(file.is_absolute() && file.ends_with("tests/list.css"));
    assert!(file.exists());
    assert_eq!(order::STYLESHEET.file(), None);
}
