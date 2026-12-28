use kurbo::Rect;
use scenery_ui::Input;
use scenery_ui::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AccessId,
    TreeId,
};
use scenery_ui::harness::Harness;
use scenery_ui::style::ColorScheme;
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{
    Code, Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
};

use super::*;
use crate::time::STEP;

mod next;
#[cfg(feature = "timeline")]
mod timeline;

/// Whatever can show the time.
const TRACKS: &[Track] = &[
    #[cfg(feature = "timeline")]
    Track::Timeline,
    Track::Slider,
];

/// This long of nothing, which changes in the first five seconds.
struct Blank(Duration);

impl Movie for Blank {
    fn duration(&self) -> Duration {
        self.0
    }
    fn background(&self) -> Color {
        Color::BLACK
    }
    fn update(&mut self, time: Duration) -> Changes {
        if time < Duration::from_secs(5) {
            Changes::Everything
        } else {
            Changes::Nothing
        }
    }
    fn paint(&mut self, _: View, _: &mut impl Sink) {}
}

const TEN_SECONDS: Blank = Blank(Duration::from_secs(10));

/// What the controls are set in.
const FONT: &str = "Fira Sans";

/// A player on a movie of 400 × 200.
struct Test {
    harness: Harness,
    player: Player<Blank>,
}

/// The middle of the time's slider, down the window. It goes from 20 to 380
/// across.
const TIME: f64 = 219.0;

impl Test {
    /// With a slider for the time.
    fn new() -> Self {
        Self::on(Track::Slider, 400.0)
    }

    /// With the time on `track`, in a window `width` wide.
    fn on(track: Track, width: f64) -> Self {
        let canvas = Size::new(width, 200.0);
        let mode = PlaybackMode::Once;
        let theme = Theme::default();
        Self::with(Player::new(
            TEN_SECONDS,
            canvas,
            mode,
            track,
            theme,
            FONT.into(),
        ))
    }

    fn with(mut player: Player<Blank>) -> Self {
        let mut harness = Harness::new();
        harness.resize(window_size(player.canvas, player.track));
        let window = harness.window();
        player.build(harness.ui_mut(), window);
        let mut test = Self { harness, player };
        test.frame(0);
        test
    }

    fn frame(&mut self, ms: u64) -> Next {
        let elapsed = Duration::from_millis(ms);
        let next = self.player.frame(self.harness.ui_mut(), elapsed);
        self.harness.wait(elapsed);
        next
    }

    /// Whether a frame `ms` later draws the movie again. The controls are,
    /// either way.
    fn draws_movie(&mut self, ms: u64) -> bool {
        let elapsed = Duration::from_millis(ms);
        self.player.frame(self.harness.ui_mut(), elapsed);
        self.harness.frame();
        let movie = Rect::new(0.0, 0.0, 400.0, 200.0);
        let ui = self.harness.ui();
        let damage = ui.damage(self.harness.window()).rects();
        assert!(!damage.is_empty());
        damage
            .iter()
            .any(|area| !area.intersect(movie).is_zero_area())
    }

    fn clock(&self) -> Playback {
        self.player.built.unwrap().controls.clock.get_untracked()
    }

    fn at(&self) -> (u128, bool) {
        let state = self.clock().state();
        (state.time.as_millis(), state.playing)
    }

    fn time(&self) -> Duration {
        self.clock().state().time
    }

    fn key(&mut self, code: Code) {
        self.key_with(code, KeyState::Down, Modifiers::empty());
    }

    fn key_with(
        &mut self,
        code: Code,
        state: KeyState,
        modifiers: Modifiers,
    ) {
        // What nodes go by: only these do something to a slider or button.
        let key = Key::Named(match code {
            Code::ArrowLeft => NamedKey::ArrowLeft,
            Code::ArrowRight => NamedKey::ArrowRight,
            Code::Home => NamedKey::Home,
            Code::End => NamedKey::End,
            Code::Enter => NamedKey::Enter,
            Code::Space => {
                self.send(
                    Key::Character(" ".into()),
                    code,
                    state,
                    modifiers,
                );
                return;
            }
            _ => NamedKey::F1,
        });
        self.send(key, code, state, modifiers);
    }

    fn send(
        &mut self,
        key: Key,
        code: Code,
        state: KeyState,
        modifiers: Modifiers,
    ) {
        let mut event = KeyboardEvent::key_down(key, code);
        event.state = state;
        event.modifiers = modifiers;
        self.harness.input(event);
    }

    /// What assistive technology is told of the control called `name`.
    fn control(&mut self, name: &str) -> (AccessId, Node) {
        let window = self.harness.window();
        self.harness.ui_mut().set_accessible(window, true);
        self.harness.frame();
        let ui = self.harness.ui_mut();
        let update = ui.take_access_update(window).unwrap();
        ui.set_accessible(window, false);
        labelled(&update.nodes, name)
    }

    fn click(&mut self, name: &str) {
        let place = self.control(name).1.bounds().unwrap();
        let middle =
            Rect::new(place.x0, place.y0, place.x1, place.y1);
        self.harness.move_to(middle.center());
        self.harness.press();
        self.harness.release();
        self.harness.settle();
    }

    fn says(&self, words: &str) -> bool {
        let ui = self.harness.ui();
        ui.descendants(self.harness.root())
            .any(|id| ui.text(id) == Some(words))
    }
}

fn labelled(
    nodes: &[(AccessId, Node)],
    name: &str,
) -> (AccessId, Node) {
    nodes
        .iter()
        .find(|(_, node)| node.label() == Some(name))
        .unwrap_or_else(|| panic!("nothing is called {name}"))
        .clone()
}

#[test]
fn it_plays_to_the_end_and_then_waits() {
    let mut test = Test::new();
    assert_eq!(test.frame(16), Next::Frame);
    assert_eq!(test.at(), (16, true));
    assert_eq!(test.frame(20_000), Next::Change);
    assert_eq!(test.at(), (10_000, false));
    // Nothing is left to draw, until it is played again.
    test.frame(0);
    assert!(test.harness.ui().next_frame().is_none());
    test.key(Code::Space);
    assert!(test.harness.ui().next_frame().is_some());
    assert_eq!(test.at(), (0, true));
}

#[test]
fn a_movie_that_stays_the_same_is_not_drawn_again() {
    for &track in TRACKS {
        let mut test = Test::on(track, 400.0);
        assert!(test.draws_movie(1000));
        assert!(!test.draws_movie(5000), "{track:?}");
    }
}

#[test]
fn arrows_step_a_little_or_with_shift_a_second() {
    let mut test = Test::new();
    test.frame(3000);
    test.key(Code::ArrowRight);
    assert_eq!(test.time(), Duration::from_secs(3) + STEP);
    assert!(!test.at().1);
    test.key(Code::ArrowLeft);
    test.key_with(Code::ArrowLeft, KeyState::Down, Modifiers::SHIFT);
    assert_eq!(test.time(), Duration::from_secs(2));
    test.key(Code::End);
    assert_eq!(test.at(), (10_000, false));
    test.key(Code::Home);
    assert_eq!(test.at(), (0, false));
    test.harness.settle();
    // Keys it has no use for draw nothing, nor do others' shortcuts.
    test.key(Code::KeyA);
    test.key_with(Code::KeyL, KeyState::Down, Modifiers::CONTROL);
    assert!(test.harness.ui().next_frame().is_none());
}

#[test]
fn space_plays_even_after_a_button_is_clicked() {
    let mut test = Test::new();
    test.frame(1000);
    test.click("Step forward");
    let time = test.time();
    test.key(Code::Space);
    assert!(test.at().1);
    test.key(Code::Space);
    // It didn't step as well, which Enter does.
    assert_eq!((test.time(), test.at().1), (time, false));
    test.key(Code::Enter);
    assert_eq!(test.time(), time + STEP);
}

#[test]
fn j_and_l_shuttle_and_step_while_k_is_held() {
    let mut test = Test::new();
    test.frame(1000);
    test.key(Code::KeyL);
    test.key(Code::KeyL);
    assert_eq!(test.clock().speed(), 4.0);
    test.frame(500);
    assert_eq!(test.at(), (3000, true));
    test.key(Code::KeyJ);
    test.frame(1000);
    assert_eq!(test.at(), (2000, true));

    // Paused by K, and played by it: they step from where it was pressed.
    let two = Duration::from_secs(2);
    test.key(Code::KeyK);
    test.key(Code::KeyL);
    assert_eq!((test.time(), test.at().1), (two + STEP, false));
    test.key(Code::KeyJ);
    test.key_with(Code::KeyK, KeyState::Up, Modifiers::empty());
    test.key(Code::KeyK);
    test.frame(100);
    test.key(Code::KeyJ);
    assert_eq!((test.time(), test.at().1), (two - STEP, false));
    test.key_with(Code::KeyK, KeyState::Up, Modifiers::empty());
    test.key(Code::KeyL);
    assert!(test.at().1);
}

#[test]
fn the_time_is_dragged_from_anywhere_once_held() {
    let mut test = Test::new();
    test.harness.move_to((200.0, TIME));
    test.harness.press();
    assert_eq!(test.at(), (5000, false));
    // Space doesn't play under it.
    test.harness.move_to((110.0, 20.0));
    test.key(Code::Space);
    assert_eq!(test.at(), (2500, false));
    test.harness.move_to((399.0, 20.0));
    assert_eq!(test.at(), (10_000, false));
    test.harness.release();
    test.harness.move_to((110.0, TIME));
    assert_eq!(test.at(), (10_000, false));
    // With its focus, arrows still go a step, not some of the way.
    test.key(Code::ArrowLeft);
    assert_eq!(test.time(), Duration::from_secs(10) - STEP);
}

#[test]
fn holding_the_thumb_pauses() {
    let mut test = Test::new();
    test.frame(5000);
    test.harness.move_to((200.0, TIME));
    test.harness.press();
    assert_eq!(test.at(), (5000, false));
}

#[test]
fn the_button_toggles_and_the_movie_ignores_presses() {
    let mut test = Test::new();
    test.click("Pause");
    assert_eq!(test.at(), (0, false));
    test.harness.move_to((200.0, 100.0));
    test.harness.press();
    test.harness.release();
    assert_eq!(test.at(), (0, false));
    test.click("Play");
    assert_eq!(test.at(), (0, true));
}

#[test]
fn a_speed_is_set_in_its_popover() {
    let mut test = Test::new();
    test.click("Playback speed 1×");
    test.click("Faster");
    assert_eq!(test.clock().speed(), 1.05);
    assert!(test.says("1.05×"));
    test.click("0.5");
    test.frame(1000);
    assert_eq!(test.at(), (500, true));

    // Its slider's keys are its own; the rest still play.
    test.click("Playback speed");
    let (time, speed) = (test.time(), test.clock().speed());
    test.key(Code::ArrowRight);
    assert_eq!(test.time(), time);
    assert!(test.clock().speed() > speed);
    test.key(Code::Space);
    assert!(!test.at().1);
}

#[test]
fn a_screen_reader_can_play_and_seek() {
    for &track in TRACKS {
        play_and_seek_by_screen_reader(Test::on(track, 400.0));
    }
}

fn play_and_seek_by_screen_reader(mut test: Test) {
    let window = test.harness.window();
    test.harness.ui_mut().set_accessible(window, true);
    test.frame(0);
    let update = |test: &mut Test| {
        test.harness.ui_mut().take_access_update(window)
    };
    let nodes = update(&mut test).unwrap().nodes;
    let (play, _) = labelled(&nodes, "Pause");
    let (time, node) = labelled(&nodes, "Time");
    assert_eq!(node.max_numeric_value(), Some(10.0));

    // It hears of the time once a second. Places it isn't told of change
    // all along.
    let updates = (0..60).filter(|_| {
        test.frame(50);
        let nodes = update(&mut test).map(|update| update.nodes);
        nodes
            .into_iter()
            .flatten()
            .any(|(_, node)| node.role() != Role::GenericContainer)
    });
    assert_eq!(updates.count(), 3);

    let ask = |test: &mut Test, target_node, action, data| {
        let request = ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data,
        };
        test.harness.input(Input::Access(request));
        test.at()
    };
    let set = |to| Some(ActionData::NumericValue(to));
    let act = Action::Click;
    assert_eq!(ask(&mut test, play, act, None), (3000, false));
    test.frame(0);
    let nodes = update(&mut test).unwrap().nodes;
    assert_eq!(labelled(&nodes, "Play").0, play);

    let act = Action::SetValue;
    assert_eq!(ask(&mut test, time, act, set(4.5)).0, 4500);
    assert_eq!(ask(&mut test, time, act, set(-1.0)).0, 0);
    assert_eq!(ask(&mut test, time, act, set(1e30)).0, 10_000);
    let act = Action::Decrement;
    assert_eq!(ask(&mut test, time, act, None).0, 9900);
}

#[test]
fn losing_the_keyboard_lets_go_of_everything() {
    for &track in TRACKS {
        let mut test = Test::on(track, 400.0);
        test.key(Code::KeyK);
        let time = test.control("Time").1.bounds().unwrap();
        let y = f64::midpoint(time.y0, time.y1);
        test.harness.move_to((200.0, y));
        test.harness.press();
        test.harness.input(Input::WindowFocus(false));
        test.player.window_focus(test.harness.ui_mut(), false);
        test.harness.move_to((110.0, y));
        assert_eq!(test.at(), (5000, false), "{track:?}");
        test.key(Code::KeyL);
        assert_eq!(test.at(), (5000, true), "{track:?}");
    }
}

#[test]
fn it_plays_on_without_the_keyboard() {
    let mut test = Test::new();
    test.frame(100);
    test.harness.input(Input::WindowFocus(false));
    test.player.window_focus(test.harness.ui_mut(), false);
    test.frame(100);
    assert_eq!(test.at(), (200, true));
}

#[test]
fn the_window_does_not_zoom() {
    let mut test = Test::new();
    let command = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    test.harness.hold(command);
    test.harness.key(Key::Character("+".into()));
    test.harness.move_to((200.0, 50.0));
    test.harness.scroll(ScrollDelta::LineDelta(0.0, 1.0));
    let window = test.harness.window();
    assert_eq!(test.harness.ui().zoom(window), 1.0);
}

#[test]
fn only_the_system_theme_follows_the_system() {
    let card = |theme, scheme| {
        let canvas = Size::new(400.0, 200.0);
        let mode = PlaybackMode::Once;
        let player = Player::new(
            TEN_SECONDS,
            canvas,
            mode,
            Track::Slider,
            theme,
            FONT.into(),
        );
        let mut test = Test::with(player);
        test.harness.ui_mut().set_color_scheme(scheme);
        test.harness.settle();
        let ui = test.harness.ui();
        let controls = ui.children(test.harness.root()).last();
        let style = ui.style(controls.unwrap()).unwrap();
        style.background_color.unwrap()
    };
    let schemes = [ColorScheme::Light, ColorScheme::Dark];
    let [dark, still_dark] = schemes.map(|s| card(Theme::Dark, s));
    let [light, still_light] = schemes.map(|s| card(Theme::Light, s));
    assert_ne!(dark, light);
    assert_eq!((still_dark, still_light), (dark, light));
    assert_eq!(
        schemes.map(|s| card(Theme::System, s)),
        [light, dark]
    );
}

#[test]
fn narrow_windows_leave_out_what_matters_least() {
    let mut test = Test::new();
    let mut shown = Vec::new();
    for width in [800.0, 500.0, 320.0] {
        test.harness.resize(Size::new(width, 300.0));
        test.harness.frame();
        let fits = |words: &str| {
            let ui = test.harness.ui();
            let mut nodes = ui.descendants(test.harness.root());
            let id = nodes.find(|&id| ui.text(id) == Some(words));
            let place = test.harness.rect(id.unwrap());
            assert!(place.x1 <= width, "{words} at {width}");
            !place.is_zero_area()
        };
        shown.push((
            fits("/ 0:10.000"),
            fits("0:00.000") && fits("1×"),
        ));
    }
    let (yes, no) = (true, false);
    assert_eq!(shown, [(yes, yes), (no, yes), (no, yes)]);
}

#[cfg(feature = "audio")]
#[test]
fn sound_without_a_device_says_so() {
    let mut player = Player::new(
        TEN_SECONDS,
        Size::new(400.0, 200.0),
        PlaybackMode::Once,
        Track::Slider,
        Theme::Dark,
        FONT.into(),
    );
    player.set_sound(Sound::NoDevice);
    let mut test = Test::with(player);
    let (_, volume) = test.control("Volume");
    assert!(volume.is_disabled());
    assert_eq!(
        volume.description(),
        Some("No audio device; playing without sound")
    );
    // Nothing to mute, nor to fail to tell.
    test.key(Code::KeyM);
    test.frame(100);
}

#[path = "../../../scenery_ui/tests/support/pixels.rs"]
mod pixels;

#[test]
fn a_window_starts_with_the_movie_at_its_own_size() {
    for &track in TRACKS {
        let mut test = Test::on(track, 400.0);
        test.harness.settle();
        let screen = test.player.built.unwrap().screen;
        let movie = Rect::new(0.0, 0.0, 400.0, 200.0);
        assert_eq!(test.harness.rect(screen), movie, "{track:?}");
    }
}

/// For looking at the controls without a window: writes them to
/// `player-*.png` in the system's temporary folder.
///
/// ```sh
/// cargo test -p scenery_player --features audio -- --ignored
/// ```
#[cfg(feature = "audio")]
#[test]
#[ignore = "writes images to look at"]
fn draw_the_controls() {
    let folder = std::env::temp_dir();
    for (width, open) in [
        (800.0, None),
        (800.0, Some("Playback speed 1×")),
        (800.0, Some("Volume")),
        (500.0, None),
        (320.0, Some("Playback speed 1×")),
        (320.0, Some("Volume")),
    ] {
        let mut harness = Harness::new();
        harness.resize(Size::new(width, 260.0));
        let root = harness.root();
        let ui = harness.ui_mut();
        ui.add_stylesheet(&theme::STYLESHEET);
        ui.mount(root, scenery_ui::div().flex_grow(1.0)).unwrap();
        ui.set_style(root, Tailwind::flex_col);
        ui.mount_view(root, || {
            let second = Duration::from_secs(10);
            let mut controls = Controls::new(
                PlaybackConfig::new(second),
                Track::Slider,
            );
            controls.volume = Some(Volume::new(Device::Open));
            controls.clock.update(|clock| {
                clock.advance(Duration::from_millis(3700));
            });
            controls.view()
        })
        .unwrap();
        let player = Player::new(
            TEN_SECONDS,
            Size::new(1.0, 1.0),
            PlaybackMode::Once,
            Track::Slider,
            Theme::Dark,
            FONT.into(),
        );
        let mut test = Test { harness, player };
        test.harness.settle();
        if let Some(name) = open {
            test.click(name);
        }
        let name = open.map_or("", |name| {
            if name == "Volume" {
                "-volume"
            } else {
                "-speed"
            }
        });
        let path = folder.join(format!("player-{width}{name}.png"));
        pixels::draw(&test.harness).save(path).unwrap();
    }
}

#[test]
fn the_controls_are_in_the_font_asked_for() {
    let font = FontFamily::from(["Missing", "monospace"]);
    let test = Test::with(Player::new(
        TEN_SECONDS,
        Size::new(400.0, 200.0),
        PlaybackMode::Once,
        Track::Slider,
        Theme::Dark,
        font.clone(),
    ));
    let screen = test.player.built.unwrap().screen;
    let style = test.harness.ui().text_style(screen).unwrap();
    assert_eq!(&*style.font_family, font.as_str());
}
