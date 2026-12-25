//! Picking a node, and what is drawn over it.

use kurbo::{Point, Rect, Size};
use peniko::Color;
use scenery_render_vello_cpu::Renderer;
use scenery_ui::harness::Harness;
use scenery_ui::scenery_text::{FIRA_SANS, FontSystem};
use scenery_ui::style::{PointerEvents, Styled, Tailwind, px};
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
};
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerState, PointerType, PointerUpdate,
};
use scenery_ui::{Div, NodeId, NodeKind, ParentBuilder, div, text};
use scenery_ui_devtools::DevTools;

const RED: Color = Color::from_rgb8(255, 0, 0);

struct Bench {
    app: Harness,
    tools: DevTools,
}

impl Bench {
    fn new(view: Div) -> (Self, NodeId) {
        let mut app = Harness::new();
        app.resize(Size::new(200.0, 160.0));
        let id = app.mount(view);
        let mut fonts = FontSystem::new();
        for file in FIRA_SANS {
            assert!(fonts.register_font(file), "it is a font");
        }
        let tools = DevTools::new(fonts);
        let mut bench = Self { app, tools };
        bench.frame();
        (bench, id)
    }

    fn frame(&mut self) {
        self.app.frame();
        let (now, window) = (self.app.now(), self.app.window());
        self.tools.frame(self.app.ui_mut(), window, now);
    }

    fn send(&mut self, event: PointerEvent) {
        let (ui, window) = (self.app.ui(), self.app.window());
        self.tools.point(ui, window, &event);
        self.frame();
    }

    fn move_to(&mut self, x: f64, y: f64) {
        self.send(PointerEvent::Move(PointerUpdate {
            pointer: MOUSE,
            current: at(x, y),
            coalesced: Vec::new(),
            predicted: Vec::new(),
        }));
    }

    fn press(&mut self, x: f64, y: f64) {
        self.send(PointerEvent::Down(PointerButtonEvent {
            button: Some(PointerButton::Primary),
            pointer: MOUSE,
            state: at(x, y),
        }));
    }

    /// The colour at a pixel of what the tools draw over white.
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.draw()[y * 200 + x]
    }

    fn draw(&self) -> Vec<[u8; 4]> {
        let mut renderer = Renderer::new(200, 160);
        let (ui, over) = (self.tools.ui(), self.tools.over());
        ui.paint(over, &mut renderer, |_, _| {});
        let mut rgba = vec![[0; 4]; 200 * 160];
        renderer.render(Color::WHITE, rgba.as_flattened_mut());
        rgba
    }

    /// What the label says, and where it is.
    fn label(&self) -> Option<(String, Rect)> {
        let ui = self.tools.ui();
        let root = ui.content(self.tools.over());
        let nodes = ui.inspect_tree(root).expect("a root").nodes;
        let texts: Vec<_> = nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Text)
            .collect();
        let words: Vec<_> =
            texts.iter().filter_map(|t| t.text.as_deref()).collect();
        let label = ui.parent(texts.first()?.id)?;
        Some((words.join(" "), ui.rect(label)?))
    }
}

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

fn at(x: f64, y: f64) -> PointerState {
    let mut state = PointerState::default();
    (state.position.x, state.position.y) = (x, y);
    state
}

fn key(key: Key, modifiers: Modifiers) -> KeyboardEvent {
    KeyboardEvent {
        state: KeyState::Down,
        key,
        modifiers,
        ..KeyboardEvent::default()
    }
}

/// 60 × 40 at 20,20, with sides of 10, 4 and 6 for its margin, border and
/// padding.
fn card() -> Div {
    div()
        .width(px(60.0))
        .height(px(40.0))
        .margin(px(10.0))
        .border_width(px(4.0))
        .padding(px(6.0))
}

#[test]
fn each_box_of_what_is_under_the_pointer_has_its_colour() {
    let (mut bench, _) =
        Bench::new(div().padding(px(10.0)).child(card()));
    bench.tools.set_picking(true);
    bench.frame();
    assert!(bench.draw().iter().all(|&pixel| pixel == [255; 4]));
    bench.move_to(50.0, 40.0);
    let over = |color: [u8; 4]| {
        let [r, g, b, a] = color.map(u32::from);
        [r, g, b].map(|c| (c * a + 255 * (255 - a)).div_ceil(255))
    };
    // Up the middle: outside, margin, border, padding, content.
    for (y, color) in [
        (8, [255, 255, 255, 255]),
        (15, [0xf6, 0xb2, 0x6b, 0xa8]),
        (22, [0xff, 0xe5, 0x99, 0xa8]),
        (27, [0x93, 0xc4, 0x7d, 0x8c]),
        (40, [0x6f, 0xa8, 0xdc, 0xa8]),
    ] {
        let drawn = bench.at(50, y).map(u32::from);
        let wanted = over(color);
        let near = (0..3).all(|i| drawn[i].abs_diff(wanted[i]) <= 1);
        assert!(near, "at {y}: {drawn:?}, not {wanted:?}");
    }
    let (words, place) = bench.label().expect("a label");
    assert_eq!(words, "div  60 × 40");
    // Under the margin, by its own.
    assert_eq!((place.x0, place.y0), (10.0, 74.0));
}

#[test]
fn a_label_stays_in_the_window() {
    let (mut bench, _) = Bench::new(
        div()
            .width(px(200.0))
            .height(px(160.0))
            .child(card().absolute().right(px(0.0)).bottom(px(0.0))),
    );
    bench.tools.set_picking(true);
    // Above it, from its right edge.
    bench.move_to(160.0, 130.0);
    let (_, place) = bench.label().expect("a label");
    assert_eq!((place.x1, place.y1), (200.0, 96.0));
    // In it, where it is all there is.
    bench.move_to(5.0, 5.0);
    let (_, place) = bench.label().expect("a label");
    assert!(place.y1 <= 160.0 && place.y0 > 100.0, "{place:?}");
}

#[test]
fn a_press_selects_what_is_drawn_there_and_ends_the_picking() {
    let see_through = PointerEvents::None;
    let (mut bench, id) = Bench::new(
        card().pointer_events(see_through).background(RED),
    );
    assert_ne!(
        bench
            .app
            .ui()
            .hit_test(bench.app.window(), Point::new(30.0, 30.0)),
        Some(id)
    );
    bench.tools.set_picking(true);
    bench.press(30.0, 30.0);
    assert_eq!(bench.tools.selected(), Some(id));
    assert!(!bench.tools.is_picking());
    assert_eq!(bench.label(), None);
}

#[test]
fn what_is_pointed_at_is_followed_and_then_costs_nothing() {
    let (mut bench, id) = Bench::new(card());
    bench.tools.set_picking(true);
    bench.move_to(30.0, 30.0);
    let (_, before) = bench.label().expect("a label");
    bench.app.ui_mut().set_style(id, |s| s.height(px(60.0)));
    bench.frame();
    let (words, after) = bench.label().expect("a label");
    assert_eq!(words, "div  60 × 60");
    assert_eq!(after.y0, before.y0 + 20.0);

    bench.frame();
    let ui = bench.tools.ui();
    assert!(ui.damage(bench.tools.over()).rects().is_empty());
    assert_eq!(ui.next_frame(), None);

    let _ = bench.app.ui_mut().remove(id);
    bench.frame();
    let (words, _) = bench.label().expect("the root is under it");
    assert_eq!(words, "div  200 × 160");
}

#[test]
fn a_shortcut_starts_and_stops_picking_and_is_kept_from_the_app() {
    let (mut bench, _) = Bench::new(div().child(text("Hello")));
    let tools = &mut bench.tools;
    let c = || Key::Character("C".into());
    let both = Modifiers::CONTROL | Modifiers::SHIFT;
    assert!(!tools.shortcut(&key(c(), Modifiers::CONTROL)));
    assert!(!tools.is_picking());
    assert!(tools.shortcut(&key(c(), both)));
    assert!(tools.is_picking());
    let escape =
        || key(Key::Named(NamedKey::Escape), Modifiers::empty());
    assert!(tools.shortcut(&escape()));
    assert!(!tools.is_picking());
    assert!(!tools.shortcut(&escape()));
}
