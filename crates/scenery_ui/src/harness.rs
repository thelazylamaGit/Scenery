//! A [`Ui`] with one window and no event loop or renderer, for tests.

use std::fmt::Write;
use std::time::Duration;

use kurbo::{Point, Rect, Size};
use scenery_render::DisplayList;
use scenery_text::{FIRA_SANS, FontSystem};
use ui_events::ScrollDelta;
use ui_events::keyboard::{Key, KeyState, KeyboardEvent, Modifiers};
use ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerScrollEvent, PointerState, PointerType,
    PointerUpdate,
};

use crate::element::IntoNode;
use crate::event::{Input, Outcome, ScrollPhase};
use crate::node::{NodeId, NodeKind};
use crate::ui::{Ui, WindowId};

/// A [`Ui`] with one window, driven by hand: mount nodes, run frames,
/// read the trees back as an [outline](Self::outline), and where nodes
/// were put and what the window paints, and use its mouse and keyboard.
/// Needs no window system and no GPU.
///
/// ```
/// use scenery_ui::harness::Harness;
/// use scenery_ui::{div, text};
///
/// let mut harness = Harness::new();
/// harness.mount(div().child(text("Play")).child("Stop"));
/// assert_eq!(
///     harness.outline(),
///     "window\n  div\n    text \"Play\"\n    text \"Stop\"\noverlay\n",
/// );
/// ```
#[derive(Debug)]
pub struct Harness {
    ui: Ui,
    window: WindowId,
    /// The mouse's state.
    mouse: PointerState,
    /// The modifier keys held, with the mouse and with keys.
    modifiers: Modifiers,
    /// The time frames are for, from when the harness was made.
    now: Duration,
}

/// The mouse, as `ui-events-winit` reports it.
const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

impl Harness {
    /// A UI with one empty window, set in Fira Sans so that text is as big
    /// on every computer.
    #[must_use]
    pub fn new() -> Self {
        let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
        let window = ui.add_window();
        Self {
            ui,
            window,
            mouse: PointerState::default(),
            modifiers: Modifiers::empty(),
            now: Duration::ZERO,
        }
    }

    /// The UI.
    #[must_use]
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The UI, to change.
    pub fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// The window.
    #[must_use]
    pub fn window(&self) -> WindowId {
        self.window
    }

    /// The window's content root.
    #[must_use]
    pub fn root(&self) -> NodeId {
        self.ui.content(self.window)
    }

    /// Mounts `element` as the content root's last child.
    pub fn mount(&mut self, element: impl IntoNode) -> NodeId {
        self.ui
            .mount(self.root(), element)
            .expect("the content root is live and holds children")
    }

    /// Runs a frame, at the time the last was for: no time passes.
    pub fn frame(&mut self) {
        self.ui.frame(self.now);
    }

    /// Lets `time` pass, then runs a frame.
    pub fn wait(&mut self, time: Duration) {
        self.now += time;
        self.frame();
    }

    /// Runs frames a sixtieth of a second apart, as a display would,
    /// until nothing waits for one: what moves has stopped.
    ///
    /// # Panics
    ///
    /// If something still moves after a minute.
    pub fn settle(&mut self) {
        const REFRESH: Duration = Duration::from_nanos(16_666_667);
        self.frame();
        let until = self.now + Duration::from_secs(60);
        while self.ui.next_frame().is_some() {
            assert!(self.now < until, "still moving after a minute");
            self.wait(REFRESH);
        }
    }

    /// The time frames are for, from when the harness was made.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.now
    }

    /// Sets the window's drawing area, in logical pixels, at a scale
    /// factor of one.
    pub fn resize(&mut self, size: Size) {
        self.ui.set_viewport(self.window, size, 1.0);
    }

    /// Where the last frame put `id`'s border box.
    ///
    /// # Panics
    ///
    /// If `id` was removed.
    #[must_use]
    pub fn rect(&self, id: NodeId) -> Rect {
        self.ui.rect(id).expect("the node is live")
    }

    /// What the window paints, as the last frame left it, with
    /// surface nodes left empty.
    #[must_use]
    pub fn paint(&self) -> DisplayList {
        let mut list = DisplayList::new();
        self.ui.paint(self.window, &mut list, |_, _| {});
        list
    }

    /// Sends `input` to the window.
    pub fn input(&mut self, input: impl Into<Input>) -> Outcome {
        self.ui.input(self.window, &input.into())
    }

    /// Holds exactly `modifiers` from now on.
    pub fn hold(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    fn mouse(&self) -> PointerState {
        PointerState {
            modifiers: self.modifiers,
            // Events are stamped on the frames' clock.
            time: u64::try_from(self.now.as_nanos())
                .unwrap_or(u64::MAX),
            ..self.mouse.clone()
        }
    }

    /// Moves the mouse to `point`, in logical pixels.
    pub fn move_to(&mut self, point: impl Into<Point>) -> Outcome {
        let (_, scale) = self.ui.viewport(self.window);
        let point = point.into();
        self.mouse.position.x = point.x * scale;
        self.mouse.position.y = point.y * scale;
        self.input(PointerEvent::Move(PointerUpdate {
            pointer: MOUSE,
            current: self.mouse(),
            coalesced: Vec::new(),
            predicted: Vec::new(),
        }))
    }

    /// Presses the mouse's primary button.
    pub fn press(&mut self) -> Outcome {
        self.mouse.buttons.insert(PointerButton::Primary);
        self.input(PointerEvent::Down(self.button()))
    }

    /// Releases the mouse's primary button.
    pub fn release(&mut self) -> Outcome {
        self.mouse.buttons.remove(PointerButton::Primary);
        self.input(PointerEvent::Up(self.button()))
    }

    /// Has presses from now on be the `count`th of several quick ones at
    /// one place: 2 for a double click. One on its own is 1.
    pub fn count_presses(&mut self, count: u8) {
        self.mouse.count = count;
    }

    fn button(&self) -> PointerButtonEvent {
        PointerButtonEvent {
            button: Some(PointerButton::Primary),
            pointer: MOUSE,
            state: self.mouse(),
        }
    }

    /// Moves the mouse to the middle of `id`, and clicks.
    ///
    /// # Panics
    ///
    /// If `id` was removed.
    pub fn click(&mut self, id: NodeId) -> Outcome {
        self.move_to(self.rect(id).center());
        self.press();
        self.release()
    }

    /// Turns the mouse's wheel.
    pub fn scroll(&mut self, delta: ScrollDelta) -> Outcome {
        self.input(PointerEvent::Scroll(PointerScrollEvent {
            pointer: MOUSE,
            delta,
            state: self.mouse(),
        }))
    }

    /// Scrolls by `delta` in `phase` of a gesture, as a touchpad does,
    /// at where the mouse is.
    pub fn scroll_in(
        &mut self,
        delta: ScrollDelta,
        phase: ScrollPhase,
    ) -> Outcome {
        let event = PointerScrollEvent {
            pointer: MOUSE,
            delta,
            state: self.mouse(),
        };
        self.input(Input::Scroll(event, phase))
    }

    /// Presses `key` down.
    pub fn key_down(&mut self, key: Key) -> Outcome {
        self.input(self.key_event(KeyState::Down, key))
    }

    /// Lets `key` go.
    pub fn key_up(&mut self, key: Key) -> Outcome {
        self.input(self.key_event(KeyState::Up, key))
    }

    /// Presses `key` and lets it go; what became of the press.
    pub fn key(&mut self, key: Key) -> Outcome {
        let outcome = self.key_down(key.clone());
        self.key_up(key);
        outcome
    }

    /// Presses the key of each letter of `text` in turn.
    pub fn type_text(&mut self, text: &str) {
        for letter in text.chars() {
            self.key(Key::Character(letter.to_string()));
        }
    }

    fn key_event(&self, state: KeyState, key: Key) -> KeyboardEvent {
        KeyboardEvent {
            state,
            key,
            modifiers: self.modifiers,
            ..KeyboardEvent::default()
        }
    }

    /// The window's trees, one node a line, indented by depth: its content
    /// under `window`, then its overlay under `overlay`.
    #[must_use]
    pub fn outline(&self) -> String {
        let mut out = String::new();
        let roots = [
            ("window", self.root()),
            ("overlay", self.ui.overlay(self.window)),
        ];
        for (name, root) in roots {
            out.push_str(name);
            out.push('\n');
            for child in self.ui.children(root) {
                self.write_node(&mut out, child, 1);
            }
        }
        out
    }

    fn write_node(&self, out: &mut String, id: NodeId, depth: usize) {
        let indent = depth * 2;
        let _ = match self.ui.kind(id) {
            Some(NodeKind::Div) => {
                writeln!(out, "{:indent$}div", "")
            }
            Some(NodeKind::Text) => {
                let text = self.ui.text(id).unwrap_or_default();
                writeln!(out, "{:indent$}text {text:?}", "")
            }
            Some(NodeKind::Custom) => {
                let name =
                    self.ui.widget_name(id).unwrap_or_default();
                writeln!(out, "{:indent$}custom {name}", "")
            }
            Some(NodeKind::Surface) => {
                writeln!(out, "{:indent$}surface", "")
            }
            Some(NodeKind::Field) => {
                writeln!(out, "{:indent$}field", "")
            }
            None => return,
        };
        for child in self.ui.children(id) {
            self.write_node(out, child, depth + 1);
        }
    }
}

impl Default for Harness {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Widget, custom, div};

    struct Track;
    impl Widget for Track {}

    #[test]
    fn outlines_show_both_roots_and_every_kind() {
        let mut harness = Harness::new();
        let menu =
            harness.mount(div().child("Open").child(custom(Track)));
        let overlay = harness.ui().overlay(harness.window());
        harness.ui_mut().append(overlay, menu).unwrap();
        harness.frame();
        assert_eq!(
            harness.outline(),
            "window\noverlay\n  div\n    text \"Open\"\n    custom Track\n"
        );
    }
}
