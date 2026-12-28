//! The timeline, used as a person does.

use kurbo::Point;
use scenery_ui::ui_events::ScrollDelta;

use super::*;
use crate::time::STEP;

/// How wide the movie is, and where the timeline is in the window: 860 wide.
const WIDTH: f64 = 900.0;
const LEFT: f64 = 20.0;
const RIGHT: f64 = 880.0;
/// Down the window, on the lane and on the navigator.
const LANE: f64 = 280.0;
const NAVIGATOR: f64 = 298.0;

/// A player ten seconds long, paused at the start.
fn paused() -> Test {
    let mut test = Test::on(Track::Timeline, WIDTH);
    test.key(Code::Space);
    test.frame(0);
    test
}

/// `fraction` of the way along the timeline, on its lane.
fn along(fraction: f64) -> Point {
    Point::new(LEFT + fraction * (RIGHT - LEFT), LANE)
}

impl Test {
    /// The stretch of time in view, found by pressing the lane's ends.
    fn view(&mut self) -> (f64, f64) {
        let clock = self.player.built.unwrap().controls.clock;
        let before = clock.get_untracked();
        let ends = [along(0.0), along(1.0)].map(|end| {
            self.harness.move_to(end);
            self.harness.press();
            self.harness.release();
            self.seconds()
        });
        clock.set(before);
        (ends[0], ends[1])
    }

    fn seconds(&self) -> f64 {
        self.time().as_secs_f64()
    }

    /// Turns the wheel by `notches` over `at` with `held`, away from the
    /// user if more than none.
    fn wheel(&mut self, at: Point, notches: f32, held: Modifiers) {
        self.harness.move_to(at);
        self.harness.hold(held);
        self.harness.scroll(ScrollDelta::LineDelta(0.0, notches));
        self.harness.hold(Modifiers::empty());
        self.frame(0);
    }
}

#[track_caller]
fn assert_near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.001, "{a} isn't {b}");
}

#[track_caller]
fn assert_view(test: &mut Test, start: f64, end: f64) {
    let view = test.view();
    assert_near(view.0, start);
    assert_near(view.1, end);
}

#[test]
fn it_scrubs_to_the_exact_time_under_the_pointer() {
    let mut test = paused();
    test.harness.move_to(along(0.25));
    test.harness.press();
    assert_near(test.seconds(), 2.5);
    test.harness.move_to(along(0.777));
    assert_near(test.seconds(), 7.77);
    // Held, nothing else plays, and there is no further to go.
    test.key(Code::Space);
    test.harness.move_to(along(1.5));
    assert_eq!(test.at(), (10_000, false));
    assert_eq!(test.frame(16), Next::Change);
    test.harness.release();
    test.harness.move_to(along(0.5));
    assert_eq!(test.at(), (10_000, false));
}

#[test]
fn the_wheel_zooms_around_the_pointer_and_scrolls() {
    let mut test = paused();
    let zoom = Modifiers::CONTROL;
    test.wheel(along(0.25), 5.0, zoom);
    let length = 10.0 * (-0.8_f64).exp();
    let start = 2.5 - 0.25 * length;
    assert_view(&mut test, start, start + length);
    // It was for the timeline, not the window.
    let window = test.harness.window();
    assert_eq!(test.harness.ui().zoom(window), 1.0);

    test.wheel(along(0.5), -1.0, Modifiers::empty());
    let by = 40.0 / (RIGHT - LEFT) * length;
    assert_view(&mut test, start + by, start + by + length);
    test.wheel(along(0.5), 1.0, Modifiers::empty());

    test.wheel(along(0.25), -5.0, Modifiers::ALT);
    assert_view(&mut test, 0.0, 10.0);
    // There is a nearest, with time still in view.
    test.wheel(along(0.0), 1000.0, zoom);
    let nearest = test.view();
    assert!(nearest.1 > nearest.0);
    test.wheel(along(0.0), 1000.0, zoom);
    assert_eq!(test.view(), nearest);
}

#[test]
fn keys_zoom_around_the_playhead() {
    let mut test = paused();
    test.harness.move_to(along(0.4));
    test.harness.press();
    test.harness.release();
    test.key(Code::Equal);
    test.key(Code::NumpadAdd);
    let length = 10.0 / 2.25;
    let start = 4.0 - 0.4 * length;
    assert_view(&mut test, start, start + length);
    test.frame(0);
    assert!(test.says("Zoom 2.2×") && test.says("0:04.000"));
    test.key(Code::Minus);
    // Others' shortcuts aren't its.
    test.key_with(Code::Minus, KeyState::Down, Modifiers::CONTROL);
    assert_near(test.view().1 - test.view().0, 10.0 / 1.5);
    test.key(Code::Backslash);
    assert_view(&mut test, 0.0, 10.0);
}

#[test]
fn a_page_turns_when_playback_leaves_it() {
    let mut test = paused();
    test.wheel(along(0.0), 5.0, Modifiers::CONTROL);
    let (_, end) = test.view();
    test.key(Code::Space);
    test.frame(4000);
    assert_view(&mut test, 0.0, end);
    test.frame(1000);
    assert_view(&mut test, 5.0, 5.0 + end);
    // Back over the start of it, the page before.
    test.key(Code::ArrowLeft);
    test.frame(0);
    let to = 5.0 - STEP.as_secs_f64();
    assert_view(&mut test, to - end, to);

    // Scrolled away from, it stays there while nothing moves.
    test.wheel(along(0.0), 100.0, Modifiers::empty());
    test.frame(16);
    assert_view(&mut test, 0.0, end);
}

#[test]
fn dragged_past_an_end_it_scrolls_a_little_each_frame() {
    let mut test = paused();
    test.wheel(along(0.0), 10.0, Modifiers::CONTROL);
    let (_, length) = test.view();
    test.harness.move_to(along(0.5));
    test.harness.press();
    // On the edge itself, nothing scrolls.
    for edge in [1.0, 0.0, 1.0] {
        test.harness.move_to(along(edge));
        assert_eq!(test.frame(16), Next::Change);
        assert_near(test.seconds(), edge * length);
    }
    test.harness.move_to((RIGHT + 30.0, 10.0));
    // No time has passed since it last moved.
    assert_eq!(test.frame(0), Next::Frame);
    assert_near(test.seconds(), length);
    // 150 px a second, and 12 more for each it is past.
    let speed = 510.0 / (RIGHT - LEFT) * length;
    for frame in 1..=20 {
        assert_eq!(test.frame(20), Next::Frame);
        let scrolled = f64::from(frame) * 0.02 * speed;
        assert_near(test.seconds(), length + scrolled);
    }
    // A frame that took long doesn't jump.
    let before = test.seconds();
    test.frame(3000);
    assert_near(test.seconds(), before + 0.05 * speed);

    // Back inside, it stops.
    test.harness.move_to(along(0.5));
    let held = test.seconds();
    assert_eq!(test.frame(20), Next::Change);
    assert_near(test.seconds(), held);

    // As far as there is.
    test.harness.move_to((RIGHT + 1000.0, LANE));
    let frames =
        (0..1000).take_while(|_| test.frame(50) == Next::Frame);
    assert!(frames.count() < 1000);
    assert_eq!(test.at().0, 10_000);
    test.harness.move_to((LEFT - 1000.0, LANE));
    while test.frame(50) == Next::Frame {}
    assert_eq!(test.at().0, 0);
    test.harness.release();
    assert_view(&mut test, 0.0, length);
}

#[test]
fn the_navigator_drags_the_view_and_not_the_time() {
    let mut test = paused();
    test.wheel(along(0.0), 5.0, Modifiers::CONTROL);
    let (_, length) = test.view();
    let px = (RIGHT - LEFT) / 10.0;
    // By the thumb, 1 s after its start.
    test.harness.move_to((LEFT + px, NAVIGATOR));
    test.harness.press();
    test.harness.move_to((LEFT + 3.0 * px, 10.0));
    test.frame(0);
    test.harness.release();
    assert_eq!(test.at().0, 0);
    assert_view(&mut test, 2.0, 2.0 + length);
    // Beside it, its middle goes there.
    test.harness.move_to((LEFT + 7.0 * px, NAVIGATOR));
    test.harness.press();
    test.harness.release();
    let half = length / 2.0;
    assert_view(&mut test, 7.0 - half, 7.0 + half);

    // With all of it in view there is none.
    test.key(Code::Backslash);
    test.harness.move_to(Point::new(along(0.5).x, NAVIGATOR));
    test.harness.press();
    assert_near(test.seconds(), 5.0);
}

#[test]
fn a_short_thumb_is_held_by_all_that_is_drawn_of_it() {
    let mut test = paused();
    test.wheel(along(0.0), 1000.0, Modifiers::CONTROL);
    let (start, end) = test.view();
    // Six pixels are in view, of the sixteen drawn.
    test.harness.move_to((LEFT + 12.0, NAVIGATOR));
    test.harness.press();
    test.harness.release();
    assert_view(&mut test, start, end);
}

#[test]
fn a_drag_ends_with_the_windows_focus() {
    let mut test = paused();
    test.wheel(along(0.0), 10.0, Modifiers::CONTROL);
    test.harness.move_to(along(0.5));
    test.harness.press();
    test.harness.move_to((RIGHT + 30.0, LANE));
    assert_eq!(test.frame(16), Next::Frame);
    let held = test.seconds();
    test.player.window_focus(test.harness.ui_mut(), false);
    assert_eq!(test.frame(16), Next::Change);
    test.harness.move_to(along(0.5));
    assert_near(test.seconds(), held);
}

#[test]
fn a_window_too_narrow_for_it_is_drawn() {
    for width in [1.0, 24.0, 40.0, 41.0] {
        let mut test = Test::on(Track::Timeline, width);
        test.harness.settle();
        test.wheel(
            Point::new(width / 2.0, LANE),
            5.0,
            Modifiers::CONTROL,
        );
        test.frame(16);
        test.harness.settle();
    }
}

#[test]
fn it_plays_on_while_the_navigator_is_dragged() {
    let mut test = paused();
    test.wheel(along(0.0), 5.0, Modifiers::CONTROL);
    test.key(Code::Space);
    test.harness.move_to((LEFT + 10.0, NAVIGATOR));
    test.harness.press();
    // Where the drag has it, wherever the playhead is.
    test.harness.move_to((RIGHT, NAVIGATOR));
    test.frame(1000);
    assert_eq!(test.at(), (1000, true));
    test.harness.release();
    test.frame(16);
    assert!(test.view().0 < 1.1);
}

/// Copies `areas` of `from` over `onto`, both `width` pixels wide.
fn copy(
    onto: &mut [[u8; 4]],
    from: &[[u8; 4]],
    areas: &[Rect],
    width: usize,
) {
    for area in areas {
        for y in area.y0 as usize..area.y1 as usize {
            let row = y * width;
            let row = row + area.x0 as usize..row + area.x1 as usize;
            onto[row.clone()].copy_from_slice(&from[row]);
        }
    }
}

/// Whether they differ by no more than a step in each colour: an edge is
/// rounded another way in a shape of another length.
fn looks_the_same(a: &pixels::Image, b: &pixels::Image) -> bool {
    let (a, b) = (a.rgba.as_flattened(), b.rgba.as_flattened());
    a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1)
}

#[test]
fn only_what_the_playhead_crossed_is_drawn_again() {
    let mut test = paused();
    test.harness.settle();
    let mut shown = pixels::draw(&test.harness);
    // The transport's readouts change too, elsewhere.
    let top = 200.0 + 44.0;
    let steps = [0, 30, 100, 101, 5000, 4990, 9_999, 10_000, 3, 0];
    for zooms in [false, true] {
        if zooms {
            test.wheel(along(0.0), 1.0, Modifiers::CONTROL);
            test.harness.settle();
            shown = pixels::draw(&test.harness);
        }
        let mut was = test.seconds();
        for ms in steps {
            let to = Duration::from_millis(ms);
            let clock = test.player.built.unwrap().controls.clock;
            clock.update(|clock| clock.seek(to));
            test.frame(0);
            let window = test.harness.window();
            let ui = test.harness.ui();
            let areas: Vec<Rect> = ui
                .damage(window)
                .rects()
                .iter()
                .map(|area| area.expand())
                .collect();
            let is = pixels::draw(&test.harness);
            copy(&mut shown.rgba, &is.rgba, &areas, is.width);
            assert!(looks_the_same(&shown, &is), "{ms} ms, {zooms}");
            if (test.seconds() - was).abs() < 0.2 {
                let area: f64 = areas
                    .iter()
                    .filter(|area| area.y0 >= top)
                    .map(Rect::area)
                    .sum();
                assert!(area < 40.0 * 60.0, "{ms} ms: {area}");
            }
            was = test.seconds();
        }
    }
}

/// For looking at the timeline without a window: writes it to
/// `timeline-*.png` in the system's temporary folder.
///
/// ```sh
/// cargo test -p scenery_player -- --ignored
/// ```
#[test]
#[ignore = "writes images to look at"]
fn draw_the_timeline() {
    let folder = std::env::temp_dir();
    for (name, notches, width) in [
        ("whole", 0.0, WIDTH),
        ("zoomed", 5.0, WIDTH),
        ("near", 16.0, WIDTH),
        ("nearer", 19.0, WIDTH),
        ("nearest", 50.0, WIDTH),
        ("narrow", 2.0, 320.0),
    ] {
        let mut test = Test::on(Track::Timeline, width);
        test.frame(3700);
        let at = Point::new(LEFT + (width - 40.0) * 0.37, LANE);
        test.wheel(at, notches, Modifiers::CONTROL);
        test.harness.settle();
        let path = folder.join(format!("timeline-{name}.png"));
        pixels::draw(&test.harness).save(path).unwrap();
    }
}

#[test]
fn a_zoomed_view_stays_in_another_movie() {
    let set = |test: &mut Test, seconds| {
        let next = NextMovie::new();
        next.set(Blank(Duration::from_secs(seconds)));
        test.player.follow(next);
        test.frame(0);
    };
    let mut test = paused();
    // All of it stays all of it.
    set(&mut test, 20);
    assert_view(&mut test, 0.0, 20.0);
    set(&mut test, 10);

    test.wheel(along(1.0), 5.0, Modifiers::CONTROL);
    let (start, end) = test.view();
    assert_near(end, 10.0);
    set(&mut test, 20);
    assert_view(&mut test, start, end);
    // Its place is past the end of this one.
    set(&mut test, 5);
    assert_view(&mut test, 5.0 - (end - start), 5.0);
}
