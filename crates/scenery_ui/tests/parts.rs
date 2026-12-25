//! Components' parts and states of their own: which nodes `::part()`,
//! the pseudo-elements for controls and `:state()` reach, and what
//! styles them again.

use peniko::Color;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Part, Styled, px};
use scenery_ui::{
    Div, Flags, NodeBuilder, NodeId, NodeRef, ParentBuilder,
    RwSignal, div,
};

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

/// The component's own sheet.
mod library {
    scenery_ui::css!(
        "
        @layer {
            .slider { width: 100px; height: 20px; }
            .slider::slider-thumb { width: 10px; height: 10px; }
            .slider:hover::slider-track { opacity: 0.5; }
        }
        .label { background: black; }
        "
    );
}

/// An application's, which knows only the component's root.
mod app {
    scenery_ui::css!(
        "
        .volume::slider-thumb { background: red; }
        .volume::slider-thumb(2) { background: blue; }
        .volume::slider-thumb(2):hover { background: white; }
        .volume::slider-segment(*) { background: red; }
        .volume::part(label) { background: red; }
        .volume::part(label):state(active) { background: blue; }
        .volume:not(.quiet)::part(label):not(:hover) { width: 7px; }
        .panel:state(open) .volume::slider-track {
            background: red;
        }
        .quiet::slider-track { background: blue; }
        @media (max-width: 100px) {
            .volume::slider-track { width: 3px; }
        }
        "
    );
}

/// A slider's nodes, by their names.
struct Slider {
    root: NodeId,
    track: NodeId,
    thumbs: [NodeId; 2],
    label: NodeId,
}

fn slider(refs: [NodeRef; 5]) -> Div {
    let [root, track, first, second, label] = refs;
    let thumb = |at, thumb: NodeRef| {
        div().part_of(root, Part::SliderThumb(at)).node_ref(thumb)
    };
    div()
        .class([library::slider, app::volume])
        .parts(&["label"])
        .node_ref(root)
        .child(
            div()
                .part_of(root, Part::SliderTrack)
                .node_ref(track)
                .child(div().part_of(root, Part::SliderSegment(1))),
        )
        // However deep they are.
        .child(div().child(thumb(1, first)))
        .child(thumb(2, second))
        .child(
            div()
                .class(library::label)
                .part_of(root, "label")
                .node_ref(label),
        )
}

fn mounted(h: &mut Harness, within: impl Fn(Div) -> Div) -> Slider {
    let refs = [(); 5].map(|()| NodeRef::new());
    h.mount(within(slider(refs)));
    h.frame();
    let [root, track, first, second, label] =
        refs.map(|node| node.get_untracked().expect("it is made"));
    Slider {
        root,
        track,
        thumbs: [first, second],
        label,
    }
}

fn background(h: &Harness, id: NodeId) -> Option<Color> {
    h.ui().style(id).expect("a live node").background_color
}

fn restyles(h: &Harness, id: NodeId) -> bool {
    h.ui()
        .flags(id)
        .expect("a live node")
        .contains(Flags::STYLE)
}

#[test]
fn parts_are_reached_by_the_classes_of_their_component() {
    let mut h = Harness::new();
    let s = mounted(&mut h, |slider| slider);
    let [first, second] = s.thumbs;
    assert_eq!(background(&h, first), Some(RED));
    assert_eq!(background(&h, second), Some(BLUE));
    assert_eq!(h.rect(first).width(), 10.0, "the library's rule");
    assert_eq!(background(&h, s.root), None);
    let segment = h.ui().children(s.track).next().expect("it has");
    assert_eq!(background(&h, segment), Some(RED));
    // Over the class the component gave it.
    assert_eq!(background(&h, s.label), Some(RED));
    assert_eq!(
        h.ui().part(first),
        Some((s.root, Part::SliderThumb(1)))
    );
}

#[test]
fn a_part_belongs_to_its_component_alone() {
    let mut h = Harness::new();
    // What a component in another has is not the other's.
    let card = |slider: Div| {
        div().class(app::quiet).parts(&["label"]).child(slider)
    };
    let s = mounted(&mut h, card);
    assert_eq!(background(&h, s.track), None);
    h.ui_mut().set_class(s.root, app::quiet, true);
    h.frame();
    assert_eq!(background(&h, s.track), Some(BLUE));
}

#[test]
fn a_part_follows_its_own_state() {
    let mut h = Harness::new();
    let s = mounted(&mut h, |slider| slider);
    let [first, second] = s.thumbs;
    let at = h.rect(second).center();
    h.move_to((at.x, at.y));
    assert!(restyles(&h, second));
    assert!(!restyles(&h, first), "it isn't what is pointed at");
    h.frame();
    assert_eq!(background(&h, second), Some(Color::WHITE));
    h.move_to((500.0, 500.0));
    h.frame();
    assert_eq!(background(&h, second), Some(BLUE));
}

#[test]
fn a_part_follows_its_component() {
    let mut h = Harness::new();
    let s = mounted(&mut h, |slider| slider);
    let opacity =
        |h: &Harness| h.ui().style(s.track).expect("live").opacity;
    assert_eq!(opacity(&h), 1.0);
    h.move_to((50.0, 15.0));
    h.frame();
    assert_eq!(opacity(&h), 0.5);

    // Classes it gains, and those it must not have.
    let width = |h: &Harness| h.rect(s.label).width();
    assert_eq!(width(&h), 7.0);
    h.ui_mut().set_class(s.root, app::quiet, true);
    h.frame();
    assert_eq!(width(&h), 100.0);
    h.ui_mut().set_class(s.root, app::quiet, false);
    h.ui_mut().set_class(s.root, app::volume, false);
    h.frame();
    assert_eq!(background(&h, s.thumbs[0]), None);
}

#[test]
fn a_part_follows_what_its_component_is_in() {
    let mut h = Harness::new();
    let open = RwSignal::new(false);
    let s = mounted(&mut h, |slider| {
        div()
            .class(app::panel)
            .state("open", move || open.get())
            .child(slider)
    });
    assert_eq!(background(&h, s.track), None);
    open.set(true);
    h.frame();
    assert_eq!(background(&h, s.track), Some(RED));
    // Another state is not that one.
    let panel = h.ui().parent(s.root).expect("it is in the panel");
    assert!(h.ui().has_state(panel, "open"));
    h.ui_mut().set_state(panel, "open", false);
    h.ui_mut().set_state(panel, "opening", true);
    h.frame();
    assert_eq!(background(&h, s.track), None);

    h.resize(kurbo::Size::new(100.0, 100.0));
    h.frame();
    assert_eq!(h.rect(s.track).width(), 3.0);
}

#[test]
fn a_part_can_be_in_a_state_of_its_own() {
    let mut h = Harness::new();
    let s = mounted(&mut h, |slider| slider);
    assert!(h.ui_mut().set_state(s.label, "active", true));
    h.frame();
    assert_eq!(background(&h, s.label), Some(BLUE));
    h.ui_mut().set_state(s.label, "active", false);
    h.frame();
    assert_eq!(background(&h, s.label), Some(RED));
}

#[test]
fn parts_can_come_and_go() {
    let mut h = Harness::new();
    let s = mounted(&mut h, |slider| slider);
    for _ in 0..20 {
        let part =
            h.ui_mut().mount(s.root, div().width(px(1.0))).unwrap();
        h.ui_mut().set_part(part, s.root, Part::SliderThumb(1));
        h.frame();
        assert_eq!(background(&h, part), Some(RED));
        // The last it was made is what it is.
        h.ui_mut().set_part(part, s.root, Part::SliderTick);
        h.frame();
        assert_eq!(background(&h, part), None);
        h.ui_mut().remove(part).unwrap();
    }
    h.ui_mut().remove(s.thumbs[1]).unwrap();
    h.ui_mut().set_class(s.root, app::volume, false);
    h.frame();
    assert_eq!(background(&h, s.thumbs[0]), None);
}
