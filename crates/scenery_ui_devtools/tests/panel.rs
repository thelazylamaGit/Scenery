//! The panel: what it shows of a window, and what is done in it.

use std::time::Duration;

use kurbo::{Point, Rect, Size};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Styled, px};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, NamedKey,
};
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerScrollEvent, PointerState, PointerType,
    PointerUpdate,
};
use scenery_ui::{
    Div, Input, NodeBuilder, NodeId, ParentBuilder, Ui, div, text,
};
use scenery_ui_devtools::DevTools;

mod css {
    scenery_ui::css!(
        ".card { width: 60px; height: 20px; }
         .card.big { height: 40px; }
         .red { background: red; }"
    );
}

struct Bench {
    app: Harness,
    tools: DevTools,
}

impl Bench {
    /// With the panel open on `view`.
    fn new(view: Div) -> (Self, NodeId) {
        let mut app = Harness::new();
        app.resize(Size::new(200.0, 160.0));
        let id = app.mount(view);
        let fonts = app.ui_mut().fonts_mut().clone();
        let mut tools = DevTools::new(fonts);
        let panel = tools.panel();
        let size = Size::new(400.0, 2000.0);
        tools.ui_mut().set_viewport(panel, size, 1.0);
        tools.set_open(true);
        let mut bench = Self { app, tools };
        bench.settle();
        (bench, id)
    }

    fn frame(&mut self) {
        self.app.wait(Duration::from_millis(16));
        let (now, window) = (self.app.now(), self.app.window());
        self.tools.frame(self.app.ui_mut(), window, now);
    }

    /// Runs frames as a host does, until neither side wants another.
    fn settle(&mut self) {
        self.frame();
        for _ in 0..200 {
            let due = [self.app.ui(), self.tools.ui()]
                .into_iter()
                .filter_map(|ui| ui.next_frame())
                .min();
            // A caret goes on blinking.
            if due.is_none_or(|due| due > self.app.now()) {
                return;
            }
            self.frame();
        }
        panic!("the panel never settles");
    }

    /// The nodes of the panel that say something, and what.
    fn texts(&self) -> Vec<(NodeId, String)> {
        let ui = self.tools.ui();
        let root = ui.content(self.tools.panel());
        let nodes = ui.descendants(root);
        nodes
            .filter_map(|id| Some((id, ui.text(id)?.to_owned())))
            .collect()
    }

    fn find(&self, words: &str) -> Option<NodeId> {
        let mut texts = self.texts().into_iter();
        texts.find(|(_, text)| text == words).map(|(id, _)| id)
    }

    /// Clicks what says `words` in the panel.
    fn click(&mut self, words: &str) {
        let id = self.find(words).unwrap_or_else(|| {
            panic!("no {words}: {:?}", self.texts())
        });
        self.click_on(id);
    }

    fn click_on(&mut self, id: NodeId) {
        let at = self.tools.ui().rect(id).expect("live").center();
        self.drag(at, at);
        self.settle();
    }

    /// Presses at `from` in the panel and lets go at `to`.
    fn drag(&mut self, from: Point, to: Point) {
        let pointer = PointerInfo {
            pointer_id: Some(PointerId::PRIMARY),
            persistent_device_id: None,
            pointer_type: PointerType::Mouse,
        };
        let state = |at: Point| {
            let mut state = PointerState::default();
            (state.position.x, state.position.y) = (at.x, at.y);
            state
        };
        let button = |at| PointerButtonEvent {
            button: Some(PointerButton::Primary),
            pointer,
            state: state(at),
        };
        self.input(PointerEvent::Down(button(from)));
        if from != to {
            self.input(PointerEvent::Move(PointerUpdate {
                pointer,
                current: state(to),
                coalesced: vec![],
                predicted: vec![],
            }));
        }
        self.input(PointerEvent::Up(button(to)));
    }

    /// Turns a wheel over `at` in the panel.
    fn wheel(&mut self, at: Point, lines: f32) {
        let mut state = PointerState::default();
        (state.position.x, state.position.y) = (at.x, at.y);
        self.input(PointerEvent::Scroll(PointerScrollEvent {
            pointer: PointerInfo {
                pointer_id: Some(PointerId::PRIMARY),
                persistent_device_id: None,
                pointer_type: PointerType::Mouse,
            },
            delta: ScrollDelta::LineDelta(0.0, lines),
            state,
        }));
        self.settle();
    }

    /// What the row of nodes `words` has in its columns: how many there
    /// are, and how often they were restyled, laid out and recorded.
    fn counts(&self, words: &str) -> [String; 4] {
        let texts = self.texts();
        let row = texts.iter().position(|(_, text)| text == words);
        let row = row.unwrap_or_else(|| panic!("no {words}"));
        std::array::from_fn(|at| texts[row + 1 + at].1.clone())
    }

    /// The nodes of the panel that `f` holds for.
    fn nodes(&self, f: impl Fn(&Ui, NodeId) -> bool) -> Vec<NodeId> {
        let ui = self.tools.ui();
        let root = ui.content(self.tools.panel());
        ui.descendants(root).filter(|&id| f(ui, id)).collect()
    }

    /// What the panel says that starts with `start`.
    fn says(&self, start: &str) -> String {
        let mut texts = self.texts().into_iter();
        let found = texts.find(|(_, text)| text.starts_with(start));
        found.map(|(_, text)| text).unwrap_or_else(|| {
            panic!("no {start}: {:?}", self.texts())
        })
    }

    fn input(&mut self, input: impl Into<Input>) {
        let panel = self.tools.panel();
        self.tools.ui_mut().input(panel, &input.into());
    }

    fn key(&mut self, key: NamedKey) {
        self.input(KeyboardEvent {
            state: KeyState::Down,
            key: Key::Named(key),
            ..KeyboardEvent::default()
        });
        self.settle();
    }

    /// Puts `value` in the field that holds `before`, and presses Enter.
    fn enter(&mut self, before: &str, value: &str) {
        let ui = self.tools.ui();
        let root = ui.content(self.tools.panel());
        let field = ui
            .descendants(root)
            .find(|&id| ui.value(id).as_deref() == Some(before))
            .expect("a field that holds it");
        let ui = self.tools.ui_mut();
        assert!(ui.set_value(field, value) && ui.focus(field));
        self.key(NamedKey::Enter);
    }
}

fn nested(depth: usize) -> Div {
    let inner = div().child(text("deep"));
    (0..depth).fold(inner, |inside, _| div().child(inside))
}

#[test]
fn the_tree_opens_to_what_is_selected() {
    let (mut bench, top) = Bench::new(nested(6));
    assert_eq!(bench.find("“deep”"), None);
    let ui = bench.app.ui();
    let deep = ui.descendants(top).last().expect("the text");
    bench.tools.select(Some(deep));
    bench.settle();
    assert!(bench.find("“deep”").is_some());

    // The keys of any tree: to its parent, which closes, and opens.
    let list = bench.find("“deep”").expect("its row");
    bench.click_on(list);
    bench.key(NamedKey::ArrowLeft);
    let parent = bench.app.ui().parent(deep);
    assert_eq!(bench.tools.selected(), parent);
    bench.key(NamedKey::ArrowLeft);
    assert_eq!(bench.find("“deep”"), None);
    bench.key(NamedKey::ArrowRight);
    bench.key(NamedKey::ArrowRight);
    assert_eq!(bench.tools.selected(), Some(deep));
}

#[test]
fn the_tree_follows_the_window() {
    let (mut bench, top) = Bench::new(div());
    assert_eq!(bench.find("“new”"), None);
    let ui = bench.app.ui_mut();
    let new = ui.mount(top, text("new")).expect("it holds children");
    bench.settle();
    assert!(bench.find("“new”").is_some());
    bench.tools.select(Some(new));
    bench.settle();
    assert!(bench.app.ui_mut().remove(new).is_ok());
    bench.settle();
    assert_eq!(bench.find("“new”"), None);
}

#[test]
fn a_property_is_changed_where_it_is_set() {
    let (mut bench, top) = Bench::new(
        div()
            .child(div().class([css::card, css::big]))
            .child(div().class(css::card)),
    );
    let cards: Vec<_> = bench.app.ui().children(top).collect();
    bench.tools.select(Some(cards[0]));
    bench.settle();
    // What the winner goes over is there too.
    for selector in [" .card.big", " .card"] {
        let texts = bench.texts();
        assert!(
            texts.iter().any(|(_, t)| t.starts_with("panel.rs:")
                && t.ends_with(selector)),
            "{texts:?}"
        );
    }
    bench.enter("40px", "50px");
    assert_eq!(bench.app.rect(cards[0]).height(), 50.0);
    assert_eq!(bench.app.rect(cards[1]).height(), 20.0);
    bench.enter("20px", "30px");
    assert_eq!(bench.app.rect(cards[1]).height(), 30.0);

    // One that isn't set yet, on this node alone.
    bench.enter("", "margin-left: 8px;");
    assert_eq!(bench.app.rect(cards[0]).x0, 8.0);
    assert_eq!(bench.app.rect(cards[1]).x0, 0.0);
    bench.enter("", "margin-left: red");
    let wrong = |bench: &Bench| {
        let texts = bench.texts();
        texts.iter().any(|(_, t)| t.contains("didn't expect"))
            || texts.iter().any(|(_, t)| t.contains("`red`"))
    };
    assert!(wrong(&bench), "{:?}", bench.texts());
    bench.tools.select(Some(cards[1]));
    bench.settle();
    assert!(!wrong(&bench));
}

#[test]
fn frames_say_what_they_did_and_flash_it() {
    let (mut bench, id) = Bench::new(
        div().class(css::card).background(peniko::Color::WHITE),
    );
    bench.click("Rendering");
    bench.click("Clear");
    bench.click("Flash what changes");
    bench.app.ui_mut().set_style(id, |s| s.width(px(90.0)));
    bench.frame();
    let over = bench.tools.ui().content(bench.tools.over());
    let flashed = |bench: &Bench| {
        let ui = bench.tools.ui();
        let all = ui.descendants(over).filter_map(|id| ui.rect(id));
        all.filter(|r| r.size() == Size::new(90.0, 20.0)).count()
    };
    assert_eq!(flashed(&bench), 1);
    // It fades, and nothing it does is taken for the application's.
    bench.settle();
    assert_eq!(bench.counts("div.card"), ["1", "1", "1", "1"]);
    assert_eq!(bench.counts("div"), ["1", "–", "1", "–"]);
    bench.frame();
    assert_eq!(flashed(&bench), 0);

    // A node it did again is selected from there.
    bench.click("div.card");
    assert_eq!(bench.tools.selected(), Some(id));
}

fn is_graph(ui: &Ui, id: NodeId) -> bool {
    ui.widget_name(id) == Some("Graph")
}

/// A panel showing twenty frames, each of which made `id` a pixel wider,
/// and the graph's place.
fn twenty_frames() -> (Bench, NodeId, Rect) {
    let (mut bench, id) = Bench::new(div().class(css::card));
    bench.click("Rendering");
    bench.click("Clear");
    for width in 0..20 {
        let width = px(100.0 + f64::from(width));
        bench.app.ui_mut().set_style(id, |s| s.width(width));
        bench.frame();
    }
    let graph = bench.nodes(is_graph);
    let graph = bench.tools.ui().rect(graph[0]).expect("live");
    (bench, id, graph)
}

#[test]
fn several_nodes_alike_are_told_from_one_done_often() {
    let child = || div().class(css::red).height(px(5.0));
    let (mut bench, id) = Bench::new(div().class(css::card));
    let ui = bench.app.ui_mut();
    let others = [(); 2]
        .map(|()| ui.mount(id, child()).expect("it takes children"));
    bench.settle();
    bench.click("Rendering");
    bench.click("Clear");
    for node in others {
        bench.app.ui_mut().set_style(node, |s| s.width(px(50.0)));
    }
    bench.settle();
    assert_eq!(bench.counts("div.red")[..2], ["2", "2"]);

    // Pointed at, both are pointed out, and clicks select each.
    let mut select = || {
        bench.click("div.red");
        bench.tools.selected()
    };
    let mut selected = [select(), select()];
    let over = bench.tools.ui().content(bench.tools.over());
    let ui = bench.tools.ui();
    let pointed = ui
        .descendants(over)
        .filter(|&id| ui.rect(id).is_some_and(|r| r.width() == 50.0));
    assert_eq!(pointed.count(), 2);
    selected.sort_by_key(|id| *id != Some(others[0]));
    assert_eq!(selected, others.map(Some));
}

#[test]
fn a_range_of_frames_is_told_of_together() {
    let (mut bench, id, graph) = twenty_frames();
    bench.says("The last 20");
    assert_eq!(bench.counts("div.card")[..2], ["1", "20"]);
    // Each bar is 10 px: from the third to the seventh, backwards.
    let bar = |n: f64| graph.origin() + (n * 10.0 - 5.0, 40.0);
    bench.drag(bar(7.0), bar(3.0));
    bench.settle();
    let title = bench.says("Frames ");
    assert!(title.ends_with(" over 0.064 s"), "{title}");
    assert_eq!(bench.counts("div.card")[..2], ["1", "5"]);
    bench.click("div.card");
    assert_eq!(bench.tools.selected(), Some(id));

    // Looking into some holds them, until they are let go.
    bench.app.ui_mut().set_style(id, |s| s.width(px(10.0)));
    bench.settle();
    assert_eq!(bench.counts("div.card")[..2], ["1", "5"]);
    bench.drag(bar(4.0), bar(4.0));
    bench.settle();
    assert_eq!(bench.counts("div.card")[..2], ["1", "1"]);
    let one = bench.says("Frame ");
    bench.key(NamedKey::ArrowRight);
    assert_ne!(bench.says("Frame "), one);
    bench.key(NamedKey::Escape);
    bench.says("The last 20");
}

#[test]
fn the_graph_zooms_in_on_a_range_and_out() {
    let (mut bench, _, graph) = twenty_frames();
    let bar = |n: f64| graph.origin() + (n * 10.0 - 5.0, 40.0);
    bench.drag(bar(5.0), bar(14.0));
    bench.settle();
    let title = bench.says("Frames ");
    bench.click("Zoom in");
    // What was the fifth is now first, and what is told of the same.
    assert_eq!(bench.says("Frames "), title);
    // They fill the graph.
    let part = |n: f64| {
        let x = graph.width() * (n - 0.5) / 10.0;
        graph.origin() + (x, 40.0)
    };
    bench.drag(part(1.0), part(10.0));
    bench.settle();
    assert_eq!(bench.says("Frames "), title);
    // Out as far as it goes, where they are as they were.
    for _ in 0..4 {
        bench.click("Zoom out");
    }
    bench.drag(bar(5.0), bar(14.0));
    bench.settle();
    assert_eq!(bench.says("Frames "), title);
    // The wheel zooms too, and doesn't scroll the panel.
    bench.wheel(bar(1.0), 4.0);
    assert_eq!(bench.nodes(is_graph).len(), 1);
    bench.drag(bar(19.0), bar(19.0));
    bench.settle();
    let zoomed = bench.says("Frame ");
    bench.wheel(bar(1.0), -20.0);
    bench.drag(bar(19.0), bar(19.0));
    bench.settle();
    assert_ne!(bench.says("Frame "), zoomed);
    let now = bench.nodes(is_graph)[0];
    assert_eq!(bench.tools.ui().rect(now), Some(graph));
    bench.drag(bar(5.0), bar(14.0));
    bench.settle();
    assert_eq!(bench.says("Frames "), title);
}

#[test]
fn zooming_leaves_what_is_under_the_pointer_there() {
    let (mut bench, _, graph) = twenty_frames();
    // Near the end of a bar and not the last, for rounding to show.
    let at = graph.origin() + (108.0, 40.0);
    bench.drag(at, at);
    bench.settle();
    let frame = bench.says("Frame ");
    // In as far as it goes, and further.
    for _ in 0..40 {
        bench.wheel(at, 1.0);
        bench.drag(at, at);
        bench.settle();
        assert_eq!(bench.says("Frame "), frame);
    }
    // Eight fill it, so an eighth on is the next.
    let next = at + (graph.width() / 8.0, 0.0);
    bench.drag(at, next);
    bench.settle();
    assert_eq!(bench.counts("div.card")[..2], ["1", "2"]);
    for _ in 0..40 {
        bench.wheel(at, -1.0);
    }
    bench.drag(at, at);
    bench.settle();
    assert_eq!(bench.says("Frame "), frame);
}

#[test]
fn zoomed_in_it_tells_of_what_is_in_view() {
    let (mut bench, _, graph) = twenty_frames();
    // Near the first frame, so the last are out of view.
    let at = graph.origin() + (5.0, 40.0);
    for _ in 0..40 {
        bench.wheel(at, 1.0);
    }
    let title = bench.says("Frames ");
    assert!(title.starts_with("Frames 1–"), "{title}");
    // Zooming out past what is chosen doesn't change what is told.
    bench.drag(at, at + (graph.width() / 8.0, 0.0));
    bench.settle();
    let title = bench.says("Frames ");
    bench.wheel(at, -1.0);
    assert_eq!(bench.says("Frames "), title);
}

#[test]
fn a_frame_is_shown_with_what_drawing_it_took() {
    let (mut bench, id, _) = twenty_frames();
    bench.tools.drew(Duration::ZERO);
    bench.settle();
    bench.app.ui_mut().set_style(id, |s| s.width(px(9.0)));
    bench.settle();
    // Not before it is known, or it would change once shown.
    bench.says("The last 20");
    bench.tools.drew(Duration::from_millis(42));
    // The application is idle, so the panel has to ask for the frame.
    let due = bench.tools.ui().next_frame();
    assert!(due.is_some_and(|due| due <= bench.app.now()));
    bench.settle();
    bench.says("The last 21");
    bench.says("Render (CPU)");
    bench.says("2.000 ms");
    // Drawing the panel alone isn't the application's.
    bench.tools.drew(Duration::from_millis(42));
    let due = bench.tools.ui().next_frame();
    assert!(due.is_none_or(|due| due > bench.app.now()), "{due:?}");
    bench.settle();
    bench.says("The last 21");
    // One that never reached the window is still told of.
    for width in [8.0, 7.0] {
        bench.app.ui_mut().set_style(id, |s| s.width(px(width)));
        bench.settle();
    }
    bench.says("The last 22");
}

#[test]
fn rows_stay_while_frames_go_by() {
    let (mut bench, id, _) = twenty_frames();
    let rows = |bench: &Bench| {
        ["div.card", "Style", "Layout"].map(|words| {
            bench.find(words).unwrap_or_else(|| panic!("no {words}"))
        })
    };
    let before = rows(&bench);
    for width in 0..20 {
        let width = px(20.0 + f64::from(width));
        bench.app.ui_mut().set_style(id, |s| s.width(width));
        bench.frame();
        assert_eq!(rows(&bench), before);
    }
    assert_eq!(bench.counts("div.card")[..2], ["1", "40"]);
}

#[test]
fn a_closed_panel_asks_nothing() {
    let (mut bench, id) = Bench::new(div().class(css::card));
    assert!(bench.app.ui().frame_report().is_some());
    bench.click("Close");
    assert!(!bench.tools.is_open());
    assert!(bench.app.ui().frame_report().is_none());
    assert!(bench.texts().is_empty());
    // A change there does nothing here.
    bench.app.ui_mut().set_style(id, |s| s.width(px(90.0)));
    bench.app.frame();
    assert_eq!(bench.tools.ui().next_frame(), None);
}
