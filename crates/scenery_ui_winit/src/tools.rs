//! [`Tools`]: the developer tools of a window: where their panel is in
//! it, and which of what reaches the window is for them.

use std::time::Duration;

use kurbo::{Affine, Point, Rect, Size, Vec2};
use peniko::Color;
use scenery_render::{
    DisplayList, Paint, RoundedBox, Sink, Transformed,
};
use scenery_ui::style::CursorIcon;
use scenery_ui::ui_events::pointer::{
    PointerEvent, PointerInfo, PointerState,
};
use scenery_ui::{Input, Ui, WindowId};
use scenery_ui_devtools::{DevTools, Dock};

/// How wide the edge between the window's nodes and the panel is, in
/// logical pixels: wide enough to take hold of.
const EDGE: f64 = 4.0;

const EDGE_COLOR: Color = Color::from_rgb8(0x3a, 0x3e, 0x46);

/// How big the panel is at first, and at least, across the edge.
const SIZE: f64 = 420.0;
const LEAST: f64 = 160.0;

/// How much is left to the window's nodes at least, if there is room for
/// the panel's least too.
const LEFT: f64 = 120.0;

/// A window's developer tools.
pub(crate) struct Tools {
    tools: DevTools,
    /// The window's drawing area in physical pixels, and its scale.
    window: (Size, f64),
    /// How big the panel is to be, across the edge, in logical pixels.
    size: f64,
    /// Where everything was in the last frame.
    areas: Areas,
    /// Whether that frame moved it.
    moved: bool,
    /// The pointers that are pressed, and on what: until it lets go, a
    /// pointer's events go where its press did.
    pressed: Vec<(PointerInfo, Part)>,
    /// What the pointer that moved last is over.
    over: Option<(PointerInfo, Part)>,
    /// Whether keys go to the panel: it was pressed last.
    has_keys: bool,
}

/// What is where in the window, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Areas {
    /// The window's nodes, from the top left, so that nothing of theirs
    /// has to be moved.
    app: Size,
    /// The panel and its edge, while it is open.
    panel: Option<(Dock, Rect, Rect)>,
}

/// What a pointer's events are for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    App,
    /// The window's nodes, while one is being picked.
    Picker,
    Edge,
    Panel,
}

impl Tools {
    /// Tools for a window of `ui`, set in the fonts it has.
    pub(crate) fn new(ui: &mut Ui) -> Self {
        Self {
            tools: DevTools::new(ui.fonts_mut().clone()),
            window: (Size::ZERO, 1.0),
            size: SIZE,
            areas: Areas {
                app: Size::ZERO,
                panel: None,
            },
            moved: false,
            pressed: Vec::new(),
            over: None,
            has_keys: false,
        }
    }

    pub(crate) fn ui_mut(&mut self) -> &mut Ui {
        self.tools.ui_mut()
    }

    /// The window is now `size` physical pixels, `scale` of them to the
    /// logical one.
    pub(crate) fn resize(&mut self, size: Size, scale: f64) {
        self.window = (size, scale);
    }

    /// Where everything should be now.
    fn wanted(&self) -> Areas {
        let (all, scale) = self.window;
        if !self.tools.is_open() {
            return Areas {
                app: all,
                panel: None,
            };
        }
        let dock = self.tools.dock();
        let across = match dock {
            Dock::Bottom => all.height,
            _ => all.width,
        };
        let edge = (EDGE * scale).round().min(across);
        let most = (across / scale - EDGE - LEFT).max(LEAST);
        let size = self.size.clamp(LEAST, most) * scale;
        let size = size.round().min(across - edge);
        let app = across - edge - size;
        let (rest, whole) = (across - size, all.to_rect());
        let (app, edge, panel) = match dock {
            Dock::Bottom => (
                Size::new(all.width, app),
                Rect {
                    y0: app,
                    y1: rest,
                    ..whole
                },
                Rect { y0: rest, ..whole },
            ),
            _ => (
                Size::new(app, all.height),
                Rect {
                    x0: app,
                    x1: rest,
                    ..whole
                },
                Rect { x0: rest, ..whole },
            ),
        };
        Areas {
            app,
            panel: Some((dock, edge, panel)),
        }
    }

    /// Puts everything where it should be for the next frame, `app` of
    /// `ui` included.
    pub(crate) fn lay_out(&mut self, ui: &mut Ui, app: WindowId) {
        let wanted = self.wanted();
        self.moved = wanted != self.areas;
        self.areas = wanted;
        let scale = self.window.1;
        ui.set_viewport(app, wanted.app / scale, scale);
        if let Some((_, _, area)) = wanted.panel {
            let panel = self.tools.panel();
            let size = area.size() / scale;
            self.tools.ui_mut().set_viewport(panel, size, scale);
        } else if self.has_keys {
            self.give_keys(ui, app, false);
        }
    }

    /// Where the panel's top left is, in physical pixels.
    fn offset(&self) -> Vec2 {
        self.areas.panel.map_or(Vec2::ZERO, |(_, _, area)| {
            area.origin().to_vec2()
        })
    }

    /// Sends `input` on: to `window` of `ui`, the panel, or the tools.
    pub(crate) fn input(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        input: &Input,
    ) {
        match input {
            Input::Key(event) if self.tools.shortcut(event) => {}
            Input::Pointer(event) => {
                self.pointer(ui, window, event);
            }
            Input::Scroll(scroll, phase) => {
                // What is out of view can be scrolled to while picking.
                if self.part_at(&scroll.state) == Part::Panel {
                    let mut scroll = scroll.clone();
                    shift(&mut scroll.state, self.offset());
                    self.send_panel(&Input::Scroll(scroll, *phase));
                } else {
                    ui.input(window, input);
                }
            }
            Input::WindowFocus(gained) => {
                if !gained {
                    // Their releases may go to another window.
                    self.pressed.clear();
                }
                self.send_keys(ui, window, input);
            }
            Input::Key(_) | Input::Text(_) => {
                self.send_keys(ui, window, input);
            }
            _ => {
                ui.input(window, input);
            }
        }
    }

    fn send_panel(&mut self, input: &Input) {
        let panel = self.tools.panel();
        self.tools.ui_mut().input(panel, input);
    }

    /// Sends `input` to what has the keyboard.
    fn send_keys(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        input: &Input,
    ) {
        if self.has_keys {
            self.send_panel(input);
        } else {
            ui.input(window, input);
        }
    }

    /// Has keys go to the panel, or to `window` again. The other loses
    /// the keyboard, as a window does.
    fn give_keys(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        to_panel: bool,
    ) {
        if self.has_keys != to_panel {
            self.send_keys(ui, window, &Input::WindowFocus(false));
            self.has_keys = to_panel;
            self.send_keys(ui, window, &Input::WindowFocus(true));
        }
    }

    /// What is under a pointer in `state`.
    fn part_at(&self, state: &PointerState) -> Part {
        let at = Point::new(state.position.x, state.position.y);
        match self.areas.panel {
            Some((_, _, panel)) if panel.contains(at) => Part::Panel,
            Some((_, edge, _)) if edge.contains(at) => Part::Edge,
            _ if self.tools.is_picking() => Part::Picker,
            _ => Part::App,
        }
    }

    fn pointer(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        event: &PointerEvent,
    ) {
        let (info, state) = match event {
            PointerEvent::Down(e) | PointerEvent::Up(e) => {
                (e.pointer, Some(&e.state))
            }
            PointerEvent::Move(e) => (e.pointer, Some(&e.current)),
            PointerEvent::Scroll(e) => (e.pointer, Some(&e.state)),
            PointerEvent::Gesture(e) => (e.pointer, Some(&e.state)),
            PointerEvent::Enter(info)
            | PointerEvent::Leave(info)
            | PointerEvent::Cancel(info) => (*info, None),
        };
        let held = self.pressed.iter().position(|(p, _)| *p == info);
        let before =
            self.over.filter(|(p, _)| *p == info).map(|(_, at)| at);
        let part = match (held, state) {
            (Some(held), _) => self.pressed[held].1,
            (None, Some(state)) => self.part_at(state),
            (None, None) => before.unwrap_or(Part::App),
        };
        if let Some(before) = before
            && before != part
        {
            self.leave(ui, window, before, part, info);
        }
        self.over = match event {
            PointerEvent::Leave(_) | PointerEvent::Cancel(_) => None,
            _ => Some((info, part)),
        };
        match (event, held) {
            (PointerEvent::Down(_), None) => {
                self.pressed.push((info, part));
            }
            (PointerEvent::Up(e), Some(held))
                if e.state.buttons.is_empty() =>
            {
                self.pressed.swap_remove(held);
            }
            (PointerEvent::Cancel(_), Some(held)) => {
                self.pressed.swap_remove(held);
            }
            _ => {}
        }
        match part {
            Part::App => {
                if let PointerEvent::Down(_) = event {
                    self.give_keys(ui, window, false);
                }
                ui.input(window, &Input::Pointer(event.clone()));
            }
            Part::Picker => match event {
                PointerEvent::Scroll(_)
                | PointerEvent::Gesture(_) => {
                    ui.input(window, &Input::Pointer(event.clone()));
                }
                PointerEvent::Leave(_) => {
                    self.leave(ui, window, part, Part::Edge, info);
                }
                _ if self.tools.is_picking() => {
                    self.tools.point(ui, window, event);
                }
                // The rest of the press that picked.
                _ => {}
            },
            Part::Edge => {
                if held.is_some()
                    && let PointerEvent::Move(update) = event
                {
                    self.drag_edge(&update.current);
                }
            }
            Part::Panel => {
                if let PointerEvent::Down(_) = event {
                    self.give_keys(ui, window, true);
                }
                let event = shifted(event, self.offset());
                self.send_panel(&Input::Pointer(event));
            }
        }
    }

    /// Tells `from` that the pointer went `to` another.
    fn leave(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        from: Part,
        to: Part,
        info: PointerInfo,
    ) {
        let event = PointerEvent::Leave(info);
        if from == Part::Picker {
            self.tools.point(ui, window, &event);
        }
        match (from, to) {
            // What is hovered as picking starts stays so, to be looked
            // at like that.
            (Part::App, Part::Picker) | (Part::Picker, Part::App) => {
            }
            (Part::App | Part::Picker, _) => {
                ui.input(window, &Input::Pointer(event));
            }
            (Part::Panel, _) => {
                self.send_panel(&Input::Pointer(event));
            }
            (Part::Edge, _) => {}
        }
    }

    /// Has the edge follow a pointer in `state` that holds it.
    fn drag_edge(&mut self, state: &PointerState) {
        let Some((dock, ..)) = self.areas.panel else {
            return;
        };
        let (all, scale) = self.window;
        let size = match dock {
            Dock::Bottom => all.height - state.position.y,
            _ => all.width - state.position.x,
        };
        self.size = size / scale - EDGE / 2.0;
    }

    /// The pointer to show, or none, where that isn't for the window's
    /// nodes to say.
    pub(crate) fn cursor(&mut self) -> Option<Option<CursorIcon>> {
        let dock = self.areas.panel.map(|(dock, ..)| dock);
        match self.over?.1 {
            Part::App => None,
            Part::Picker => Some(Some(CursorIcon::Default)),
            Part::Edge => Some(Some(match dock {
                Some(Dock::Bottom) => CursorIcon::RowResize,
                _ => CursorIcon::ColResize,
            })),
            Part::Panel => {
                let panel = self.tools.panel();
                Some(self.tools.ui_mut().cursor(panel))
            }
        }
    }

    /// The panel's nodes, their window, and how far it is moved in
    /// logical pixels, if what is typed goes there.
    #[cfg(feature = "text-input")]
    pub(crate) fn typing(&self) -> Option<(&Ui, WindowId, Vec2)> {
        let offset = self.offset() / self.window.1;
        self.has_keys
            .then(|| (self.tools.ui(), self.tools.panel(), offset))
    }

    /// Readies the tools' frame for `now`, after `ui`'s.
    pub(crate) fn frame(
        &mut self,
        ui: &mut Ui,
        window: WindowId,
        now: Duration,
    ) {
        self.tools.frame(ui, window, now);
    }

    /// Drawing the last frame took the CPU `took`.
    pub(crate) fn drew(&mut self, took: Duration) {
        self.tools.drew(took);
    }

    /// Adds what the last frame changed to `damage`, in physical pixels.
    pub(crate) fn add_damage(&self, damage: &mut Vec<Rect>) {
        if self.moved {
            damage.clear();
            damage.push(self.window.0.to_rect());
            return;
        }
        let ui = self.tools.ui();
        let mut add = |window, offset| {
            let scale = Affine::scale(ui.viewport(window).1);
            let changed = ui.damage(window).rects().iter();
            damage.extend(
                changed
                    .map(|&r| scale.transform_rect_bbox(r) + offset),
            );
        };
        add(self.tools.over(), Vec2::ZERO);
        if self.areas.panel.is_some() {
            add(self.tools.panel(), self.offset());
        }
    }

    /// Paints the tools, over the window's nodes and beside them.
    pub(crate) fn paint(
        &self,
        areas: Option<&[Rect]>,
        list: &mut DisplayList,
    ) {
        let mut paint = |window, areas: Option<&[Rect]>, offset| {
            let ui = self.tools.ui();
            let list = &mut Transformed::new(
                list,
                Affine::translate(offset),
            );
            match areas {
                Some(areas) => {
                    ui.paint_areas(window, areas, list, |_, _| {});
                }
                None => ui.paint(window, list, |_, _| {}),
            }
        };

        paint(self.tools.over(), areas, Vec2::ZERO);
        let Some((_, edge, _)) = self.areas.panel else {
            return;
        };
        let offset = self.offset();
        let moved: Option<Vec<Rect>> = areas
            .map(|areas| areas.iter().map(|&r| r - offset).collect());
        paint(self.tools.panel(), moved.as_deref(), offset);
        list.rect(
            Affine::IDENTITY,
            RoundedBox::sharp(edge),
            Paint {
                fill: Some(EDGE_COLOR.into()),
                stroke: None,
            },
        );
    }

    /// When the tools' next frame is due, on the clock frames are for.
    pub(crate) fn next_frame(&self) -> Option<Duration> {
        if self.wanted() != self.areas {
            return Some(Duration::ZERO);
        }
        self.tools.ui().next_frame()
    }
}

/// `event` as a window whose top left is at `offset` has it.
fn shifted(event: &PointerEvent, offset: Vec2) -> PointerEvent {
    let mut event = event.clone();
    match &mut event {
        PointerEvent::Down(e) | PointerEvent::Up(e) => {
            shift(&mut e.state, offset);
        }
        PointerEvent::Move(e) => {
            let others =
                e.coalesced.iter_mut().chain(&mut e.predicted);
            for state in others.chain([&mut e.current]) {
                shift(state, offset);
            }
        }
        PointerEvent::Scroll(e) => shift(&mut e.state, offset),
        PointerEvent::Gesture(e) => shift(&mut e.state, offset),
        PointerEvent::Enter(_)
        | PointerEvent::Leave(_)
        | PointerEvent::Cancel(_) => {}
    }
    event
}

fn shift(state: &mut PointerState, offset: Vec2) {
    state.position.x -= offset.x;
    state.position.y -= offset.y;
}

#[cfg(test)]
mod tests {
    use scenery_ui::style::Styled;
    use scenery_ui::ui_events::keyboard::{
        Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
    };
    use scenery_ui::ui_events::pointer::{
        PointerButton, PointerButtonEvent, PointerButtons, PointerId,
        PointerType, PointerUpdate,
    };
    use scenery_ui::{Flags, NodeBuilder, NodeId, div};

    use super::*;

    const MOUSE: PointerInfo = PointerInfo {
        pointer_id: Some(PointerId::PRIMARY),
        persistent_device_id: None,
        pointer_type: PointerType::Mouse,
    };

    /// A window of 1000 × 600 at a scale of 2, all one node.
    struct Bench {
        ui: Ui,
        window: WindowId,
        node: NodeId,
        tools: Tools,
        state: PointerState,
    }

    impl Bench {
        fn new() -> Self {
            let mut ui = Ui::new();
            let window = ui.add_window();
            let root = ui.content(window);
            let node = ui.mount(root, div().focusable(true)).unwrap();
            ui.set_style(node, |s| {
                s.height(scenery_ui::style::pct(100.0))
            });
            let mut tools = Tools::new(&mut ui);
            tools.resize(Size::new(2000.0, 1200.0), 2.0);
            let mut bench = Self {
                ui,
                window,
                node,
                tools,
                state: PointerState::default(),
            };
            bench.frame();
            bench
        }

        fn frame(&mut self) {
            self.tools.lay_out(&mut self.ui, self.window);
            self.ui.frame(Duration::ZERO);
            self.tools.frame(
                &mut self.ui,
                self.window,
                Duration::ZERO,
            );
        }

        fn input(&mut self, input: impl Into<Input>) {
            self.tools.input(
                &mut self.ui,
                self.window,
                &input.into(),
            );
        }

        fn move_to(&mut self, x: f64, y: f64) {
            (self.state.position.x, self.state.position.y) = (x, y);
            self.input(PointerEvent::Move(PointerUpdate {
                pointer: MOUSE,
                current: self.state.clone(),
                coalesced: Vec::new(),
                predicted: Vec::new(),
            }));
        }

        fn button(&mut self, down: bool) {
            self.state.buttons = PointerButtons::default();
            if down {
                self.state.buttons.insert(PointerButton::Primary);
            }
            let event = PointerButtonEvent {
                button: Some(PointerButton::Primary),
                pointer: MOUSE,
                state: self.state.clone(),
            };
            self.input(match down {
                true => PointerEvent::Down(event),
                false => PointerEvent::Up(event),
            });
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.input(KeyboardEvent {
                state: KeyState::Down,
                key,
                modifiers,
                ..KeyboardEvent::default()
            });
        }

        fn pick(&mut self) {
            self.key(
                Key::Character("C".into()),
                Modifiers::CONTROL | Modifiers::SHIFT,
            );
        }

        fn has(&self, flag: Flags) -> bool {
            self.ui.flags(self.node).unwrap().contains(flag)
        }

        fn app_width(&self) -> f64 {
            self.ui.viewport(self.window).0.width
        }
    }

    #[test]
    fn a_press_and_its_release_go_to_the_same_side() {
        let mut b = Bench::new();
        b.move_to(10.0, 10.0);
        b.button(true);
        assert!(b.has(Flags::ACTIVE));
        // The application's press is released, though picking began.
        b.pick();
        b.button(false);
        assert!(!b.has(Flags::ACTIVE));
        // The one that picks isn't seen, nor its release after it.
        b.button(true);
        assert!(!b.has(Flags::ACTIVE));
        assert_eq!(b.tools.tools.selected(), Some(b.node));
        b.button(false);
        b.button(true);
        assert!(b.has(Flags::ACTIVE));
    }

    #[test]
    fn the_panel_takes_room_and_its_edge_is_dragged() {
        let mut b = Bench::new();
        assert_eq!(b.app_width(), 1000.0);
        let f12 = Key::Named(NamedKey::F12);
        b.key(f12.clone(), Modifiers::empty());
        assert!(b.tools.next_frame().is_some());
        b.frame();
        assert_eq!(b.app_width(), 1000.0 - SIZE - EDGE);
        let mut damage = vec![Rect::ZERO];
        b.tools.add_damage(&mut damage);
        assert_eq!(damage, [Rect::new(0.0, 0.0, 2000.0, 1200.0)]);

        // By its middle, and past the least that is left.
        b.move_to(2000.0 - 2.0 * (SIZE + EDGE / 2.0), 50.0);
        assert_eq!(
            b.tools.cursor(),
            Some(Some(CursorIcon::ColResize))
        );
        b.button(true);
        b.move_to(1000.0, 50.0);
        b.frame();
        assert_eq!(b.app_width(), 500.0 - EDGE / 2.0);
        b.move_to(-300.0, 50.0);
        b.frame();
        assert_eq!(b.app_width(), LEFT);
        b.button(false);
        assert!(!b.has(Flags::HOVER) && !b.has(Flags::ACTIVE));

        b.key(f12, Modifiers::empty());
        b.frame();
        assert_eq!(b.app_width(), 1000.0);
    }

    #[test]
    fn pointers_and_keys_go_to_the_side_they_are_for() {
        let mut b = Bench::new();
        b.key(Key::Named(NamedKey::F12), Modifiers::empty());
        b.frame();
        b.move_to(10.0, 10.0);
        b.button(true);
        b.button(false);
        assert!(b.has(Flags::HOVER) && b.has(Flags::FOCUS));
        assert_eq!(b.tools.cursor(), None);

        // On to the panel's own buttons, which are in its own pixels.
        let panel = b.tools.tools.panel();
        let ui = b.tools.tools.ui();
        let root = ui.content(panel);
        let close = ui
            .descendants(root)
            .find(|&id| ui.text(id) == Some("Close"))
            .expect("it can be closed");
        let at = ui.rect(close).unwrap().center().to_vec2() * 2.0;
        let at = at + b.tools.offset();
        b.move_to(at.x, at.y);
        assert!(!b.has(Flags::HOVER));
        assert_eq!(b.tools.cursor(), Some(Some(CursorIcon::Pointer)));
        b.button(true);
        assert!(b.tools.has_keys);
        b.button(false);
        b.frame();
        // Closed, it gives the keyboard back.
        assert_eq!(b.app_width(), 1000.0);
        assert!(!b.tools.has_keys);
    }
}
