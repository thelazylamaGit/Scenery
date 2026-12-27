//! [`Player`]: a movie above its playback controls, as an app that a
//! window or a headless capture shows, drawing exactly the same frames.

use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_render::{Changes, Movie, Sink, View};
use scenery_text::FIRA_SANS;
use scenery_ui::style::{Styled, Tailwind, px};
use scenery_ui::{
    Flags, Handlers, NodeBuilder, NodeId, Role, SurfaceSlot, Ui,
    WindowId, custom, surface,
};
use scenery_ui_winit::{App, Next};

use crate::playback::{Command, PlaybackControls};
use crate::{PlaybackConfig, PlaybackMode, PlaybackState};

/// Plays `movie`, scaled from its canvas to fit the window, with controls
/// below it.
pub(crate) struct Player<M> {
    movie: M,
    /// The size the movie is made for, centred on the origin.
    canvas: Size,
    mode: PlaybackMode,
    nodes: Option<Nodes>,
    /// The time the movie is at, once it is at one.
    shown: Option<Duration>,
    /// The movie's sound, driven by the clock.
    #[cfg(feature = "audio")]
    audio: Option<crate::audio::AudioSync>,
}

/// The nodes the player has in its window.
#[derive(Clone, Copy)]
struct Nodes {
    /// Where the movie is painted.
    screen: NodeId,
    /// The [`PlaybackControls`], which hold the clock.
    controls: NodeId,
}

impl<M: Movie> Player<M> {
    pub(crate) fn new(
        movie: M,
        canvas: Size,
        mode: PlaybackMode,
    ) -> Self {
        Self {
            movie,
            canvas,
            mode,
            nodes: None,
            shown: None,
            #[cfg(feature = "audio")]
            audio: None,
        }
    }

    /// Plays its sound with `audio`.
    #[cfg(feature = "audio")]
    pub(crate) fn set_audio(
        &mut self,
        audio: Option<crate::audio::AudioSync>,
    ) {
        self.audio = audio;
    }

    /// Has the controls carry out `command`.
    pub(crate) fn send(&self, ui: &mut Ui, command: Command) {
        if let Some(nodes) = self.nodes {
            send(ui, nodes.controls, command);
        }
    }

    /// Where playback is, or nowhere before it is built.
    fn playback(&self, ui: &Ui) -> Option<PlaybackState> {
        let controls = self.nodes?.controls;
        ui.widget(controls)
            .map(|controls: &PlaybackControls| controls.state())
    }
}

/// The starting size of a window on a movie made for `canvas`: that, with
/// room for the controls below it.
pub(crate) fn window_size(canvas: Size) -> Size {
    canvas + Size::new(0.0, PlaybackControls::HEIGHT)
}

/// The least a window that starts `window` big can be resized to: enough to
/// use the controls and still see the movie, unless it starts smaller.
pub(crate) fn min_window_size(window: Size) -> Size {
    window.min(Size::new(240.0, 3.0 * PlaybackControls::HEIGHT))
}

/// Has the controls at `id` carry out `command`.
fn send(ui: &mut Ui, id: NodeId, command: Command) {
    if let Some(controls) = ui.widget_mut::<PlaybackControls>(id) {
        controls.run(command);
    }
}

impl<M: Movie> App for Player<M> {
    fn build(&mut self, ui: &mut Ui, window: WindowId) {
        // What the controls are set in, in captures as in windows. Movies
        // with text hold it already.
        ui.fonts_mut().register_font(FIRA_SANS[0]);
        let config = PlaybackConfig::new(self.movie.duration())
            .with_mode(self.mode);
        let root = ui.content(window);
        ui.set_style(root, Tailwind::flex_col);
        let screen = ui
            .mount(
                root,
                surface()
                    .flex_grow(1.0)
                    .role(Role::Video)
                    .aria_label("Movie"),
            )
            .expect("the root holds children");
        let controls = custom(PlaybackControls::new(config))
            .height(px(PlaybackControls::HEIGHT))
            .flex_shrink(0.0);
        let controls = ui
            .mount(root, controls)
            .expect("the root holds children");
        // On the root, which hears keys whatever has focus.
        let keys = Handlers::new().on_key(move |cx, key| {
            if let Some(command) = Command::of(key) {
                cx.defer(move |ui| send(ui, controls, command));
            }
        });
        ui.add_handlers(root, keys);
        self.nodes = Some(Nodes { screen, controls });
    }

    fn frame(&mut self, ui: &mut Ui, elapsed: Duration) -> Next {
        let (Some(nodes), Some(before)) =
            (self.nodes, self.playback(ui))
        else {
            return Next::Change;
        };
        if before.playing && !elapsed.is_zero() {
            self.send(ui, Command::Advance(elapsed));
        }
        let Some(now) = self.playback(ui) else {
            return Next::Change;
        };
        #[cfg(feature = "audio")]
        if let Some(audio) = &mut self.audio {
            audio.update(before, now);
        }
        if self.shown.replace(now.time) != Some(now.time)
            && self.movie.update(now.time) != Changes::Nothing
        {
            ui.mark_dirty(nodes.screen, Flags::PAINT);
        }
        if now.playing {
            Next::Frame
        } else {
            Next::Change
        }
    }

    fn paint(&mut self, slot: SurfaceSlot, sink: &mut impl Sink) {
        let view = View {
            viewport: slot.viewport(),
            canvas: self.canvas,
            scale_factor: slot.scale_factor,
        };
        // As the frame before it left it.
        self.movie.paint(view, sink);
    }

    fn background(&self) -> Color {
        self.movie.background()
    }

    fn window_focus(&mut self, ui: &mut Ui, focused: bool) {
        if focused {
            return;
        }
        self.send(ui, Command::Pause);
        // At once: a minimised window may draw no frame to do it.
        #[cfg(feature = "audio")]
        if let Some(now) = self.playback(ui)
            && let Some(audio) = &mut self.audio
        {
            audio.update(now, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Rect;
    use scenery_render::DisplayList;
    use scenery_ui::Input;
    use scenery_ui::accesskit::{
        Action, ActionData, ActionRequest, Node, TreeId,
    };
    use scenery_ui::ui_events::keyboard::{
        Code, Key, KeyState, KeyboardEvent, NamedKey,
    };
    use scenery_ui::ui_events::pointer::{
        PointerButton, PointerButtonEvent, PointerEvent, PointerId,
        PointerInfo, PointerState, PointerType, PointerUpdate,
    };

    use super::*;

    /// Ten seconds of nothing, which changes in the first five.
    struct Blank;

    impl Movie for Blank {
        fn duration(&self) -> Duration {
            Duration::from_secs(10)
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

    /// A player in a 400 × 256 window at twice the pixels.
    struct Test {
        ui: Ui,
        window: WindowId,
        player: Player<Blank>,
        mouse: PointerState,
        /// The time frames are for.
        now: Duration,
    }

    impl Test {
        fn new() -> Self {
            let mut ui = Ui::new();
            let window = ui.add_window();
            let mut player = Player::new(
                Blank,
                Size::new(400.0, 200.0),
                PlaybackMode::Once,
            );
            player.build(&mut ui, window);
            let size = window_size(player.canvas);
            ui.set_viewport(window, size, 2.0);
            let mouse = PointerState::default();
            let mut test = Self {
                ui,
                window,
                player,
                mouse,
                now: Duration::ZERO,
            };
            test.frame(0);
            test
        }

        fn frame(&mut self, ms: u64) -> Next {
            let elapsed = Duration::from_millis(ms);
            let next = self.player.frame(&mut self.ui, elapsed);
            self.now += elapsed;
            self.ui.frame(self.now);
            let mut list = DisplayList::new();
            let player = &mut self.player;
            self.ui.paint(self.window, &mut list, |slot, sink| {
                player.paint(slot, sink);
            });
            next
        }

        fn at(&self) -> (u128, bool) {
            let at = self.player.playback(&self.ui).unwrap();
            (at.time.as_millis(), at.playing)
        }

        fn key(&mut self, code: Code, repeat: bool) {
            let mut event = KeyboardEvent::key_down(
                Key::Named(NamedKey::F1),
                code,
            );
            event.repeat = repeat;
            event.state = KeyState::Down;
            self.ui.input(self.window, &Input::Key(event));
        }

        /// The mouse at `x`, `y` in the window, in logical pixels.
        fn moved(&mut self, x: f64, y: f64) {
            self.mouse.position = (2.0 * x, 2.0 * y).into();
            self.pointer(|pointer, current| {
                PointerEvent::Move(PointerUpdate {
                    pointer,
                    current,
                    coalesced: Vec::new(),
                    predicted: Vec::new(),
                })
            });
        }

        fn pressed(&mut self) {
            self.mouse.buttons.insert(PointerButton::Primary);
            self.button(PointerEvent::Down);
        }

        fn released(&mut self) {
            self.mouse.buttons.remove(PointerButton::Primary);
            self.button(PointerEvent::Up);
        }

        fn button(
            &mut self,
            event: fn(PointerButtonEvent) -> PointerEvent,
        ) {
            self.pointer(|pointer, state| {
                event(PointerButtonEvent {
                    button: Some(PointerButton::Primary),
                    pointer,
                    state,
                })
            });
        }

        fn pointer(
            &mut self,
            event: impl FnOnce(PointerInfo, PointerState) -> PointerEvent,
        ) {
            let info = PointerInfo {
                pointer_id: Some(PointerId::PRIMARY),
                persistent_device_id: None,
                pointer_type: PointerType::Mouse,
            };
            let event = event(info, self.mouse.clone());
            self.ui.input(self.window, &Input::Pointer(event));
        }
    }

    #[test]
    fn it_plays_to_the_end_and_then_waits() {
        let mut test = Test::new();
        assert_eq!(test.frame(16), Next::Frame);
        assert_eq!(test.at(), (16, true));
        assert_eq!(test.frame(20_000), Next::Change);
        assert_eq!(test.at(), (10_000, false));
        // Nothing is left to draw, until it is played again.
        assert!(!test.ui.next_frame().is_some());
        test.key(Code::Space, false);
        assert!(test.ui.next_frame().is_some());
        assert_eq!(test.at(), (0, true));
    }

    #[test]
    fn a_movie_that_stays_the_same_is_not_drawn_again() {
        let mut test = Test::new();
        let movie = Rect::new(0.0, 0.0, 400.0, 200.0);
        let drawn = |test: &Test| {
            let damage = test.ui.damage(test.window).rects();
            damage
                .iter()
                .any(|area| !area.intersect(movie).is_zero_area())
        };
        test.frame(16);
        assert!(drawn(&test));
        test.frame(5000);
        assert!(!drawn(&test));
        // The controls still are.
        assert!(!test.ui.damage(test.window).is_empty());
    }

    #[test]
    fn keys_play_step_and_jump() {
        let mut test = Test::new();
        test.frame(1000);
        test.key(Code::Space, false);
        assert_eq!(test.at(), (1000, false));
        // Held, it doesn't flicker between the two.
        test.key(Code::Space, true);
        assert_eq!(test.at(), (1000, false));
        test.key(Code::ArrowLeft, true);
        assert_eq!(test.at(), (750, false));
        test.key(Code::ArrowRight, false);
        test.key(Code::ArrowRight, false);
        assert_eq!(test.at(), (1250, false));
        test.key(Code::End, false);
        assert_eq!(test.at(), (10_000, false));
        test.key(Code::Home, false);
        assert_eq!(test.at(), (0, false));
        test.frame(0);
        // Keys it has no use for draw nothing.
        test.key(Code::KeyA, false);
        assert!(!test.ui.next_frame().is_some());
    }

    #[test]
    fn the_bar_is_dragged_from_60_to_24_before_the_edge() {
        let mut test = Test::new();
        test.moved(218.0, 240.0);
        test.pressed();
        assert_eq!(test.at(), (5000, false));
        // Anywhere, once held; and Space doesn't play under it.
        test.moved(139.0, 20.0);
        test.key(Code::Space, false);
        assert_eq!(test.at(), (2500, false));
        test.moved(390.0, 20.0);
        assert_eq!(test.at(), (10_000, false));
        test.released();
        test.moved(139.0, 240.0);
        assert_eq!(test.at(), (10_000, false));
    }

    #[test]
    fn the_button_toggles_and_the_movie_ignores_presses() {
        let mut test = Test::new();
        test.moved(27.0, 230.0);
        test.pressed();
        assert_eq!(test.at(), (0, false));
        test.released();
        test.moved(200.0, 100.0);
        test.pressed();
        test.released();
        assert_eq!(test.at(), (0, false));
    }

    #[test]
    fn a_screen_reader_can_play_and_seek() {
        let mut test = Test::new();
        test.ui.set_accessible(test.window, true);
        test.frame(0);
        let update = test.ui.take_access_update(test.window).unwrap();
        let (play, _) = labelled(&update.nodes, "Pause");
        let (time, node) = labelled(&update.nodes, "Time");
        assert_eq!(node.max_numeric_value(), Some(10.0));

        // It hears of the time once a second.
        let updates = (0..60).filter(|_| {
            test.frame(50);
            test.ui.take_access_update(test.window).is_some()
        });
        assert_eq!(updates.count(), 3);

        let ask = |test: &mut Test, target_node, action, data| {
            let request = ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node,
                data,
            };
            test.ui.input(test.window, &Input::Access(request));
            test.at()
        };
        let set = |to| Some(ActionData::NumericValue(to));
        let act = Action::Click;
        assert_eq!(ask(&mut test, play, act, None), (3000, false));
        test.frame(0);
        let update = test.ui.take_access_update(test.window).unwrap();
        assert_eq!(labelled(&update.nodes, "Play").0, play);

        let act = Action::SetValue;
        assert_eq!(ask(&mut test, time, act, set(4.5)).0, 4500);
        assert_eq!(ask(&mut test, time, act, set(-1.0)).0, 0);
        assert_eq!(ask(&mut test, time, act, set(1e30)).0, 10_000);
        let act = Action::Decrement;
        assert_eq!(ask(&mut test, time, act, None).0, 9750);
    }

    fn labelled<'a, Id: Copy>(
        nodes: &'a [(Id, Node)],
        label: &str,
    ) -> (Id, &'a Node) {
        let mut nodes = nodes.iter();
        let (id, node) = nodes
            .find(|(_, node)| node.label() == Some(label))
            .unwrap();
        (*id, node)
    }

    #[test]
    fn losing_the_keyboard_pauses_and_lets_go_of_the_bar() {
        let mut test = Test::new();
        test.moved(218.0, 240.0);
        test.pressed();
        test.ui.input(test.window, &Input::WindowFocus(false));
        test.player.window_focus(&mut test.ui, false);
        test.moved(139.0, 240.0);
        assert_eq!(test.at(), (5000, false));
        test.key(Code::Space, false);
        assert_eq!(test.at(), (5000, true));
    }
}
