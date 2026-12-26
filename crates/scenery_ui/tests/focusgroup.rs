//! Arrow keys and Tab in groups of controls.

use kurbo::Size;
use scenery_ui::harness::Harness;
use scenery_ui::style::{Display, Styled, px};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{
    Div, Focusgroup, NodeBuilder, NodeId, ParentBuilder, Role, div,
};

fn button() -> Div {
    let size = px(10.0);
    div()
        .width(size)
        .height(size)
        .focusable(true)
        .on_click(|_| ())
}

/// `groups` one after the other, and the buttons in each.
fn mount<const N: usize>(
    groups: [Div; N],
) -> (Harness, [Vec<NodeId>; N]) {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let all = h.mount(div().child(groups));
    h.frame();
    let ids: Vec<_> = h.ui().children(all).collect();
    let buttons = ids
        .into_iter()
        .map(|group| h.ui().children(group).collect::<Vec<_>>());
    let buttons: Vec<_> = buttons.collect();
    (h, buttons.try_into().unwrap())
}

fn press(h: &mut Harness, key: NamedKey) -> Option<NodeId> {
    h.key(Key::Named(key));
    h.ui().focused(h.window())
}

fn back(h: &mut Harness) -> Option<NodeId> {
    h.hold(scenery_ui::ui_events::keyboard::Modifiers::SHIFT);
    let at = press(h, NamedKey::Tab);
    h.hold(scenery_ui::ui_events::keyboard::Modifiers::empty());
    at
}

#[test]
fn tab_stops_at_a_group_once_and_comes_back_to_where_it_was() {
    use NamedKey::{
        ArrowDown, ArrowLeft, ArrowRight, End, Home, Tab,
    };
    let tools = || {
        div()
            .focusgroup(Focusgroup::Toolbar)
            .child([button(), button().set_disabled(true)])
            .child([button(), button()])
    };
    let (mut h, [before, tools, after]) = mount([
        div().child(button()),
        tools(),
        div().child(button()),
    ]);
    let at = |id: NodeId| Some(id);
    assert_eq!(press(&mut h, Tab), at(before[0]));
    assert_eq!(press(&mut h, Tab), at(tools[0]));
    // The second is disabled.
    assert_eq!(press(&mut h, ArrowRight), at(tools[2]));
    assert_eq!(press(&mut h, ArrowDown), at(tools[2]));
    assert_eq!(press(&mut h, Tab), at(after[0]));
    assert_eq!(back(&mut h), at(tools[2]));
    assert_eq!(back(&mut h), at(before[0]));
    assert_eq!(press(&mut h, Tab), at(tools[2]));
    assert_eq!(press(&mut h, End), at(tools[3]));
    assert_eq!(
        press(&mut h, ArrowRight),
        at(tools[3]),
        "no wrapping"
    );
    assert_eq!(press(&mut h, Home), at(tools[0]));
    assert_eq!(press(&mut h, ArrowLeft), at(tools[0]));
}

#[test]
fn what_had_focus_may_have_gone() {
    let (mut h, [tools]) = mount([div()
        .focusgroup(Focusgroup::Toolbar)
        .child([button(), button()])]);
    let window = h.window();
    h.ui_mut().focus(tools[1]);
    h.ui_mut().blur(window);
    h.ui_mut().set_disabled(tools[1], true);
    assert_eq!(press(&mut h, NamedKey::Tab), Some(tools[0]));
    h.ui_mut().remove(tools[0]).unwrap();
    h.ui_mut().set_disabled(tools[1], false);
    h.frame();
    assert_eq!(press(&mut h, NamedKey::Tab), Some(tools[1]));
}

#[test]
fn a_group_in_another_is_its_own() {
    let inner = div()
        .focusgroup(Focusgroup::Toolbar)
        .child([button(), button()]);
    let (mut h, [items]) = mount([div()
        .focusgroup(Focusgroup::Toolbar)
        .child(button())
        .child(inner)
        .child(button())]);
    let inside: Vec<_> = h.ui().children(items[1]).collect();
    let right = NamedKey::ArrowRight;
    h.ui_mut().focus(items[0]);
    assert_eq!(press(&mut h, right), Some(items[2]));
    h.ui_mut().focus(inside[0]);
    assert_eq!(press(&mut h, right), Some(inside[1]));
    assert_eq!(press(&mut h, right), Some(inside[1]));
}

#[test]
fn a_group_says_what_it_is_unless_it_has_another_role() {
    let shown =
        |div: Div| div.display(Display::Block).child(button());
    let mut h = Harness::new();
    let group = Focusgroup::Radiogroup;
    h.mount(shown(div().focusgroup(group)));
    h.mount(shown(div().role(Role::Group).focusgroup(group)));
    let window = h.window();
    h.ui_mut().set_accessible(window, true);
    h.frame();
    let update = h.ui_mut().take_access_update(window).unwrap();
    let has =
        |role| update.nodes.iter().any(|(_, n)| n.role() == role);
    assert!(has(Role::RadioGroup) && has(Role::Group));
}
