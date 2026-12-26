//! What toggles, checkboxes, switches and radio buttons do with clicks, keys and what
//! they are bound to, and how icons are drawn.

use std::cell::RefCell;
use std::rc::Rc;

use kurbo::Size;
use peniko::Color;
use scenery_render::{Fill, Item};
use scenery_ui::accesskit::{Node, Toggled};
use scenery_ui::harness::Harness;
use scenery_ui::style::{Part, Styled, px};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{
    IntoNode, NodeBuilder, NodeId, ParentBuilder, Role, RwSignal,
    bind, bind_with, div, label,
};
use scenery_ui_primitives::{
    Checkbox, Icon, Radio, RadioGroup, Switch, Toggle,
};

mod css {
    scenery_ui::css!(
        ".control { width: 40px; height: 10px }
         .control:checked, .control:state(on) { height: 20px }
         .control:indeterminate { height: 30px }
         .control::checkmark { height: 5px }
         .control::slider-thumb { width: 8px; height: 8px }"
    );
}

fn show<N: IntoNode>(view: impl FnOnce() -> N) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 200.0));
    let top = h.root();
    let root = h.ui_mut().mount_view(top, view).unwrap();
    h.frame();
    (h, root)
}

/// What a screen reader is told of the first `role` there is.
fn told(h: &mut Harness, role: Role) -> Node {
    let window = h.window();
    h.ui_mut().set_accessible(window, true);
    h.frame();
    let update = h.ui_mut().take_access_update(window).unwrap();
    let mut nodes = update.nodes.into_iter().map(|(_, node)| node);
    nodes.find(|node| node.role() == role).unwrap()
}

#[test]
fn each_follows_what_it_is_bound_to_and_sets_it() {
    let check = |view: &dyn Fn(RwSignal<bool>) -> Harness, role| {
        let on = RwSignal::new(false);
        let mut h = view(on);
        let id = {
            let root = h.root();
            h.ui().children(root).next().unwrap()
        };
        assert_eq!(h.rect(id).height(), 10.0, "{role:?}");
        h.click(id);
        h.frame();
        assert!(on.get(), "{role:?}");
        assert_eq!(h.rect(id).height(), 20.0, "{role:?}");
        on.set(false);
        h.frame();
        assert_eq!(h.rect(id).height(), 10.0, "{role:?}");
        assert_eq!(
            told(&mut h, role).toggled(),
            Some(Toggled::False)
        );
        on.set(true);
        h.frame();
        assert_eq!(told(&mut h, role).toggled(), Some(Toggled::True));
    };
    check(
        &|on| show(|| Toggle::new(bind(on)).class(css::control)).0,
        Role::Button,
    );
    check(
        &|on| show(|| Checkbox::new(bind(on)).class(css::control)).0,
        Role::CheckBox,
    );
    check(
        &|on| show(|| Switch::new(bind(on)).class(css::control)).0,
        Role::Switch,
    );
}

#[test]
fn a_value_is_what_it_starts_as_and_changes_are_told() {
    let told = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&told);
    let (mut h, id) = show(|| {
        Switch::new(true)
            .class(css::control)
            .on_change(move |_, on| heard.borrow_mut().push(on))
    });
    h.click(id);
    h.click(id);
    assert_eq!(*told.borrow(), [false, true]);
}

#[test]
fn a_closure_or_a_setter_may_keep_it_as_it_is() {
    let (mut h, id) =
        show(|| Toggle::new(|| false).class(css::control));
    h.click(id);
    h.frame();
    assert_eq!(h.rect(id).height(), 10.0);

    let (on, asked) = (RwSignal::new(false), RwSignal::new(0));
    let (mut h, id) = show(|| {
        let set = move |_| asked.update(|n| *n += 1);
        Checkbox::new(bind_with(move || on.get(), set))
            .class(css::control)
    });
    h.click(id);
    h.frame();
    assert_eq!((asked.get(), h.rect(id).height()), (1, 10.0));
}

#[test]
fn enter_presses_a_toggle_but_ticks_no_checkbox() {
    let on = RwSignal::new(false);
    let press = |h: &mut Harness, id, key| {
        h.ui_mut().focus(id);
        h.key(key);
        let was = on.get();
        on.set(false);
        was
    };
    let (enter, space) =
        (Key::Named(NamedKey::Enter), Key::Character(" ".into()));
    let (mut h, id) = show(|| Toggle::new(bind(on)));
    assert!(press(&mut h, id, enter.clone()));
    assert!(press(&mut h, id, space.clone()));
    let (mut h, id) = show(|| Checkbox::new(bind(on)));
    assert!(!press(&mut h, id, enter.clone()));
    assert!(press(&mut h, id, space.clone()));
    let (mut h, id) = show(|| Switch::new(bind(on)));
    assert!(!press(&mut h, id, enter));
    assert!(press(&mut h, id, space));
}

#[test]
fn a_label_names_and_ticks_a_checkbox() {
    let on = RwSignal::new(false);
    let (mut h, row) = show(|| {
        label()
            .child(Checkbox::new(bind(on)))
            .child(div().width(px(50.0)).height(px(10.0)))
            .child("Snap")
    });
    let words = h.ui().children(row).nth(1).unwrap();
    h.click(words);
    assert!(on.get());
    let checkbox = told(&mut h, Role::CheckBox);
    assert_eq!(checkbox.labelled_by().len(), 1);
}

#[test]
fn parts_show_what_is_on() {
    let on = RwSignal::new(false);
    let part = |h: &Harness, root, part| {
        let ui = h.ui();
        let mut nodes = ui.descendants(root);
        nodes.find(|&id| ui.part(id) == Some((root, part))).unwrap()
    };
    let (mut h, switch) =
        show(|| Switch::new(bind(on)).class(css::control));
    let thumb = part(&h, switch, Part::SliderThumb(1));
    let fill = part(&h, switch, Part::SliderFill);
    assert_eq!((h.rect(thumb).x0, h.rect(fill).width()), (0.0, 0.0));
    on.set(true);
    h.frame();
    assert_eq!(
        (h.rect(thumb).x1, h.rect(fill).width()),
        (40.0, 40.0)
    );

    const TICK: Icon = Icon::new("M0 0h24v24z");
    let (mut h, tick) = show(|| {
        Checkbox::new(bind(on)).class(css::control).child(TICK)
    });
    let mark = part(&h, tick, Part::Checkmark);
    assert_eq!(h.rect(mark).height(), 5.0);
    assert_eq!(shapes(&h).len(), 1);
    on.set(false);
    h.frame();
    assert_eq!(shapes(&h).len(), 0);
}

/// The colour of each path drawn, and the box it is in.
fn shapes(h: &Harness) -> Vec<(Color, kurbo::Rect)> {
    use kurbo::Shape;
    let list = h.paint();
    let paths = list.items().filter_map(|item| match item {
        Item::Path {
            transform,
            geometry,
            paint,
        } => {
            let color = match (paint.fill, paint.stroke) {
                (Some(Fill::Solid(color)), None) => color,
                (None, Some(stroke)) => stroke.color,
                _ => panic!("filled or drawn in one colour"),
            };
            let shape = transform * &**geometry;
            Some((color, shape.bounding_box()))
        }
        _ => None,
    });
    paths.collect()
}

#[test]
fn an_icon_fits_its_box_in_the_colour_of_the_text() {
    const SQUARE: Icon =
        Icon::new("M0 0h10v10h-10z").view_box(0.0, 0.0, 10.0, 10.0);
    let (red, blue) =
        (Color::from_rgb8(255, 0, 0), Color::from_rgb8(0, 0, 255));
    let color = RwSignal::new(red);
    let (mut h, _) = show(|| {
        div()
            .color(move || color.get())
            .child(SQUARE.width(px(40.0)).height(px(20.0)))
            .child(SQUARE.stroke(2.0).font_size(px(30.0)))
    });
    let drawn = shapes(&h);
    let colors = |drawn: &[(Color, _)]| {
        drawn.iter().map(|(color, _)| *color).collect::<Vec<_>>()
    };
    assert_eq!(colors(&drawn), [red, red]);
    let first = drawn[0].1;
    assert_eq!(
        (first.x0, first.x1, first.height()),
        (10.0, 30.0, 20.0)
    );
    assert_eq!(drawn[1].1.size(), Size::new(30.0, 30.0), "1em");
    color.set(blue);
    h.frame();
    assert_eq!(colors(&shapes(&h)), [blue, blue]);
}

#[test]
#[should_panic(expected = "an icon's path isn't an SVG path")]
fn a_path_that_isnt_one_says_so() {
    let _ = Icon::new("play").into_element();
}

#[test]
fn a_checkbox_may_be_neither_until_it_is_clicked() {
    let (on, mixed) = (RwSignal::new(true), RwSignal::new(true));
    let (mut h, id) = show(|| {
        Checkbox::new(bind(on))
            .indeterminate(bind(mixed))
            .class(css::control)
            .child(Icon::new("M0 0h24v24z"))
    });
    assert_eq!(h.rect(id).height(), 30.0, "not :checked");
    assert_eq!(shapes(&h).len(), 1);
    assert_eq!(
        told(&mut h, Role::CheckBox).toggled(),
        Some(Toggled::Mixed)
    );
    h.click(id);
    h.frame();
    assert_eq!((on.get(), mixed.get()), (false, false));
    assert_eq!(h.rect(id).height(), 10.0);
    assert_eq!(shapes(&h).len(), 0);
}

#[test]
fn a_checkbox_can_stand_for_several() {
    let [a, b] = [true, false].map(RwSignal::new);
    let (mut h, id) = show(|| {
        let set = move |on| {
            a.set(on);
            b.set(on);
        };
        Checkbox::new(bind_with(move || a.get() && b.get(), set))
            .indeterminate(move || a.get() != b.get())
            .class(css::control)
    });
    let mut click = || {
        h.click(id);
        h.frame();
        (a.get(), b.get(), h.rect(id).height())
    };
    assert_eq!(click(), (true, true, 20.0));
    assert_eq!(click(), (false, false, 10.0));
}

#[test]
fn a_radio_button_is_chosen_by_a_click_its_label_and_the_arrows() {
    let chosen = RwSignal::new('b');
    let told_of = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&told_of);
    let (mut h, group) = show(|| {
        let radio = |value| Radio::new(value).class(css::control);
        RadioGroup::new(bind(chosen))
            .on_change(move |_, value| {
                heard.borrow_mut().push(*value)
            })
            .child(radio('a'))
            .child(radio('b'))
            .child(radio('x').set_disabled(true))
            .child(
                label()
                    .child(radio('c'))
                    .child(div().width(px(50.0)).height(px(10.0))),
            )
    });
    let nodes: Vec<_> = h.ui().children(group).collect();
    let last: Vec<_> = h.ui().children(nodes[3]).collect();
    let radios = [nodes[0], nodes[1], last[0]];
    let heights = |h: &mut Harness| {
        h.frame();
        radios.map(|id| h.rect(id).height())
    };
    assert_eq!(heights(&mut h), [10.0, 20.0, 10.0]);
    h.click(last[1]);
    assert_eq!(heights(&mut h), [10.0, 10.0, 20.0]);
    h.click(radios[0]);
    h.click(radios[0]);
    assert_eq!(*told_of.borrow(), ['c', 'a']);

    // Tab goes to what is chosen, though another had focus last.
    let window = h.window();
    let focused = |h: &Harness| h.ui().focused(window);
    h.ui_mut().blur(window);
    chosen.set('b');
    h.frame();
    h.ui_mut().focus(radios[0]);
    h.key(Key::Named(NamedKey::Tab));
    h.ui_mut().blur(window);
    h.key(Key::Named(NamedKey::Tab));
    assert_eq!(focused(&h), Some(radios[1]));
    // Past the disabled one, and round.
    h.key(Key::Named(NamedKey::ArrowDown));
    assert_eq!((focused(&h), chosen.get()), (Some(radios[2]), 'c'));
    h.key(Key::Named(NamedKey::ArrowRight));
    assert_eq!((focused(&h), chosen.get()), (Some(radios[0]), 'a'));
    h.key(Key::Named(NamedKey::ArrowUp));
    assert_eq!((focused(&h), chosen.get()), (Some(radios[2]), 'c'));
    let radio = told(&mut h, Role::RadioGroup);
    assert_eq!(radio.role(), Role::RadioGroup);
}

#[test]
#[should_panic(expected = "a radio button is in a group")]
fn a_radio_button_needs_a_group_of_its_type() {
    show(|| RadioGroup::new(1).child(Radio::new("one")));
}
