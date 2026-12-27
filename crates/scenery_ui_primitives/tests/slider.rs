//! What a slider does with a pointer, keys and assistive technology.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::{Point, Size};
use scenery_ui::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AccessId,
    TreeId,
};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Part, Styled, pct, px, var};
use scenery_ui::ui_events::keyboard::{Key, Modifiers, NamedKey};
use scenery_ui::{
    Input, IntoNode, NodeBuilder, NodeId, Orientation, ParentBuilder,
    Role, RwSignal, bind, div, show,
};
use scenery_ui_primitives::{
    Slider, SliderBuilder, SliderThumb, SliderTrack, SliderValue,
    Step, ThumbCollision,
};

/// As many thumbs, each 10 pixels wide.
fn thumbs(many: usize) -> Vec<SliderThumb> {
    let thumb =
        |_| SliderThumb::new().width(px(10.0)).height(px(10.0));
    (0..many).map(thumb).collect()
}

/// A slider 100 pixels long, 10 wide, in the corner of its window.
struct Bench {
    h: Harness,
    root: NodeId,
}

impl Bench {
    /// Of a track, and a thumb for each number.
    fn new<V: SliderValue>(view: impl FnOnce() -> Slider<V>) -> Self {
        Self::new_with(|| {
            let slider = view().height(px(10.0));
            slider.child(SliderTrack::new()).child(thumbs(V::COUNT))
        })
    }

    /// Of what `view` puts in it.
    fn new_with<V: SliderValue>(
        view: impl FnOnce() -> Slider<V>,
    ) -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(200.0, 200.0));
        let top = h.root();
        let make = || view().width(px(100.0));
        let root = h.ui_mut().mount_view(top, make).unwrap();
        h.frame();
        Self { h, root }
    }

    fn part(&self, part: Part) -> NodeId {
        let ui = self.h.ui();
        ui.descendants(self.root)
            .find(|&id| ui.part(id) == Some((self.root, part)))
            .expect("it has that part")
    }

    fn has(&self, part: Part) -> bool {
        let ui = self.h.ui();
        ui.descendants(self.root)
            .any(|id| ui.part(id) == Some((self.root, part)))
    }

    fn thumb(&self, number: u16) -> NodeId {
        self.part(Part::SliderThumb(number))
    }

    /// Where the middle of thumb `number` is along the track.
    fn middle(&self, number: u16) -> f64 {
        self.h.rect(self.thumb(number)).center().x
    }

    fn press(&mut self, x: f64) {
        self.h.move_to((x, 5.0));
        self.h.press();
        self.h.frame();
    }

    fn drag(&mut self, x: f64) {
        self.h.move_to((x, 5.0));
        self.h.frame();
    }

    fn key(&mut self, key: NamedKey) {
        self.h.key(Key::Named(key));
        self.h.frame();
    }

    /// What assistive technology is told, by name.
    fn told(&mut self, name: &str) -> (AccessId, Node) {
        let window = self.h.window();
        self.h.ui_mut().set_accessible(window, false);
        self.h.ui_mut().set_accessible(window, true);
        self.h.frame();
        let update = self.h.ui_mut().take_access_update(window);
        let nodes = update.expect("all of it").nodes;
        nodes
            .into_iter()
            .find(|(_, node)| node.label() == Some(name))
            .unwrap_or_else(|| panic!("nothing is called {name}"))
    }

    fn ask(
        &mut self,
        name: &str,
        action: Action,
        data: Option<ActionData>,
    ) {
        let (target_node, _) = self.told(name);
        self.h.input(Input::Access(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data,
        }));
        self.h.frame();
    }
}

#[test]
fn a_press_on_the_track_brings_the_thumb_and_drags_it() {
    let value = RwSignal::new(50.0);
    let said = Rc::new(RefCell::new(Vec::new()));
    let mut b = Bench::new(|| {
        let (on, done) = (Rc::clone(&said), Rc::clone(&said));
        Slider::new(bind(value))
            .on_change(move |_, v| on.borrow_mut().push(("on", v)))
            .on_commit(move |_, v| {
                done.borrow_mut().push(("done", v));
            })
    });
    assert_eq!(b.middle(1), 50.0);
    b.press(20.0);
    assert_eq!((value.get(), b.middle(1)), (20.0, 20.0));
    let fill = b.part(Part::SliderFill);
    assert_eq!(b.h.rect(fill).width(), 20.0);
    b.drag(33.4);
    // Past the end, and out of the slider.
    b.h.move_to((150.0, 90.0));
    assert_eq!(value.get(), 100.0);
    b.h.release();
    b.drag(10.0);
    assert_eq!(value.get(), 100.0, "it was let go of");
    assert_eq!(
        *said.borrow(),
        [("on", 20.0), ("on", 33.0), ("on", 100.0), ("done", 100.0)]
    );
}

#[test]
fn a_thumb_taken_off_its_middle_does_not_jump() {
    let value = RwSignal::new(50.0);
    let commits = Rc::new(RefCell::new(0));
    let mut b = Bench::new(|| {
        let commits = Rc::clone(&commits);
        Slider::new(bind(value))
            .on_commit(move |_, _| *commits.borrow_mut() += 1)
    });
    b.press(53.0);
    assert_eq!(value.get(), 50.0);
    b.drag(63.0);
    assert_eq!(value.get(), 60.0);
    b.drag(53.0);
    b.h.release();
    assert_eq!(value.get(), 50.0);
    assert_eq!(*commits.borrow(), 0, "it is where it was");
}

#[test]
fn keys_step_as_in_chrome() {
    let value = RwSignal::new(50.0);
    let commits = Rc::new(RefCell::new(0));
    let mut b = Bench::new(|| {
        let commits = Rc::clone(&commits);
        Slider::new(bind(value))
            .on_commit(move |_, _| *commits.borrow_mut() += 1)
    });
    assert!(b.h.ui_mut().focus(b.root));
    for (key, now) in [
        (NamedKey::ArrowRight, 51.0),
        (NamedKey::ArrowUp, 52.0),
        (NamedKey::ArrowLeft, 51.0),
        (NamedKey::ArrowDown, 50.0),
        (NamedKey::PageUp, 60.0),
        (NamedKey::PageDown, 50.0),
        (NamedKey::End, 100.0),
        (NamedKey::Home, 0.0),
    ] {
        b.key(key);
        assert_eq!(value.get(), now, "{key:?}");
    }
    assert_eq!(*commits.borrow(), 8);
    b.key(NamedKey::ArrowLeft);
    assert_eq!(*commits.borrow(), 8, "it can go no further");
}

#[test]
fn a_width_between_two_pixels_is_no_room_for_thumbs() {
    for width in [100.2, 100.4, 100.6, 100.8] {
        let value = RwSignal::new([100.0, 100.0]);
        let mut h = Harness::new();
        h.resize(Size::new(200.0, 200.0));
        let top = h.root();
        let make = || {
            Slider::new(bind(value))
                .width(px(width))
                .height(px(10.0))
                .child(SliderTrack::new())
                .child(thumbs(2))
        };
        h.ui_mut().mount_view(top, make).unwrap();
        h.frame();
        // On the last thumb, over the first: whichever can go does.
        h.move_to((width, 5.0));
        h.press();
        h.move_to((70.0, 5.0));
        assert_eq!(value.get()[1], 100.0, "at {width}");
        assert!(value.get()[0] < 75.0, "at {width}");
    }
}

#[test]
fn thumbs_never_pass_each_other() {
    let value = RwSignal::new([20.0, 60.0]);
    let mut b = Bench::new(|| {
        Slider::new(bind(value))
            .step_between(5.0)
            .thumb_collision(ThumbCollision::Stop)
    });
    b.press(20.0);
    b.drag(90.0);
    assert_eq!(value.get(), [55.0, 60.0]);
    b.h.release();
    // The nearest to a press is the one that comes, and has the keys.
    b.press(80.0);
    b.h.release();
    assert_eq!(value.get(), [55.0, 80.0]);
    b.key(NamedKey::Home);
    assert_eq!(value.get(), [55.0, 60.0]);
    b.key(NamedKey::End);
    assert_eq!(value.get(), [55.0, 100.0]);
}

#[test]
fn of_thumbs_at_one_place_the_one_that_can_go_is_dragged() {
    let value = RwSignal::new([100.0, 100.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    b.press(100.0);
    b.drag(70.0);
    b.h.release();
    assert_eq!(value.get(), [70.0, 100.0]);
    value.set([0.0, 0.0]);
    b.h.frame();
    b.press(0.0);
    b.drag(30.0);
    assert_eq!(value.get(), [0.0, 30.0]);
}

#[test]
fn only_several_thumbs_have_segments() {
    let one = Bench::new(|| Slider::new(bind(RwSignal::new(50.0))));
    assert!(one.has(Part::SliderFill));
    assert!(!one.has(Part::SliderSegment(1)));
    let b =
        Bench::new(|| Slider::new(bind(RwSignal::new([20.0, 60.0]))));
    assert!(!b.has(Part::SliderFill));
    assert!(!b.has(Part::SliderFillOver));
    assert!(!b.has(Part::SliderSegment(4)));
    for (number, from, to, between) in [
        (1, 0.0, 20.0, false),
        (2, 20.0, 60.0, true),
        (3, 60.0, 100.0, false),
    ] {
        let id = b.part(Part::SliderSegment(number));
        let rect = b.h.rect(id);
        assert_eq!((rect.x0, rect.x1), (from, to), "{number}");
        assert_eq!(b.h.ui().has_state(id, "interval"), between);
    }
}

#[test]
fn it_goes_up_from_the_bottom() {
    let value = RwSignal::new(25.0);
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let top = h.root();
    let root = h.ui_mut().mount_view(top, || {
        Slider::new(bind(value))
            .orientation(Orientation::Vertical)
            .width(px(10.0))
            .height(px(100.0))
            .child(SliderTrack::new())
            .child(thumbs(1))
    });
    let root = root.unwrap();
    h.frame();
    assert!(h.ui().has_state(root, "vertical"));
    let rect = |h: &Harness, part| {
        let ui = h.ui();
        let is = |id: &NodeId| ui.part(*id) == Some((root, part));
        h.rect(ui.descendants(root).find(is).unwrap())
    };
    let thumb = rect(&h, Part::SliderThumb(1));
    assert_eq!(thumb.center(), Point::new(5.0, 75.0));
    let fill = rect(&h, Part::SliderFill);
    assert_eq!((fill.y0, fill.y1), (75.0, 100.0));
    h.move_to((5.0, 10.0));
    h.press();
    assert_eq!(value.get(), 90.0);
}

#[test]
fn its_ends_can_follow_a_signal() {
    let length = RwSignal::new(10.0);
    let value = RwSignal::new(5.0_f32);
    let mut b = Bench::new(|| {
        Slider::new(bind(value))
            .max(move || length.get())
            .step(Step::Any)
            .ticks([5.0])
    });
    assert_eq!(b.middle(1), 50.0);
    length.set(20.0);
    b.h.frame();
    assert_eq!(b.middle(1), 25.0);
    let tick = b.part(Part::SliderTick);
    assert_eq!(b.h.rect(tick).center().x, 25.0);
    // Shorter than the value, which is left alone.
    length.set(2.0);
    b.h.frame();
    assert_eq!((b.middle(1), value.get()), (100.0, 5.0));
}

#[test]
fn stops_are_its_ends_unless_it_has_others() {
    let speed = RwSignal::new(1.0);
    let mut b = Bench::new(|| {
        Slider::new(bind(speed)).step([0.5, 1.0, 1.5, 2.5])
    });
    assert_eq!(b.middle(1), 25.0);
    b.press(80.0);
    assert_eq!(speed.get(), 2.5);
}

#[test]
fn a_closure_has_the_last_word() {
    let value = RwSignal::new(50.0);
    let asked = RwSignal::new(0.0);
    let mut b = Bench::new(|| {
        Slider::new(move || value.get())
            .on_change(move |_, to| asked.set(to))
    });
    b.press(80.0);
    assert_eq!((asked.get(), b.middle(1)), (80.0, 50.0));
}

#[test]
fn nothing_moves_it_while_disabled() {
    let value = RwSignal::new(50.0);
    let mut b =
        Bench::new(|| Slider::new(bind(value)).set_disabled(true));
    b.press(20.0);
    b.h.release();
    assert!(!b.h.ui_mut().focus(b.root));
    assert_eq!(value.get(), 50.0);
}

#[test]
fn a_thumb_is_active_while_it_is_used() {
    let mut b =
        Bench::new(|| Slider::new(bind(RwSignal::new([20.0, 60.0]))));
    let active = |b: &Bench| {
        [1, 2].map(|n| is(b, Part::SliderThumb(n), "active"))
    };
    assert_eq!(active(&b), [false, false]);
    b.drag(20.0);
    assert_eq!(active(&b), [true, false], "pointed at");
    b.press(60.0);
    b.h.move_to((70.0, 150.0));
    b.h.frame();
    assert_eq!(active(&b), [false, true], "dragged");
    b.h.release();
    b.h.frame();
    assert_eq!(active(&b), [false, false]);
    b.key(NamedKey::Tab);
    assert_ne!(active(&b), [false, false], "focused");
}

#[test]
fn one_thumb_is_told_as_a_slider() {
    let value = RwSignal::new(30.0);
    let mut b = Bench::new(|| {
        Slider::new(bind(value))
            .aria_label("Volume")
            .thumb_aria_value_text(|value| format!("{value} percent"))
    });
    let (_, node) = b.told("Volume");
    assert_eq!(node.role(), Role::Slider);
    assert_eq!(node.numeric_value(), Some(30.0));
    assert_eq!(node.max_numeric_value(), Some(100.0));
    assert_eq!(node.value(), Some("30 percent"));
    b.ask("Volume", Action::Decrement, None);
    assert_eq!(value.get(), 29.0);
    let to = ActionData::NumericValue(200.0);
    b.ask("Volume", Action::SetValue, Some(to));
    assert_eq!(value.get(), 100.0);
}

#[test]
fn each_of_several_thumbs_is_told_as_a_slider() {
    let value = RwSignal::new([20.0, 60.0]);
    let mut b = Bench::new(|| {
        Slider::new(bind(value))
            .aria_label("Trim")
            .step_between(10.0)
            .thumb_collision(ThumbCollision::Stop)
    });
    assert_eq!(b.told("Trim").1.role(), Role::Group);
    let (_, node) = b.told("Minimum");
    assert_eq!(node.role(), Role::Slider);
    assert_eq!(node.min_numeric_value(), Some(0.0));
    assert_eq!(node.max_numeric_value(), Some(50.0));
    b.ask("Maximum", Action::Increment, None);
    assert_eq!(value.get(), [20.0, 61.0]);
    let mut named = Bench::new(|| {
        Slider::new(bind(value)).thumb_aria_labels(["Start", "End"])
    });
    assert_eq!(named.told("End").1.numeric_value(), Some(61.0));
}

#[test]
fn it_fits_where_it_is_put() {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let top = h.root();
    let view = || {
        let value = RwSignal::new(50.0);
        div()
            .width(pct(50.0))
            .child(
                Slider::new(bind(value))
                    .height(px(8.0))
                    .child(SliderTrack::new()),
            )
            .into_element()
    };
    let around = h.ui_mut().mount_view(top, view).unwrap();
    h.frame();
    let root = h.ui().children(around).next().unwrap();
    assert_eq!(h.rect(root).width(), 100.0);
}

/// Where `part` of `b` is in `state`.
fn is(b: &Bench, part: Part, state: &str) -> bool {
    b.h.ui().has_state(b.part(part), state)
}

#[test]
fn a_press_between_two_thumbs_moves_both() {
    let value = RwSignal::new([20.0, 50.0]);
    let done = Rc::new(RefCell::new(Vec::new()));
    let mut b = Bench::new(|| {
        let done = Rc::clone(&done);
        Slider::new(bind(value))
            .on_commit(move |_, v| done.borrow_mut().push(v))
    });
    b.press(30.0);
    assert_eq!(value.get(), [20.0, 50.0], "it doesn't jump");
    assert!(is(&b, Part::SliderSegment(2), "dragging"));
    assert!(is(&b, Part::SliderThumb(1), "dragging"));
    assert!(is(&b, Part::SliderThumb(2), "dragging"));
    assert!(!is(&b, Part::SliderSegment(2), "target"));
    b.drag(45.0);
    assert_eq!(value.get(), [35.0, 65.0]);
    b.drag(190.0);
    assert_eq!(value.get(), [70.0, 100.0], "as far as both can go");
    b.drag(0.0);
    assert_eq!(value.get(), [0.0, 30.0]);
    b.drag(35.0);
    assert!(done.borrow().is_empty());
    b.h.release();
    b.h.frame();
    assert_eq!(*done.borrow(), [[25.0, 55.0]]);
    assert!(!is(&b, Part::SliderSegment(2), "dragging"));
    assert!(is(&b, Part::SliderSegment(2), "target"));
}

#[test]
fn an_interval_stops_at_its_neighbours_with_its_gap() {
    let value = RwSignal::new([10.0, 30.0, 50.0, 90.0]);
    let mut b = Bench::new(|| {
        Slider::new(bind(value))
            .step_between(5.0)
            .thumb_collision(ThumbCollision::Stop)
    });
    b.press(40.0);
    b.drag(99.0);
    assert_eq!(value.get(), [10.0, 65.0, 85.0, 90.0]);
    b.drag(1.0);
    assert_eq!(value.get(), [10.0, 15.0, 35.0, 90.0]);
}

#[test]
fn an_interval_of_stops_keeps_how_many_are_in_it() {
    let value = RwSignal::new([30.0, 60.0]);
    let stops = [0.0, 10.0, 30.0, 60.0, 100.0];
    let mut b = Bench::new(|| Slider::new(bind(value)).step(stops));
    b.press(45.0);
    b.drag(72.0);
    assert_eq!(value.get(), [60.0, 100.0]);
    b.drag(26.0);
    assert_eq!(value.get(), [10.0, 30.0]);
}

/// Its length isn't a whole number of steps, nor of binary fractions.
#[test]
fn an_interval_keeps_its_length_to_the_end() {
    let value = RwSignal::new([0.1, 0.4]);
    let mut b =
        Bench::new(|| Slider::new(bind(value)).max(1.0).step(0.1));
    b.press(20.0);
    b.drag(150.0);
    assert_eq!(value.get(), [0.7, 1.0]);
    b.drag(40.0);
    assert_eq!(value.get(), [0.3, 0.6]);
}

#[test]
fn shift_and_an_arrow_move_the_interval() {
    let value = RwSignal::new([20.0, 50.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    b.press(20.0);
    b.h.release();
    let mut press = |key| {
        b.h.hold(Modifiers::SHIFT);
        b.h.key(Key::Named(key));
        b.h.frame();
        value.get()
    };
    assert_eq!(press(NamedKey::ArrowRight), [21.0, 51.0]);
    // It has none before it, so the one after goes.
    assert_eq!(press(NamedKey::ArrowLeft), [20.0, 50.0]);
    assert_eq!(press(NamedKey::PageUp), [30.0, 60.0]);
}

#[test]
fn what_a_press_would_move_is_told_first() {
    let value = RwSignal::new([30.0, 60.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    let targets = |b: &Bench| {
        [
            Part::SliderThumb(1),
            Part::SliderSegment(2),
            Part::SliderThumb(2),
        ]
        .map(|part| is(b, part, "target"))
    };
    assert_eq!(targets(&b), [false; 3]);
    for (x, expected) in [
        (10.0, [true, false, false]),
        (30.0, [true, false, false]),
        (45.0, [true, true, true]),
        (58.0, [false, false, true]),
        (80.0, [false, false, true]),
    ] {
        b.drag(x);
        assert_eq!(targets(&b), expected, "at {x}");
    }
    b.press(80.0);
    assert_eq!(targets(&b), [false; 3], "it is moving");
    assert!(is(&b, Part::SliderThumb(2), "dragging"));
    // Let go outside it.
    b.h.move_to((90.0, 150.0));
    b.h.release();
    b.h.frame();
    assert_eq!(targets(&b), [false; 3]);
    b.drag(10.0);
    b.h.move_to((90.0, 150.0));
    b.h.frame();
    assert_eq!(targets(&b), [false; 3]);
}

#[test]
fn one_thumb_is_what_a_press_anywhere_would_move() {
    let mut b = Bench::new(|| Slider::new(bind(RwSignal::new(50.0))));
    let thumb = Part::SliderThumb(1);
    b.drag(10.0);
    assert!(is(&b, thumb, "target"));
    assert!(!is(&b, thumb, "active"), "its label stays hidden");
    b.press(10.0);
    assert!(is(&b, thumb, "dragging"));
    assert!(!is(&b, thumb, "target"));
}

/// Whether the filled part of the track is a press's target, and the rest.
fn sides(b: &Bench) -> [bool; 2] {
    [Part::SliderFill, Part::SliderFillOver]
        .map(|part| is(b, part, "target"))
}

#[test]
fn with_one_thumb_only_the_side_pointed_at_is_told() {
    let mut b = Bench::new(|| Slider::new(bind(RwSignal::new(50.0))));
    let [fill, rest] = [Part::SliderFill, Part::SliderFillOver]
        .map(|part| b.h.rect(b.part(part)));
    assert_eq!((fill.x0, fill.x1), (0.0, 50.0));
    assert_eq!((rest.x0, rest.x1), (50.0, 100.0));
    for (x, expected) in [
        (10.0, [true, false]),
        (50.0, [false, false]),
        (90.0, [false, true]),
    ] {
        b.drag(x);
        assert_eq!(sides(&b), expected, "at {x}");
    }
    b.press(90.0);
    assert_eq!(sides(&b), [false; 2], "it is moving");
}

#[test]
fn a_thumb_let_go_under_the_pointer_is_what_is_pointed_at() {
    let mut b = Bench::new(|| Slider::new(bind(RwSignal::new(50.0))));
    // On the thumb, on the thumb off its middle, and on the track, which
    // brings the thumb.
    for x in [50.0, 52.0, 20.0] {
        b.press(x);
        b.h.release();
        b.h.frame();
        assert_eq!(sides(&b), [false; 2], "at {x}");
        assert!(is(&b, Part::SliderThumb(1), "target"), "at {x}");
        b.drag(90.0);
        assert_eq!(sides(&b), [false, true], "after {x}");
        b.drag(50.0);
    }
    let value = RwSignal::new([30.0, 60.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    b.press(32.0);
    b.h.release();
    b.h.frame();
    assert!(!is(&b, Part::SliderSegment(2), "target"));
    assert!(!is(&b, Part::SliderThumb(2), "target"));
    assert!(is(&b, Part::SliderThumb(1), "target"));
}

#[test]
fn the_side_a_press_would_bring_a_thumb_to_is_told() {
    let mut b = Bench::new(|| {
        Slider::new(bind(RwSignal::new([20.0, 50.0, 80.0])))
    });
    let mut at = |x: f64| {
        b.drag(x);
        [1, 2, 3, 4]
            .map(|n| is(&b, Part::SliderSegment(n), "target"))
            .iter()
            .position(|&is| is)
    };
    let found = [5.0, 35.0, 65.0, 95.0, 50.0].map(&mut at);
    // Over a thumb it is only that.
    assert_eq!(found, [Some(0), Some(1), Some(2), Some(3), None]);
}

/// Three thumbs, each 10 of the 100 pixels, which leaves 70 for values.
fn roomy(
    value: RwSignal<[f64; 3]>,
    collision: ThumbCollision,
) -> Bench {
    Bench::new(|| {
        Slider::new(bind(value))
            .thumb_collision(collision)
            .set_var(var("slider-thumb-room"), px(10.0))
            .ticks([0.0, 50.0, 100.0])
    })
}

#[test]
fn thumbs_with_room_lie_side_by_side_within_the_track() {
    let value = RwSignal::new([0.0, 0.0, 0.0]);
    let mut b = roomy(value, ThumbCollision::Push);
    let thumbs = |b: &Bench| {
        [1, 2, 3].map(|n| {
            let thumb = b.h.rect(b.thumb(n));
            (thumb.x0, thumb.x1)
        })
    };
    let from =
        |x: f64| [0.0, 10.0, 20.0].map(|i| (x + i, x + i + 10.0));
    assert_eq!(thumbs(&b), from(0.0));
    value.set([50.0; 3]);
    b.h.frame();
    assert_eq!(thumbs(&b), from(35.0));
    value.set([100.0; 3]);
    b.h.frame();
    assert_eq!(thumbs(&b), from(70.0));
    // The track is as long as ever, and its segments fill it.
    let across = |part| {
        let part = b.h.rect(b.part(part));
        (part.x0, part.x1)
    };
    assert_eq!(across(Part::SliderTrack), (0.0, 100.0));
    assert_eq!(across(Part::SliderSegment(1)), (0.0, 75.0));
    assert_eq!(across(Part::SliderSegment(4)), (95.0, 100.0));
}

#[test]
fn thumbs_with_room_go_where_they_are_dragged() {
    let value = RwSignal::new([30.0, 50.0, 100.0]);
    let mut b = roomy(value, ThumbCollision::Push);
    // A press brings the middle of a thumb: its value 10 is at 5 + 7.
    b.press(12.0);
    assert_eq!(value.get(), [10.0, 50.0, 100.0]);
    assert_eq!(b.middle(1), 12.0);
    b.drag(19.0);
    assert_eq!(value.get(), [20.0, 50.0, 100.0]);
    b.h.release();
    // Taken off its middle, it moves as far as the pointer does.
    b.press(53.0);
    b.drag(60.0);
    assert_eq!(value.get(), [20.0, 60.0, 100.0]);
    b.h.release();
    // And so does what is between two.
    b.press(40.0);
    b.drag(47.0);
    assert_eq!(value.get(), [30.0, 70.0, 100.0]);
}

#[test]
fn a_thumb_with_room_is_the_one_dragged_whichever_way() {
    let value = RwSignal::new([50.0; 3]);
    let mut b = roomy(value, ThumbCollision::Stop);
    // The last can't go back past the others, which stay where they are.
    b.press(60.0);
    b.drag(40.0);
    assert_eq!(value.get(), [50.0; 3]);
    b.drag(67.0);
    assert_eq!(value.get(), [50.0, 50.0, 60.0]);
    b.drag(40.0);
    assert_eq!(value.get(), [50.0; 3]);
    b.h.release();
    // Nor does the first hand over to the last.
    b.press(40.0);
    b.drag(60.0);
    assert_eq!(value.get(), [50.0; 3]);
}

#[test]
fn thumbs_with_room_go_up_too() {
    let value = RwSignal::new([40.0, 100.0]);
    let mut h = Harness::new();
    let top = h.root();
    let root = h.ui_mut().mount_view(top, || {
        Slider::new(bind(value))
            .orientation(Orientation::Vertical)
            .set_var(var("slider-thumb-room"), px(10.0))
            .width(px(10.0))
            .height(px(100.0))
            .child(SliderTrack::new())
            .child(thumbs(2))
    });
    let root = root.unwrap();
    h.frame();
    let ui = h.ui();
    let mut parts = ui.descendants(root);
    let last = Some((root, Part::SliderThumb(2)));
    let last = parts.find(|&id| ui.part(id) == last).unwrap();
    drop(parts);
    assert_eq!(h.rect(last).center().y, 5.0, "inside the top");
    h.move_to((5.0, 83.0));
    h.press();
    h.frame();
    // 100 - 83 is 17, of which 5 are before the first one's middle.
    assert_eq!(value.get(), [15.0, 100.0]);
}

#[test]
fn thumbs_at_one_value_are_joined() {
    let value = RwSignal::new([30.0, 60.0, 60.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    // Each with the one before it, and the one after.
    let joined = |b: &Bench| {
        [1, 2, 3].map(|n| {
            ["joined-start", "joined-end"]
                .map(|state| is(b, Part::SliderThumb(n), state))
        })
    };
    let (no, yes) = (false, true);
    assert_eq!(joined(&b), [[no, no], [no, yes], [yes, no]]);
    value.set([30.0, 30.0, 60.0]);
    b.h.frame();
    assert_eq!(joined(&b), [[no, yes], [yes, no], [no, no]]);
    // From beyond them, the one that can come does.
    value.set([60.0, 60.0, 60.0]);
    b.h.frame();
    b.press(80.0);
    assert_eq!(value.get(), [60.0, 60.0, 80.0]);
    b.h.release();
    value.set([60.0, 60.0, 60.0]);
    b.h.frame();
    b.press(20.0);
    assert_eq!(value.get(), [20.0, 60.0, 60.0]);
}

/// A slider in a new window, with whatever it is made of.
fn put(view: impl FnOnce() -> Slider<f64>) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let top = h.root();
    let root = h.ui_mut().mount_view(top, view).unwrap();
    h.frame();
    (h, root)
}

fn parts(h: &Harness, root: NodeId) -> Vec<Part> {
    let ui = h.ui();
    ui.descendants(root)
        .filter_map(|id| ui.part(id))
        .map(|(_, part)| part)
        .collect()
}

#[test]
fn a_part_that_is_left_out_is_not_there() {
    let value = RwSignal::new(50.0);
    let (mut h, root) =
        put(|| Slider::new(bind(value)).height(px(10.0)));
    assert_eq!(parts(&h, root), []);
    // What sets it is the slider, not its parts.
    assert!(h.ui_mut().focus(root));
    h.key(Key::Named(NamedKey::ArrowRight));
    assert_eq!(value.get(), 51.0);
    let (h, root) =
        put(|| Slider::new(bind(value)).child(SliderThumb::new()));
    assert_eq!(parts(&h, root), [Part::SliderThumb(1)]);
}

#[test]
fn what_is_in_a_track_is_over_what_the_slider_puts_there() {
    let (h, root) = put(|| {
        Slider::new(bind(RwSignal::new(50.0)))
            .ticks([(0.0, "none"), (100.0, "all")])
            .child(SliderTrack::new().child(div().aria_label("mine")))
            .child(SliderThumb::new())
    });
    assert_eq!(
        parts(&h, root),
        [
            Part::SliderTrack,
            Part::SliderFill,
            Part::SliderFillOver,
            Part::SliderTick,
            Part::SliderTick,
            Part::SliderTickLabel,
            Part::SliderTickLabel,
            Part::SliderThumb(1),
        ]
    );
    let ui = h.ui();
    let track = ui.children(root).next().unwrap();
    let last = ui.children(track).last().unwrap();
    assert_eq!(ui.part(last), None);
}

/// Its thumbs are in a node of the user's, and come and go.
#[test]
fn a_thumb_sets_the_first_number_that_has_none() {
    let shown = [(); 3].map(|()| RwSignal::new(true));
    let mut b = Bench::new_with(|| {
        let some = move |at: usize| {
            show(
                move || shown[at].get(),
                || SliderThumb::new().width(px(10.0)),
            )
        };
        Slider::new(bind(RwSignal::new([10.0, 40.0, 70.0])))
            .child(SliderTrack::new())
            .child(div().child([0, 1, 2].map(some)))
    });
    let there =
        |b: &Bench| [1, 2, 3].map(|n| b.has(Part::SliderThumb(n)));
    assert_eq!(there(&b), [true; 3]);
    shown[1].set(false);
    b.h.frame();
    assert_eq!(there(&b), [true, false, true]);
    // Its number is still pressed for, and dragged.
    b.press(40.0);
    b.h.release();
    shown[1].set(true);
    b.h.frame();
    assert_eq!(there(&b), [true; 3]);
    assert_eq!(b.middle(2), 40.0);
}

#[test]
fn the_nearest_slider_is_the_one_a_part_is_in() {
    let (h, root) = put(|| {
        let inner = Slider::new(bind(RwSignal::new([1.0, 2.0])))
            .child(thumbs(2));
        Slider::new(bind(RwSignal::new(50.0)))
            .child(SliderTrack::new().child(inner))
            .child(SliderThumb::new())
    });
    let ui = h.ui();
    let thumbs: Vec<_> = ui
        .descendants(root)
        .filter_map(|id| ui.part(id))
        .filter_map(|(slider, part)| match part {
            Part::SliderThumb(number) => {
                Some((slider == root, number))
            }
            _ => None,
        })
        .collect();
    assert_eq!(thumbs, [(false, 1), (false, 2), (true, 1)]);
}

#[test]
#[should_panic(expected = "a `SliderThumb` goes in a `Slider`")]
fn a_part_outside_a_slider_says_so() {
    let mut h = Harness::new();
    let top = h.root();
    let view = || div().child(SliderThumb::new()).into_element();
    h.ui_mut().mount_view(top, view).unwrap();
}

#[test]
#[should_panic(expected = "is more than its 1")]
fn a_thumb_too_many_says_so() {
    put(|| Slider::new(bind(RwSignal::new(50.0))).child(thumbs(2)));
}

#[test]
fn what_a_user_sets_stays() {
    let heard = Rc::new(RefCell::new(0));
    let value = RwSignal::new([20.0, 60.0]);
    let mut b = Bench::new_with(|| {
        let heard = Rc::clone(&heard);
        let start = SliderThumb::new()
            .aria_label("From here")
            .width(px(10.0))
            .height(px(4.0))
            .on_pointer(move |_, _| *heard.borrow_mut() += 1);
        Slider::new(bind(value))
            .aria_label("Trim")
            .height(px(10.0))
            .child(SliderTrack::new().height(px(2.0)))
            .child(start)
            .child(SliderThumb::new())
    });
    assert_eq!(b.told("From here").1.role(), Role::Slider);
    assert_eq!(b.told("Maximum").1.role(), Role::Slider);
    assert_eq!(b.h.rect(b.part(Part::SliderTrack)).height(), 2.0);
    b.press(20.0);
    assert!(*heard.borrow() > 0);
    b.drag(30.0);
    assert_eq!(value.get(), [30.0, 60.0], "and it is still dragged");
}

#[test]
fn a_thumb_pushes_the_others_and_leaves_them_there() {
    let value = RwSignal::new([10.0, 40.0, 60.0]);
    let mut b =
        Bench::new(|| Slider::new(bind(value)).step_between(5.0));
    b.press(10.0);
    b.drag(30.0);
    assert_eq!(value.get(), [30.0, 40.0, 60.0], "not there yet");
    b.drag(50.0);
    assert_eq!(value.get(), [50.0, 55.0, 60.0]);
    b.drag(70.0);
    assert_eq!(value.get(), [70.0, 75.0, 80.0]);
    b.drag(20.0);
    assert_eq!(value.get(), [20.0, 75.0, 80.0], "they stay");
    b.drag(150.0);
    assert_eq!(value.get(), [90.0, 95.0, 100.0], "to the end");
    b.h.release();
    // And the other way.
    b.press(100.0);
    b.drag(0.0);
    assert_eq!(value.get(), [0.0, 5.0, 10.0]);
}

#[test]
fn thumbs_that_start_side_by_side_do_not_stick() {
    let value = RwSignal::new([50.0; 3]);
    let mut b = roomy(value, ThumbCollision::Push);
    // The last: 10 values are 7 pixels.
    b.press(60.0);
    b.drag(46.0);
    assert_eq!(value.get(), [30.0; 3]);
    b.drag(67.0);
    assert_eq!(value.get(), [30.0, 30.0, 60.0]);
}

#[test]
fn what_is_between_two_thumbs_pushes_too() {
    let value = RwSignal::new([10.0, 30.0, 50.0, 90.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    b.press(40.0);
    b.drag(65.0);
    assert_eq!(value.get(), [10.0, 55.0, 75.0, 90.0]);
    b.drag(85.0);
    assert_eq!(value.get(), [10.0, 75.0, 95.0, 95.0]);
    b.drag(0.0);
    assert_eq!(value.get(), [0.0, 0.0, 20.0, 95.0]);
}

#[test]
fn keys_and_assistive_technology_push_too() {
    let value = RwSignal::new([49.0, 50.0]);
    let mut b = Bench::new(|| Slider::new(bind(value)));
    let start = b.thumb(1);
    assert!(b.h.ui_mut().focus(start));
    b.key(NamedKey::ArrowRight);
    b.key(NamedKey::ArrowRight);
    assert_eq!(value.get(), [51.0, 51.0]);
    b.key(NamedKey::ArrowLeft);
    assert_eq!(value.get(), [50.0, 51.0]);
    let (_, node) = b.told("Minimum");
    assert_eq!(node.max_numeric_value(), Some(100.0));
    let to = ActionData::NumericValue(70.0);
    b.ask("Minimum", Action::SetValue, Some(to));
    assert_eq!(value.get(), [70.0, 70.0]);
}

#[test]
fn a_pushed_thumb_goes_to_a_stop() {
    let value = RwSignal::new([0.0, 30.0]);
    let stops = [0.0, 10.0, 30.0, 60.0, 100.0];
    let mut b = Bench::new(|| {
        Slider::new(bind(value)).step(stops).step_between(20.0)
    });
    b.press(0.0);
    b.drag(29.0);
    assert_eq!(value.get(), [30.0, 60.0]);
    b.drag(100.0);
    assert_eq!(value.get(), [60.0, 100.0]);
}

/// 0.2 and 0.1 are a little more than 0.3, and an `f32` is off by more.
#[test]
fn fractions_that_are_the_gap_apart_are_not_pushed() {
    let double = RwSignal::new([0.1, 0.3]);
    let mut b = Bench::new(|| {
        let slider = Slider::new(bind(double));
        slider.max(1.0).step(0.1).step_between(0.1)
    });
    b.press(10.0);
    b.drag(20.0);
    assert_eq!(double.get(), [0.2, 0.3]);
    let single = RwSignal::new([0.2_f32, 0.4]);
    let mut b = Bench::new(|| {
        let slider = Slider::new(bind(single));
        slider.max(1.0).step(0.1).step_between(0.1)
    });
    b.press(20.0);
    b.drag(30.0);
    assert_eq!(single.get(), [0.3, 0.4]);
    b.drag(60.0);
    assert_eq!(single.get(), [0.6, 0.7]);
}

#[test]
fn a_thumb_that_comes_back_is_not_still_used() {
    let shown = RwSignal::new(true);
    let mut b = Bench::new_with(|| {
        let thumb = || SliderThumb::new().width(px(10.0));
        Slider::new(bind(RwSignal::new(50.0)))
            .height(px(10.0))
            .child(SliderTrack::new())
            .child(show(
                move || shown.get(),
                move || thumb().height(px(10.0)),
            ))
    });
    b.drag(50.0);
    assert!(is(&b, Part::SliderThumb(1), "active"));
    shown.set(false);
    b.h.frame();
    b.h.move_to((150.0, 150.0));
    shown.set(true);
    b.h.frame();
    assert!(!is(&b, Part::SliderThumb(1), "active"));
}
