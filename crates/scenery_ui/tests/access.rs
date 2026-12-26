//! What assistive technology is told, read back through AccessKit's own
//! consumer, which the platforms' adapters use and which panics on an
//! update that doesn't fit what it was sent before.
#![cfg(feature = "reactive")]

use std::collections::HashMap;
use std::fmt::Write;
use std::time::Duration;

use accesskit_consumer::{
    NodeRef, Tree, TreeChangeHandler, common_filter,
};
use kurbo::{Size, Vec2};
use scenery_ui::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AccessId,
    Rect, TreeId, TreeUpdate,
};
use scenery_ui::harness::Harness;
use scenery_ui::scenery_text::{FIRA_SANS, FontSystem};
use scenery_ui::style::{Display, Overflow, Styled, Visibility, px};
use scenery_ui::{
    AccessCx, AccessEvent, Div, Element, EventCx, Handlers, Input,
    IntoNode, NodeBuilder, NodeId, Orientation, ParentBuilder,
    Popover, Role, RwSignal, Ui, Widget, WindowId, bind, canvas,
    custom, dialog, div, h1, h3, hr, li, p, text, ul,
};
#[cfg(feature = "text-input")]
use scenery_ui::{
    NodeRef as Named, TextEvent, TextInput, label, show, text_input,
};

/// Hears which nodes were called or valued something else.
#[derive(Default)]
struct Renamed(Vec<String>);

impl TreeChangeHandler for Renamed {
    fn node_added(&mut self, _: &NodeRef<'_>) {}
    fn node_updated(&mut self, old: &NodeRef<'_>, new: &NodeRef<'_>) {
        let said = |n: &NodeRef<'_>| n.label().or_else(|| n.value());
        if said(old) != said(new) {
            self.0.extend(said(new));
        }
    }
    fn focus_moved(
        &mut self,
        _: Option<&NodeRef<'_>>,
        _: Option<&NodeRef<'_>>,
    ) {
    }
    fn node_removed(&mut self, _: &NodeRef<'_>) {}
}

/// A window, and what a screen reader knows of it.
struct Reader {
    harness: Harness,
    tree: Tree,
}

impl Reader {
    fn new(content: impl IntoNode) -> Self {
        let mut harness = Harness::new();
        harness.mount(content);
        let window = harness.window();
        harness.ui_mut().set_accessible(window, true);
        assert!(harness.ui().next_frame().is_some());
        harness.frame();
        let update = harness.ui_mut().take_access_update(window);
        let tree = Tree::new(update.unwrap(), true);
        Self { harness, tree }
    }

    /// Runs a frame. Returns how many nodes it sent, if anything, and
    /// what is now called something else.
    fn frame(&mut self) -> Option<(usize, Vec<String>)> {
        self.harness.frame();
        let window = self.harness.window();
        let update =
            self.harness.ui_mut().take_access_update(window)?;
        let sent = update.nodes.len();
        let mut renamed = Renamed::default();
        self.tree.update_and_process_changes(update, &mut renamed);
        Some((sent, renamed.0))
    }

    /// What it finds, a line each: its role, what it is called or holds,
    /// and its state.
    fn read(&self) -> String {
        let mut out = String::new();
        read(self.tree.state().root(), 0, &mut out);
        out
    }

    /// The one that is called, or holds, `name`.
    fn find(&self, name: &str) -> NodeRef<'_> {
        find(self.tree.state().root(), name)
            .unwrap_or_else(|| panic!("{name}:\n{}", self.read()))
    }

    fn ask(
        &mut self,
        name: &str,
        action: Action,
        data: Option<ActionData>,
    ) -> Option<NodeId> {
        let (target_node, target_tree) = self.find(name).locate();
        let request = ActionRequest {
            action,
            target_tree,
            target_node,
            data,
        };
        self.harness.input(Input::Access(request)).target
    }
}

fn read(node: NodeRef<'_>, depth: usize, out: &mut String) {
    let _ = write!(out, "{:1$}{2:?}", "", depth * 2, node.role());
    if let Some(name) = node.label().or_else(|| node.value()) {
        let _ = write!(out, " {name:?}");
    }
    let states = [
        (node.is_disabled(), "disabled"),
        (node.toggled() == Some(true.into()), "on"),
        (node.toggled() == Some(false.into()), "off"),
        (node.is_selected() == Some(true), "selected"),
        (node.is_focused(), "focused"),
        (node.data().is_expanded() == Some(true), "expanded"),
        (node.data().is_expanded() == Some(false), "collapsed"),
        (node.is_modal(), "modal"),
    ];
    for (_, state) in states.into_iter().filter(|(is, _)| *is) {
        let _ = write!(out, " {state}");
    }
    out.push('\n');
    for child in node.filtered_children(common_filter) {
        read(child, depth + 1, out);
    }
}

fn find<'a>(node: NodeRef<'a>, name: &str) -> Option<NodeRef<'a>> {
    let said = node.label().or_else(|| node.value());
    if said.as_deref() == Some(name) {
        return Some(node);
    }
    node.filtered_children(common_filter)
        .find_map(|child| find(child, name))
}

/// A button that has no handler.
fn button_only() -> Div {
    div().focusable(true)
}

fn button() -> Div {
    div().focusable(true).on_click(|_| {})
}

#[test]
fn nodes_are_what_they_do_and_say() {
    let reader = Reader::new(
        div()
            .child(text("Mixer").role(Role::Heading))
            .child(button().child(div().child("Play")))
            .child(button().aria_label("Stop").child("■"))
            .child(
                button()
                    .role(Role::CheckBox)
                    .aria_checked(true)
                    .child("Loop"),
            )
            .child(
                button()
                    .role(Role::Tab)
                    .aria_selected(true)
                    .child("Bus"),
            )
            .child(div().aria_label("Levels").child("Left"))
            .child(canvas(|_, _| {}).aria_label("A waveform"))
            .child(canvas(|_, _| {}))
            .child(div().on_click(|_| {}).child("Not a button")),
    );
    assert_eq!(
        reader.read(),
        "\
Window focused
  Heading \"Mixer\"
  Button \"Play\"
  Button \"Stop\"
  CheckBox \"Loop\" on
  Tab \"Bus\" selected
  Group \"Levels\"
    Label \"Left\"
  Image \"A waveform\"
  Label \"Not a button\"
"
    );
}

#[test]
fn elements_are_what_html_has_them_be() {
    let reader = Reader::new(
        div()
            .child(h1().child("Clips"))
            .child(h3().child("Recent"))
            .child(hr())
            .child(ul().child(li().child("Intro")))
            .child(p().child("Two in all."))
            // Said, it goes over the element's.
            .child(h1().role(Role::Tab).child("All")),
    );
    let node = |name| reader.find(name);
    let told = |name| (node(name).role(), node(name).data().level());
    assert_eq!(told("Clips"), (Role::Heading, Some(0)));
    assert_eq!(told("Recent"), (Role::Heading, Some(2)));
    assert_eq!(told("All"), (Role::Tab, None));
    let all = reader.read();
    for role in ["Splitter", "List", "ListItem", "Paragraph"] {
        assert!(all.contains(role), "no {role} in {all}");
    }
}

#[test]
#[cfg(feature = "text-input")]
fn a_label_names_its_control() {
    let (shown, named) = (RwSignal::new(true), Named::new());
    let words = RwSignal::new("Colour");
    let mut reader = Reader::new(
        div()
            .child(label().child("Name").child(text_input()))
            // Rather than by what is in it.
            .child(label().child("Loop").child(button().child("On")))
            .child(show(
                move || shown.get(),
                move || {
                    label()
                        .label_for(named)
                        .child(move || words.get())
                },
            ))
            .child(text_input().placeholder("Any").node_ref(named)),
    );
    let roles = |reader: &Reader| {
        let all = reader.read();
        let lines = all.lines().map(|line| line.trim().to_owned());
        lines
            .filter(|line| !line.starts_with("GenericContainer"))
            .skip(1)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        roles(&reader),
        [
            "Label \"Name\"",
            "TextInput \"Name\"",
            "Label \"Loop\"",
            "Button \"Loop\"",
            "Label \"Colour\"",
            "TextInput \"Colour\"",
        ]
    );
    words.set("Tint");
    reader.frame();
    assert_eq!(roles(&reader)[5], "TextInput \"Tint\"");
    // Its placeholder is what is left to call it by.
    shown.set(false);
    reader.frame();
    assert_eq!(roles(&reader)[4], "TextInput \"Any\"");
    shown.set(true);
    reader.frame();
    assert_eq!(roles(&reader)[5], "TextInput \"Tint\"");
}

#[test]
fn what_is_hidden_isnt_there() {
    let mut reader = Reader::new(
        div()
            .child(div().display(Display::None).child("Gone"))
            .child(
                div()
                    .visibility(Visibility::Hidden)
                    .child("Unseen")
                    .child(
                        text("Seen").visibility(Visibility::Visible),
                    ),
            )
            .child(
                button()
                    .child("Save")
                    .child(text("now").display(Display::None)),
            ),
    );
    let seen = "\
Window focused
  Label \"Seen\"
  Button \"Save\"
";
    assert_eq!(reader.read(), seen);

    let ui = reader.harness.ui_mut();
    let root = ui.windows().next().map(|w| ui.content(w)).unwrap();
    let hidden: Vec<_> = ui
        .descendants(root)
        .filter(|&id| {
            matches!(ui.text(id), Some("now"))
                || ui.style(id).unwrap().display == Display::None
        })
        .collect();
    for id in hidden {
        ui.set_style(id, |s| s.display(Display::Block));
    }
    let (_, renamed) = reader.frame().unwrap();
    assert_eq!(renamed, ["Save now"]);
    assert!(reader.read().contains("Label \"Gone\""));
}

#[test]
fn what_opens_is_told_with_what_opens_it() {
    let menu = scenery_ui::NodeRef::new();
    let mut reader = Reader::new(
        div()
            .child(
                button_only()
                    .popover_target(menu)
                    .child("File")
                    .child(
                        div()
                            .popover(Popover::Auto)
                            .aria_label("Files")
                            .node_ref(menu)
                            .child("Open"),
                    ),
            )
            .child("Other"),
    );
    let closed = "\
Window focused
  Button \"File\" collapsed
  Label \"Other\"
";
    assert_eq!(reader.read(), closed);
    reader.ask("File", Action::Click, None);
    reader.frame().unwrap();
    assert_eq!(
        reader.read(),
        "\
Window focused
  Button \"File\" expanded
  Label \"Other\"
  Group \"Files\"
    Label \"Open\"
",
        "it is over the window, and names nothing it is in"
    );
    reader.ask("File", Action::Click, None);
    reader.frame().unwrap();
    assert_eq!(reader.read(), closed);
}

#[test]
fn a_tooltip_describes_what_it_is_for() {
    let (save, icon, card) = (
        scenery_ui::NodeRef::new(),
        scenery_ui::NodeRef::new(),
        scenery_ui::NodeRef::new(),
    );
    let says = RwSignal::new("Ctrl+S".to_owned());
    let tip = || div().popover(Popover::Hint);
    let mut reader = Reader::new(
        div()
            .child(button().interest_for(save).child("Save"))
            .child(button().interest_for(icon))
            .child(button().interest_for(card).child("Ada"))
            .child(tip().node_ref(save).child(move || says.get()))
            .child(tip().node_ref(icon).child("Undo"))
            .child(
                tip().node_ref(card).child(button().child("More")),
            ),
    );
    assert_eq!(
        reader.read(),
        "\
Window focused
  Button \"Save\"
  Button \"Undo\"
  Button \"Ada\" collapsed
",
        "only what has more in it opens and closes"
    );
    let about =
        |reader: &Reader, name| reader.find(name).description();
    assert_eq!(about(&reader, "Save").as_deref(), Some("Ctrl+S"));
    assert_eq!(about(&reader, "Undo"), None, "that is its name");
    assert_eq!(about(&reader, "Ada"), None);
    says.set("Ctrl+Shift+S".into());
    reader.frame();
    assert_eq!(
        about(&reader, "Save").as_deref(),
        Some("Ctrl+Shift+S")
    );

    let button = reader
        .harness
        .ui()
        .children(
            reader
                .harness
                .ui()
                .children(reader.harness.root())
                .next()
                .unwrap(),
        )
        .nth(2)
        .unwrap();
    let place = reader.harness.rect(button).center();
    reader.harness.move_to(place);
    reader.frame();
    reader.harness.wait(Duration::from_millis(250));
    reader.frame();
    let read = reader.read();
    assert!(read.contains("Button \"Ada\" expanded"), "{read}");
    assert!(read.contains("Tooltip"), "{read}");
}

#[test]
fn only_an_open_dialog_is_there() {
    let title = scenery_ui::NodeRef::new();
    let asking = RwSignal::new(false);
    let mut reader = Reader::new(
        div()
            .child(button().child("Play"))
            .child(
                dialog()
                    .open(bind(asking))
                    .aria_labelled_by(title)
                    .child(text("Delete it?").node_ref(title))
                    .child(button().child("Yes")),
            )
            .child("Status"),
    );
    let closed = "\
Window focused
  Button \"Play\"
  Label \"Status\"
";
    assert_eq!(reader.read(), closed);
    asking.set(true);
    reader.frame().unwrap();
    assert_eq!(
        reader.read(),
        "\
Window
  Dialog \"Delete it?\" modal
    Label \"Delete it?\"
    Button \"Yes\" focused
"
    );
    // One that goes is no longer named.
    let id = title.get_untracked().unwrap();
    reader.harness.ui_mut().remove(id).unwrap();
    reader.frame().unwrap();
    assert!(reader.read().contains("  Dialog modal\n"));
    asking.set(false);
    reader.frame().unwrap();
    assert_eq!(reader.read(), closed);
}

#[test]
fn only_what_changed_is_sent() {
    let on = RwSignal::new(false);
    let mut reader =
        Reader::new(
            div()
                .child(button().aria_pressed(move || on.get()).child(
                    move || if on.get() { "On" } else { "Off" },
                ))
                .child((0..50).map(|n| format!("Row {n}"))),
        );
    assert_eq!(reader.frame(), None);
    assert!(!reader.harness.ui().next_frame().is_some());

    on.set(true);
    let (sent, renamed) = reader.frame().unwrap();
    // The button, and its text, narrower or wider.
    assert!(sent <= 2, "{sent}");
    assert_eq!(renamed, ["On"]);
    assert!(reader.read().contains("Button \"On\" on"));

    // Its look isn't said.
    let row = reader.harness.ui().descendants(reader.harness.root());
    let row = row.last().unwrap();
    let ui = reader.harness.ui_mut();
    ui.set_style(row, |s| s.background(peniko::Color::WHITE));
    assert_eq!(reader.frame(), None);
}

#[test]
fn focus_is_told_without_anything_else_changing() {
    let mut reader = Reader::new(
        div()
            .child(button().child("One"))
            .child(button().child("Two")),
    );
    let id = reader.ask("Two", Action::Focus, None).unwrap();
    let window = reader.harness.window();
    assert_eq!(reader.harness.ui().focused(window), Some(id));
    assert!(reader.harness.ui().next_frame().is_some());
    assert_eq!(reader.frame(), Some((0, vec![])));
    assert!(reader.find("Two").is_focused());

    // It goes with its node.
    reader.harness.ui_mut().remove(id).unwrap();
    reader.frame().unwrap();
    assert!(reader.tree.state().root().is_focused());
}

#[test]
fn a_press_is_a_click_unless_disabled() {
    let count = RwSignal::new(0);
    let mut reader = Reader::new(
        div().child(
            button()
                .on_click(move |_| count.update(|n| *n += 1))
                .child("Add"),
        ),
    );
    let id = reader.ask("Add", Action::Click, None).unwrap();
    assert_eq!(count.get(), 1);

    // All in it is, too.
    let parent = reader.harness.ui().parent(id).unwrap();
    reader.harness.ui_mut().set_disabled(parent, true);
    // Asked before it was told.
    assert_eq!(reader.ask("Add", Action::Click, None), None);
    reader.frame().unwrap();
    assert!(reader.read().contains("Button \"Add\" disabled"));
    assert_eq!(reader.ask("Add", Action::Click, None), None);
    assert_eq!(count.get(), 1);
}

#[test]
fn scrolling_tells_only_of_the_container() {
    let row =
        |at: usize| div().height(px(20.0)).child(format!("r{at}"));
    let mut reader = Reader::new(
        div()
            .aria_label("rows")
            .height(px(50.0))
            .overflow(Overflow::Auto)
            .child((0..10).map(row)),
    );
    // What is scrolled out of view is left out.
    let at = |reader: &Reader, name| {
        reader.find(name).bounding_box().unwrap().y0
    };
    assert_eq!(at(&reader, "r1"), 20.0);
    let ui = reader.harness.ui();
    let list = ui.children(reader.harness.root()).next().unwrap();
    // The first time, what is in it moves to a space of its own.
    reader.harness.ui_mut().scroll_to(list, Vec2::new(0.0, 1.0));
    reader.frame().unwrap();
    reader
        .harness
        .ui_mut()
        .scroll_to(list, Vec2::new(0.0, 150.0));
    let (sent, _) = reader.frame().unwrap();
    assert_eq!(sent, 1, "the list alone");
    assert_eq!(at(&reader, "r9"), 30.0);
    let rows = reader.find("rows");
    assert_eq!(rows.data().scroll_y(), Some(150.0));
    assert_eq!(rows.data().scroll_y_max(), Some(150.0));

    // A screen reader can scroll it too.
    let to = ActionData::SetScrollOffset((0.0, 20.0).into());
    reader.ask("rows", Action::SetScrollOffset, Some(to));
    reader.frame().unwrap();
    assert_eq!(at(&reader, "r2"), 20.0);
}

#[test]
fn places_are_in_physical_pixels() {
    let mut reader = Reader::new(div().padding(px(10.0)).child(
        button().width(px(30.0)).height(px(20.0)).child("Go"),
    ));
    let bounds =
        |reader: &Reader| reader.find("Go").bounding_box().unwrap();
    assert_eq!(bounds(&reader), Rect::new(10.0, 10.0, 40.0, 30.0));
    let window = reader.harness.window();
    let size = Size::new(400.0, 300.0);
    reader.harness.ui_mut().set_viewport(window, size, 2.0);
    reader.frame().unwrap();
    assert_eq!(bounds(&reader), Rect::new(20.0, 20.0, 80.0, 60.0));
}

/// A slider beside a button, drawn by hand.
#[derive(Default)]
struct Transport {
    playing: bool,
    seconds: f64,
}

impl Widget for Transport {
    fn accessibility(&self, cx: &mut AccessCx<'_>) {
        cx.node().set_role(Role::Toolbar);
        let mut play = Node::new(Role::Button);
        play.set_label(if self.playing { "Pause" } else { "Play" });
        play.set_bounds(Rect::new(0.0, 0.0, 10.0, 10.0));
        play.add_action(Action::Click);
        cx.item(7, play);
        let mut time = Node::new(Role::Slider);
        time.set_label("Time");
        time.set_numeric_value(self.seconds.floor());
        time.add_action(Action::SetValue);
        cx.item(8, time);
    }

    fn access(&mut self, cx: &mut EventCx<'_>, event: &AccessEvent) {
        match (event.item, event.action, &event.data) {
            (Some(7), Action::Click, _) => {
                self.playing = !self.playing;
            }
            (
                Some(8),
                Action::SetValue,
                Some(ActionData::NumericValue(to)),
            ) => self.seconds = *to,
            other => panic!("{other:?}"),
        }
        cx.request_paint();
    }
}

#[test]
fn a_widget_describes_what_is_in_it() {
    let mut reader = Reader::new(
        div().padding(px(5.0)).child(
            custom(Transport::default())
                .width(px(100.0))
                .height(px(10.0)),
        ),
    );
    assert_eq!(
        reader.read(),
        "\
Window focused
  Toolbar
    Button \"Play\"
    Slider \"Time\"
"
    );
    assert_eq!(
        reader.find("Play").bounding_box(),
        Some(Rect::new(5.0, 5.0, 15.0, 15.0))
    );
    let before = reader.find("Play").locate();
    let id = reader.ask("Play", Action::Click, None).unwrap();
    let (_, renamed) = reader.frame().unwrap();
    assert_eq!(renamed, ["Pause"]);
    assert_eq!(
        reader.find("Pause").locate(),
        before,
        "the same item"
    );

    let to = Some(ActionData::NumericValue(3.5));
    reader.ask("Time", Action::SetValue, to);
    reader.frame().unwrap();
    assert_eq!(reader.find("Time").numeric_value(), Some(3.0));

    // Painted again with nothing new to say.
    let ui = reader.harness.ui_mut();
    ui.widget_mut::<Transport>(id).unwrap().seconds = 3.7;
    assert_eq!(reader.frame(), None);
}

#[test]
fn an_update_left_behind_is_made_up_for() {
    let mut reader = Reader::new(div().child("One"));
    let root = reader.harness.root();
    let ui = reader.harness.ui_mut();
    let two = ui.mount(root, "Two").unwrap();
    ui.frame(Duration::ZERO);
    ui.mount(root, "Three").unwrap();
    ui.remove(two).unwrap();
    reader.frame().unwrap();
    let read = reader.read();
    assert!(read.contains("Three") && !read.contains("Two"));

    let window = reader.harness.window();
    let ui = reader.harness.ui_mut();
    ui.set_accessible(window, false);
    ui.mount(root, "Four").unwrap();
    assert_eq!(reader.frame(), None);
}

/// A widget with as many items as it is told to have.
struct Track(u64);

impl Widget for Track {
    fn accessibility(&self, cx: &mut AccessCx<'_>) {
        for key in 0..self.0 {
            cx.item(key, Node::new(Role::ListItem));
        }
    }
}

/// What was sent of a window, put together.
struct Told {
    window: WindowId,
    tree: Option<Tree>,
    root: AccessId,
    nodes: HashMap<AccessId, Node>,
    focus: AccessId,
}

impl Told {
    fn take(&mut self, ui: &mut Ui) {
        let Some(update) = ui.take_access_update(self.window) else {
            return;
        };
        self.focus = update.focus;
        self.nodes.extend(update.nodes.iter().cloned());
        match &mut self.tree {
            Some(tree) => tree.update_and_process_changes(
                update,
                &mut Renamed::default(),
            ),
            None => {
                self.root = update.tree.as_ref().unwrap().root;
                self.tree = Some(Tree::new(update, true));
            }
        }
        // What nothing leads to is gone.
        let mut kept = HashMap::new();
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            let node = self.nodes.remove(&id).expect("sent");
            stack.extend(node.children());
            kept.insert(id, node);
        }
        self.nodes = kept;
    }

    /// Checks it against all of the window, described anew.
    #[track_caller]
    fn check(&mut self, ui: &mut Ui) {
        ui.set_accessible(self.window, true);
        ui.frame(Duration::ZERO);
        let update: TreeUpdate =
            ui.take_access_update(self.window).unwrap();
        assert_eq!(update.focus, self.focus);
        assert_eq!(update.tree_id, TreeId::ROOT);
        assert_eq!(update.nodes.len(), self.nodes.len());
        for (id, node) in &update.nodes {
            assert_eq!(self.nodes.get(id), Some(node));
        }
        let tree = self.tree.as_mut().unwrap();
        tree.update_and_process_changes(
            update,
            &mut Renamed::default(),
        );
    }
}

/// Random changes to two windows, sent as they are made, leave the same
/// as describing them anew.
#[test]
fn changes_add_up_to_the_whole() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let mut told = [0, 1].map(|_| {
        let window = ui.add_window();
        ui.set_accessible(window, true);
        Told {
            window,
            tree: None,
            root: AccessId(0),
            nodes: HashMap::new(),
            focus: AccessId(0),
        }
    });
    let roles = [
        Role::Button,
        Role::GenericContainer,
        Role::Label,
        Role::List,
        Role::Tab,
    ];
    for step in 0..6_000 {
        let nodes: Vec<NodeId> = ui
            .roots()
            .flat_map(|root| ui.descendants(root))
            .collect();
        let any = nodes[next(nodes.len())];
        let other = nodes[next(nodes.len())];
        // Those refused change nothing.
        match next(20) {
            0..=3 => {
                let element: Element = match next(5) {
                    #[cfg(feature = "text-input")]
                    3 => text_input()
                        .multiline()
                        .value("some words\n\nof its own")
                        .into_element(),
                    0 => div().into_element(),
                    1 => button().child("in").into_element(),
                    2 => custom(Track(2)).into_element(),
                    _ => text(format!("t{step}")).into_element(),
                };
                let _ = ui.mount(any, element);
            }
            4 | 5 => drop(ui.append(other, any)),
            6 => drop(ui.insert_before(other, any)),
            7 if nodes.len() > 60 || next(3) == 0 => {
                let _ = ui.remove(any);
            }
            8 => {
                let role = roles[next(roles.len())];
                ui.set_access(any, |a| a.role(role));
            }
            9 => {
                let label = ["", "one", "two"][next(3)];
                ui.set_access(any, |a| a.label(label));
            }
            10 => drop(ui.set_disabled(any, next(2) == 0)),
            11 => {
                let display = [Display::None, Display::Block];
                let display = display[next(2)];
                ui.set_style(any, |s| s.display(display));
            }
            12 => {
                let to = [Visibility::Hidden, Visibility::Visible];
                let to = to[next(2)];
                ui.set_style(any, |s| s.visibility(to));
            }
            13 => {
                let clip = [Overflow::Clip, Overflow::Visible];
                let clip = clip[next(2)];
                ui.set_style(any, |s| s.overflow(clip));
            }
            // A short box that scrolls, scrolled.
            17 if next(2) == 0 => {
                ui.set_style(any, |s| {
                    s.overflow(Overflow::Auto).height(px(10.0))
                });
            }
            17 => {
                let to = Vec2::new(0.0, next(30) as f64);
                ui.scroll_to(any, to);
            }
            14 => drop(ui.focus(any)),
            15 => {
                ui.set_text(any, format!("s{step}"));
                if let Some(track) = ui.widget_mut::<Track>(any) {
                    track.0 = next(4) as u64;
                }
            }
            16 => {
                let handlers = Handlers::new().on_click(|_| {});
                ui.add_handlers(any, handlers);
            }
            #[cfg(feature = "text-input")]
            18 => {
                if ui.focus(any) {
                    let typed = ["a", "b \n", "\u{5d0}"][next(3)];
                    let typed = TextEvent::Insert(typed.into());
                    for told in &told {
                        if ui.focused(told.window) == Some(any) {
                            ui.input(
                                told.window,
                                &Input::Text(typed.clone()),
                            );
                        }
                    }
                }
            }
            _ => {
                let scale = [1.0, 1.5][next(2)];
                let size = Size::new(400.0, 300.0);
                let window = told[next(2)].window;
                ui.set_viewport(window, size, scale);
            }
        }
        if next(3) > 0 {
            continue;
        }
        ui.frame(Duration::ZERO);
        for told in &mut told {
            // Now and then the host misses one.
            if next(10) > 0 || told.tree.is_none() {
                told.take(&mut ui);
            }
        }
        if step % 20 == 0 {
            for told in &mut told {
                if ui.take_access_update(told.window).is_none() {
                    told.check(&mut ui);
                } else {
                    // One was missed, so what follows must be whole.
                    ui.set_accessible(told.window, true);
                }
            }
        }
    }
}

#[cfg(feature = "text-input")]
mod fields {
    use scenery_ui::NodeBuilder;
    use std::cell::RefCell;
    use std::rc::Rc;

    use scenery_ui::accesskit::{TextPosition, TextSelection};
    use scenery_ui::style::px;
    use ui_events::keyboard::{Key, Modifiers, NamedKey};

    use super::*;

    fn focused(field: TextInput) -> (Reader, NodeId) {
        let mut reader = Reader::new(field.aria_label("Notes"));
        let root = reader.harness.root();
        let id = reader.harness.ui().children(root).next().unwrap();
        reader.harness.ui_mut().focus(id);
        reader.frame();
        (reader, id)
    }

    /// What is selected, and whether that ends where the text does.
    fn selected(reader: &Reader) -> (String, bool) {
        let field = reader.find("Notes");
        let range = field.text_selection().expect("a selection");
        let at_end = range.end() == field.document_range().end();
        (range.text(), at_end)
    }

    fn all(reader: &Reader) -> String {
        reader.find("Notes").document_range().text()
    }

    #[test]
    fn a_field_is_read_with_what_is_selected() {
        let (mut reader, _) = focused(
            text_input().placeholder("Type here").value("one two"),
        );
        assert_eq!(
            reader.read(),
            "Window\n  TextInput \"Notes\" focused\n"
        );
        let field = reader.find("Notes");
        assert_eq!(field.value().as_deref(), Some("one two"));
        assert_eq!(selected(&reader), (String::new(), true));
        reader.harness.hold(Modifiers::SHIFT);
        for _ in 0..3 {
            reader.harness.key(Key::Named(NamedKey::ArrowLeft));
        }
        reader.frame();
        assert_eq!(selected(&reader).0, "two");
        // Emptied, it says what it is for.
        reader.harness.key(Key::Named(NamedKey::Home));
        reader.harness.hold(Modifiers::empty());
        reader.harness.key(Key::Named(NamedKey::End));
        for _ in 0..7 {
            reader.harness.key(Key::Named(NamedKey::Backspace));
        }
        reader.frame();
        let field = reader.find("Notes");
        assert_eq!(field.value().as_deref(), Some(""));
        assert_eq!(field.placeholder(), Some("Type here"));
    }

    /// Lines wrapped and broken, blank, right to left, of both, longer
    /// than a run can be, and with a letter longer than one can say.
    #[test]
    fn every_line_reads_as_it_is() {
        let long = "word ".repeat(200);
        let accents = format!("e{}", "\u{301}".repeat(200));
        for text in [
            "",
            "\n",
            "a\n\nb\n",
            "some words to wrap",
            "\u{5d0}\u{5d1} \u{5d2}",
            "ab \u{5d0}\u{5d1} cd",
            "e\u{301}a\u{308}",
            &long,
            &accents,
        ] {
            for field in [
                text_input().multiline().width(px(80.0)),
                text_input().multiline().width(px(9_000.0)),
            ] {
                let (reader, _) = focused(field.value(text));
                assert_eq!(all(&reader), text);
                let caret = (String::new(), true);
                assert_eq!(selected(&reader), caret, "{text:?}");
            }
        }
    }

    #[test]
    fn words_and_places_match_what_is_drawn() {
        let (reader, id) = focused(
            text_input()
                .multiline()
                .padding(px(7.0))
                .value("one, two\nthree"),
        );
        let field = reader.find("Notes");
        let mut at = field.document_range().start();
        let mut words = Vec::new();
        while !at.is_document_end() {
            let next = at.forward_to_word_end();
            let mut word = at.to_degenerate_range();
            word.set_end(next);
            words.push(word.text());
            at = next;
        }
        assert_eq!(words, ["one", ", ", "two\n", "three"]);
        let boxes = field.document_range().bounding_boxes();
        let inside = reader.harness.rect(id).inset(-6.5);
        assert_eq!(boxes.len(), 2);
        for part in boxes {
            assert!(part.x0 >= inside.x0 && part.x1 <= inside.x1);
            assert!(part.y0 >= inside.y0 && part.y1 <= inside.y1);
        }
    }

    #[test]
    fn a_reader_selects_and_replaces_as_a_person_does() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let to = Rc::clone(&heard);
        let (mut reader, id) = focused(
            text_input().multiline().value("one\ntwo").on_change(
                move |_, text| {
                    to.borrow_mut().push(text.to_owned());
                },
            ),
        );
        let runs: Vec<_> = reader
            .find("Notes")
            .children()
            .map(|run| run.locate().0)
            .collect();
        let at = |node, character_index| TextPosition {
            node,
            character_index,
        };
        let select = ActionData::SetTextSelection(TextSelection {
            anchor: at(runs[0], 1),
            focus: at(runs[1], 2),
        });
        reader.ask("Notes", Action::SetTextSelection, Some(select));
        reader.frame();
        assert_eq!(selected(&reader).0, "ne\ntw");
        let value = |text: &str| Some(ActionData::Value(text.into()));
        reader.ask("Notes", Action::ReplaceSelectedText, value("-"));
        assert_eq!(
            reader.harness.ui().value(id).as_deref(),
            Some("o-o")
        );
        reader.ask("Notes", Action::SetValue, value("new"));
        reader.frame();
        assert_eq!(all(&reader), "new");
        assert_eq!(*heard.borrow(), ["o-o", "new"]);

        reader.harness.ui_mut().set_disabled(id, true);
        reader.frame();
        reader.ask("Notes", Action::SetValue, value("no"));
        reader.frame();
        assert_eq!(all(&reader), "new");
    }
}

#[test]
fn a_number_is_told_and_can_be_changed() {
    let volume = RwSignal::new(40.0);
    let most = RwSignal::new(100.0);
    let mut reader = Reader::new(
        div()
            .role(Role::Slider)
            .aria_label("Volume")
            .aria_value_min(0)
            .aria_value_max(move || most.get())
            .aria_value_now(move || volume.get())
            .aria_value_text(move || format!("{}%", volume.get()))
            .aria_orientation(Orientation::Vertical)
            .on_access(move |_, asked| {
                match (asked.action, &asked.data) {
                    (Action::Increment, _) => {
                        volume.update(|v| *v += 5.0)
                    }
                    (
                        Action::SetValue,
                        Some(ActionData::NumericValue(to)),
                    ) => volume.set(*to),
                    _ => {}
                }
            }),
    );
    let said = |reader: &Reader| {
        let node = reader.find("Volume");
        assert_eq!(node.orientation(), Some(Orientation::Vertical));
        assert!(node.supports_increment(&common_filter));
        assert_eq!(node.min_numeric_value(), Some(0.0));
        let (now, most) =
            (node.numeric_value(), node.max_numeric_value());
        (now.unwrap(), most.unwrap(), node.value().unwrap())
    };
    assert_eq!(said(&reader), (40.0, 100.0, "40%".into()));
    assert!(reader.ask("Volume", Action::Increment, None).is_some());
    most.set(80.0);
    reader.frame();
    assert_eq!(said(&reader), (45.0, 80.0, "45%".into()));
    let to = ActionData::NumericValue(12.0);
    reader.ask("Volume", Action::SetValue, Some(to));
    reader.frame();
    assert_eq!(said(&reader), (12.0, 80.0, "12%".into()));
}
