//! What a select does with clicks, keys and what it is bound to, and how
//! stylesheets and assistive technology find its parts.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use kurbo::Size;
use scenery_ui::accesskit::Node;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Part, Styled, px};
use scenery_ui::ui_events::keyboard::{Key, Modifiers, NamedKey};
use scenery_ui::{
    Div, Flags, IntoNode, NodeBuilder, NodeId, ParentBuilder, Role,
    RwSignal, Tag, bind, div, show, text,
};
use scenery_ui_primitives::{Select, SelectOption};

mod css {
    scenery_ui::css!(
        ".fruit { width: 100px; height: 20px }
         .fruit:open { height: 30px }
         .fruit::picker-icon { width: 7px; height: 7px }
         .fruit:open::picker-icon { width: 9px }
         .fruit::picker(select) { max-height: 60px }
         .fruit option { height: 20px; flex-shrink: 0 }
         .fruit option:checked { width: 50px }
         .fruit option::checkmark { width: 5px; height: 5px }"
    );
}

const FRUIT: [&str; 5] =
    ["Apple", "Banana", "Blueberry", "Cherry", "Blackberry"];

struct Test {
    h: Harness,
    chosen: RwSignal<usize>,
    select: NodeId,
    /// What can have focus before the select and after it.
    around: [NodeId; 2],
}

impl Test {
    /// A select in the middle of a window, of all [`FRUIT`] but the fourth,
    /// which is disabled.
    fn new(chosen: usize) -> Self {
        Self::with(chosen, |select| select)
    }

    fn with(
        chosen: usize,
        change: impl FnOnce(Select<usize>) -> Select<usize>,
    ) -> Self {
        let mut h = Harness::new();
        h.resize(Size::new(300.0, 300.0));
        let mut signal = None;
        let root = h.root();
        let field = || div().width(px(20.0)).height(px(20.0));
        let view = || {
            let chosen = RwSignal::new(chosen);
            signal = Some(chosen);
            let options =
                FRUIT.iter().enumerate().map(|(at, name)| {
                    SelectOption::new(at, *name).set_disabled(at == 3)
                });
            let select = Select::new(bind(chosen))
                .class(css::fruit)
                .aria_label("Fruit")
                .child(options);
            div()
                .padding(px(100.0))
                .child(field().focusable(true))
                .child(change(select))
                .child(field().focusable(true))
        };
        let top = h.ui_mut().mount_view(root, view).unwrap();
        h.frame();
        let all: Vec<_> = h.ui().children(top).collect();
        Self {
            h,
            chosen: signal.unwrap(),
            select: all[1],
            around: [all[0], all[2]],
        }
    }

    fn part(&self, of: NodeId, part: Part) -> NodeId {
        let ui = self.h.ui();
        ui.descendants(of)
            .find(|&id| ui.part(id) == Some((of, part)))
            .unwrap()
    }

    fn option(&self, name: &str) -> NodeId {
        let ui = self.h.ui();
        ui.descendants(self.select)
            .filter(|&id| ui.tag(id) == Some(Tag::Option))
            .find(|&id| words(&self.h, id) == name)
            .unwrap()
    }

    /// What the button shows.
    fn shown(&self) -> String {
        let ui = self.h.ui();
        let content = ui
            .descendants(self.select)
            .find(|&id| ui.tag(id) == Some(Tag::Selectedcontent));
        words(&self.h, content.unwrap())
    }

    fn is_open(&self) -> bool {
        let picker = self.part(self.select, Part::Picker);
        self.h.ui().flags(picker).unwrap().contains(Flags::OPEN)
    }

    fn focus(&self) -> Option<NodeId> {
        self.h.ui().focused(self.h.window())
    }

    /// The words of what has focus.
    fn at(&self) -> String {
        words(&self.h, self.focus().unwrap())
    }

    fn key(&mut self, key: NamedKey) {
        self.h.key(Key::Named(key));
        self.h.frame();
    }

    fn letter(&mut self, letter: &str) {
        self.h.key(Key::Character(letter.into()));
        self.h.frame();
    }

    fn click(&mut self, id: NodeId) {
        self.h.click(id);
        self.h.frame();
    }

    fn told(&mut self, role: Role) -> Node {
        let window = self.h.window();
        self.h.ui_mut().set_accessible(window, true);
        self.h.frame();
        let update =
            self.h.ui_mut().take_access_update(window).unwrap();
        self.h.ui_mut().set_accessible(window, false);
        let mut nodes = update.nodes.into_iter();
        nodes.find(|(_, node)| node.role() == role).unwrap().1
    }
}

fn words(h: &Harness, id: NodeId) -> String {
    let ui = h.ui();
    ui.descendants(id).filter_map(|id| ui.text(id)).collect()
}

#[test]
fn a_click_opens_it_and_one_on_an_option_chooses() {
    let told = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&told);
    let mut t = Test::with(0, |select| {
        select.on_change(move |_, &at| heard.borrow_mut().push(at))
    });
    assert_eq!(t.shown(), "Apple");
    t.click(t.select);
    assert!(t.is_open());
    assert_eq!(t.at(), "Apple");
    t.click(t.option("Banana"));
    assert!(!t.is_open());
    assert_eq!(
        (t.chosen.get_untracked(), t.shown()),
        (1, "Banana".into())
    );
    assert_eq!(t.focus(), Some(t.select));

    // The same one again closes it and tells nothing.
    t.click(t.select);
    t.click(t.option("Banana"));
    assert!(!t.is_open());
    assert_eq!(*told.borrow(), [1]);

    // What the program sets shows, and isn't told of.
    t.chosen.set(2);
    t.h.frame();
    assert_eq!(t.shown(), "Blueberry");
    assert_eq!(*told.borrow(), [1]);
}

#[test]
fn a_click_on_the_open_button_or_elsewhere_closes_it() {
    let mut t = Test::new(0);
    t.click(t.select);
    t.click(t.select);
    assert!(!t.is_open());
    t.click(t.select);
    t.click(t.around[1]);
    assert!(!t.is_open());
    assert_eq!(t.chosen.get_untracked(), 0);
}

#[test]
fn arrow_keys_open_it_and_move_without_choosing() {
    use NamedKey::{ArrowDown, ArrowUp, End, Enter, Escape, Home};
    for key in [ArrowDown, ArrowUp] {
        let mut t = Test::new(1);
        t.h.ui_mut().focus(t.select);
        t.key(key);
        assert!(t.is_open());
        assert_eq!(t.at(), "Banana", "on what is chosen");
        t.key(ArrowDown);
        t.key(ArrowDown);
        assert_eq!(t.at(), "Blackberry", "past the disabled one");
        t.key(ArrowDown);
        assert_eq!(t.at(), "Blackberry", "no wrapping");
        t.key(Home);
        assert_eq!(t.at(), "Apple");
        t.key(End);
        assert_eq!(t.at(), "Blackberry");
        assert_eq!(t.chosen.get_untracked(), 1);
        t.key(Escape);
        assert!(!t.is_open());
        assert_eq!(t.focus(), Some(t.select));
        assert_eq!(t.chosen.get_untracked(), 1);

        // It starts from what is chosen again.
        t.key(key);
        assert_eq!(t.at(), "Banana");
        t.key(ArrowUp);
        t.key(Enter);
        assert!(!t.is_open());
        assert_eq!(t.chosen.get_untracked(), 0);
        assert_eq!(t.focus(), Some(t.select));
    }
}

#[test]
fn space_opens_it_and_chooses() {
    let mut t = Test::new(0);
    t.h.ui_mut().focus(t.select);
    t.letter(" ");
    assert!(t.is_open());
    t.key(NamedKey::ArrowDown);
    t.letter(" ");
    assert!(!t.is_open());
    assert_eq!(t.chosen.get_untracked(), 1);
}

#[test]
fn typing_goes_to_a_match() {
    let mut t = Test::new(0);
    t.click(t.select);
    for expected in ["Banana", "Blueberry", "Blackberry", "Banana"] {
        t.letter("b");
        assert_eq!(t.at(), expected, "one letter goes through them");
    }
    // After a pause it is a new word.
    t.h.wait(Duration::from_secs(5));
    t.letter("B");
    t.letter("l");
    assert_eq!(t.at(), "Blueberry");
    t.letter("a");
    assert_eq!(t.at(), "Blackberry");
    t.letter("x");
    assert_eq!(t.at(), "Blackberry", "nothing matches");
    t.h.wait(Duration::from_secs(5));
    t.letter("c");
    assert_eq!(t.at(), "Blackberry", "the match is disabled");
    assert_eq!(t.chosen.get_untracked(), 0);
    // A space goes on with a word, and chooses only without one.
    t.letter(" ");
    assert!(t.is_open());
    t.h.wait(Duration::from_secs(5));
    t.letter(" ");
    assert_eq!(t.chosen.get_untracked(), 4);
}

#[test]
fn tab_closes_it_and_goes_on_from_the_button() {
    let mut t = Test::new(1);
    t.click(t.select);
    t.key(NamedKey::Tab);
    assert_eq!(t.focus(), Some(t.around[1]));
    assert!(!t.is_open());
    t.click(t.select);
    t.h.hold(Modifiers::SHIFT);
    t.key(NamedKey::Tab);
    assert_eq!(t.focus(), Some(t.select));
    assert!(!t.is_open());
    t.key(NamedKey::Tab);
    assert_eq!(t.focus(), Some(t.around[0]));
}

#[test]
fn a_disabled_one_stays_closed() {
    let mut t = Test::with(0, |select| select.set_disabled(true));
    t.click(t.select);
    assert!(!t.is_open());
}

#[test]
fn stylesheets_find_its_parts_and_states() {
    let mut t = Test::new(1);
    let icon = t.part(t.select, Part::PickerIcon);
    assert_eq!(t.h.rect(t.select).height(), 20.0);
    assert_eq!(t.h.rect(icon).width(), 7.0);
    t.click(t.select);
    assert_eq!(t.h.rect(t.select).height(), 30.0, "`:open`");
    assert_eq!(t.h.rect(icon).width(), 9.0);
    let picker = t.part(t.select, Part::Picker);
    let (list, button) = (t.h.rect(picker), t.h.rect(t.select));
    assert_eq!((list.height(), list.x0), (60.0, button.x0));
    assert!(list.width() >= button.width());
    let [chosen, other] = ["Banana", "Apple"].map(|n| t.option(n));
    assert_eq!(t.h.rect(chosen).width(), 50.0, "`:checked`");
    assert_ne!(t.h.rect(other).width(), 50.0);
    let mark = t.part(chosen, Part::Checkmark);
    assert_eq!(t.h.rect(mark).width(), 5.0);
}

#[test]
fn it_opens_where_there_is_room() {
    let mut t = Test::new(0);
    let picker = t.part(t.select, Part::Picker);
    t.click(t.select);
    assert_eq!(t.h.rect(picker).y0, t.h.rect(t.select).y1);
    t.click(t.select);
    t.h.resize(Size::new(300.0, 165.0));
    t.h.frame();
    t.click(t.select);
    assert_eq!(t.h.rect(picker).y1, t.h.rect(t.select).y0);
}

#[test]
fn it_is_told_as_a_box_with_a_list() {
    let mut t = Test::new(1);
    let select = t.told(Role::ComboBox);
    assert_eq!(select.label(), Some("Fruit"));
    assert_eq!(select.value(), Some("Banana"));
    assert_eq!(select.is_expanded(), Some(false));
    t.click(t.select);
    assert_eq!(t.told(Role::ComboBox).is_expanded(), Some(true));
    t.told(Role::ListBox);
    let option = t.told(Role::ListBoxOption);
    assert_eq!(option.label(), Some("Apple"));
    assert_eq!(option.is_selected(), Some(false));
}

#[test]
fn a_change_of_what_is_chosen_is_told() {
    let mut t = Test::new(0);
    let window = t.h.window();
    t.h.ui_mut().set_accessible(window, true);
    t.h.frame();
    t.h.ui_mut().take_access_update(window);
    t.chosen.set(2);
    t.h.frame();
    let update = t.h.ui_mut().take_access_update(window).unwrap();
    let told =
        |(_, node): &(_, Node)| node.value() == Some("Blueberry");
    assert!(update.nodes.iter().any(told));
}

#[test]
fn options_come_and_go_and_show_any_nodes() {
    let more = RwSignal::new(true);
    let make = move || {
        let extra = move || {
            SelectOption::new(9, || {
                div().child(text("Dragon")).child(text("fruit"))
            })
        };
        Select::new(9).child(show(move || more.get(), extra))
    };
    let mut h = Harness::new();
    let root = h.root();
    let select = h.ui_mut().mount_view(root, make).unwrap();
    h.frame();
    let shown = |h: &Harness| {
        let ui = h.ui();
        let mut all = ui.descendants(select);
        let content =
            all.find(|&id| ui.tag(id) == Some(Tag::Selectedcontent));
        words(h, content.unwrap())
    };
    assert_eq!(shown(&h), "Dragonfruit");
    more.set(false);
    h.frame();
    assert_eq!(shown(&h), "");
    h.ui_mut().remove(select).unwrap();
    h.frame();
}

#[test]
#[should_panic(expected = "a `i32` is in no select")]
fn an_option_needs_a_select() {
    let mut h = Harness::new();
    let root = h.root();
    let view = || -> Div {
        div().child(SelectOption::new(1, "One").into_element())
    };
    let _ = h.ui_mut().mount_view(root, view);
}
