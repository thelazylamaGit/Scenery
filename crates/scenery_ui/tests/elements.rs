//! Which element a node is: found by stylesheets, and told to assistive
//! technology.

use kurbo::Size;
use scenery_ui::harness::Harness;
use scenery_ui::style::Stylesheet;
use scenery_ui::{
    Div, NodeBuilder, NodeId, ParentBuilder, Role, RwSignal, Tag,
    dialog, div, h1, h2, li, p, text, text_input, ul,
};

/// A window with `sheets` added.
fn with(sheets: &[&'static Stylesheet]) -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(400.0, 300.0));
    for sheet in sheets {
        h.ui_mut().add_stylesheet(sheet);
    }
    h
}

fn heights<const N: usize>(
    h: &Harness,
    ids: [NodeId; N],
) -> [f64; N] {
    ids.map(|id| h.rect(id).height())
}

mod app {
    scenery_ui::css!(
        "@layer base {
           h1 { height: 10px }
           li { height: 11px }
           li:first-child { height: 12px }
           .list:state(tight) li { height: 13px }
           h2, p { height: 14px }
           .big { height: 15px }
         }
         @layer looks {
           .prose h2 { height: 16px }
         }
         li.special { height: 17px }"
    );
}

#[test]
fn rules_find_elements_under_any_class() {
    let mut h = with(&[&app::STYLESHEET]);
    let title = h.mount(h1());
    let big = h.mount(h1().class(app::big));
    let own = h.mount(p());
    let plain = h.mount(div());
    let a_div = h.mount(div().tag(Tag::H1));
    h.frame();
    assert_eq!(
        heights(&h, [title, big, own, plain, a_div]),
        [10.0, 15.0, 14.0, 0.0, 10.0]
    );
}

#[test]
fn elements_are_found_by_where_they_are_and_restyled() {
    let mut h = with(&[&app::STYLESHEET]);
    let list = h.mount(
        ul().class(app::list)
            .child([li(), li()])
            .child(li().class(app::special)),
    );
    let items: Vec<_> = h.ui().children(list).collect();
    let items = [items[0], items[1], items[2]];
    h.frame();
    assert_eq!(heights(&h, items), [12.0, 11.0, 17.0]);

    h.ui_mut().set_state(list, "tight", true);
    h.frame();
    assert_eq!(heights(&h, items), [13.0, 13.0, 17.0]);

    h.ui_mut().set_state(list, "tight", false);
    assert!(h.ui_mut().remove(items[0]).is_ok());
    h.frame();
    assert_eq!(heights(&h, [items[1]]), [12.0]);

    // A sheet's later layer goes over its earlier ones, whether what it
    // finds is by class or not.
    let prose = h.mount(div().child(h2().class(app::big)));
    let heading = h.ui().children(prose).next().unwrap();
    h.frame();
    assert_eq!(heights(&h, [heading]), [15.0]);
    h.ui_mut().set_class(prose, app::prose, true);
    h.frame();
    assert_eq!(heights(&h, [heading]), [16.0]);
}

#[test]
fn a_sheet_added_later_styles_what_is_there() {
    let mut h = with(&[]);
    let title = h.mount(h1());
    h.frame();
    assert_eq!(heights(&h, [title]), [0.0]);
    h.ui_mut().add_stylesheet(&app::STYLESHEET);
    h.frame();
    assert_eq!(heights(&h, [title]), [10.0]);
}

#[test]
fn a_components_sheet_styles_only_the_elements_in_it() {
    mod component {
        scenery_ui::css!(
            "h1 { height: 20px }
             .card h1 { height: 21px }"
        );
    }
    let mut h = with(&[]);
    let outside = h.mount(h1());
    let card = h.mount(div().class(component::card).child(h1()));
    let inside = h.ui().children(card).next().unwrap();
    h.frame();
    assert_eq!(heights(&h, [outside, inside]), [0.0, 21.0]);
    h.ui_mut().add_stylesheet(&component::STYLESHEET);
    h.frame();
    assert_eq!(heights(&h, [outside, inside]), [20.0, 21.0]);
}

#[test]
fn hovering_an_element_restyles_it() {
    mod hover {
        scenery_ui::css!(
            "li { height: 20px } li:hover { height: 30px }"
        );
    }
    let mut h = with(&[&hover::STYLESHEET]);
    let item = h.mount(li());
    h.frame();
    h.move_to((5.0, 5.0));
    h.frame();
    assert_eq!(heights(&h, [item]), [30.0]);
}

#[test]
fn an_app_restyles_what_browsers_style() {
    mod sheet {
        scenery_ui::css!("dialog { width: 123px }");
    }
    let mut h = with(&[]);
    let id = h.mount(dialog().child("Sure?"));
    h.ui_mut().show_popover(id);
    h.frame();
    assert_ne!(h.rect(id).width(), 123.0);
    h.ui_mut().add_stylesheet(&sheet::STYLESHEET);
    h.frame();
    assert_eq!(h.rect(id).width(), 123.0);
}

#[test]
fn builders_say_which_element_they_are() {
    let mut h = with(&[]);
    let mut tag = |node: Div| {
        let id = h.mount(node);
        h.ui().tag(id)
    };
    assert_eq!(tag(div()), Some(Tag::Div));
    assert_eq!(tag(h2()), Some(Tag::H2));
    // Another's sets go over it only if it says one.
    assert_eq!(tag(h2().merge(div())), Some(Tag::H2));
    assert_eq!(tag(h2().merge(h1())), Some(Tag::H1));
    let tag = |h: &mut Harness, id| h.ui().tag(id);
    let id = h.mount(dialog());
    assert_eq!(tag(&mut h, id), Some(Tag::Dialog));
    let id = h.mount(text_input());
    assert_eq!(tag(&mut h, id), Some(Tag::Input));
    let id = h.mount(text("words"));
    assert_eq!(tag(&mut h, id), None);
}

#[test]
fn checked_is_found_while_it_is() {
    mod sheet {
        scenery_ui::css!(
            ".tick { height: 10px }
             .tick:checked { height: 20px }
             .tick:checked .mark { height: 5px }"
        );
    }
    let mut h = with(&[]);
    let on = RwSignal::new(true);
    let mark = div().class(sheet::mark);
    let node = div().class(sheet::tick).child(mark);
    let id = h.mount(
        node.role(Role::Switch).aria_checked(move || on.get()),
    );
    let mark = h.ui().children(id).next().unwrap();
    h.frame();
    assert_eq!(heights(&h, [id, mark]), [20.0, 5.0]);
    on.set(false);
    h.frame();
    assert_eq!(heights(&h, [id, mark]), [10.0, 0.0]);
    h.ui_mut().set_access(id, |access| access.toggled(true));
    h.frame();
    assert_eq!(heights(&h, [id, mark]), [20.0, 5.0]);
    let tick =
        |role| div().class(sheet::tick).role(role).aria_checked(true);
    let always = h.mount(tick(Role::CheckBox));
    // A button is pressed, not checked.
    let pressed = h.mount(tick(Role::Button));
    h.frame();
    assert_eq!(heights(&h, [always, pressed]), [20.0, 10.0]);
}
