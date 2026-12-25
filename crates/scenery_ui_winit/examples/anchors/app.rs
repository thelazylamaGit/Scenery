//! The example's nodes and state, apart from its window so that tests can
//! use them without one.

use kurbo::Point;
use scenery_ui::style::{Class, Styled, px};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, IntoNode, NodeBuilder, NodeRef, ParentBuilder, Popover,
    PopoverTargetAction, Role, RwSignal, div, text,
};

mod css {
    scenery_ui::include_css!("anchors.css");
}

/// The whole window.
pub fn anchors_app() -> impl IntoNode {
    div()
        .class(css::app)
        .child(text("Anchors").class(css::title).role(Role::Heading))
        .child(tabs())
        .child(
            div()
                .class(css::row)
                .child(tooltips())
                .child(insert_menu())
                .child(frame_rates()),
        )
        .child(pad())
}

fn button(label: &'static str) -> Div {
    div().class(css::button).focusable(true).child(label)
}

/// Tabs, and a highlight under the chosen one. The stylesheet has the
/// chosen tab be the highlight's anchor, and the highlight's edges move
/// to its with a transition.
fn tabs() -> Div {
    let chosen = RwSignal::new(0);
    let names = ["Layout", "Typography", "Motion", "Export settings"];
    div()
        .class(css::tabs)
        .role(Role::TabList)
        .child(div().class(css::highlight))
        .children(names.into_iter().enumerate().map(|(at, name)| {
            div()
                .class(css::tab)
                .class_if(move || chosen.get() == at, css::chosen)
                .focusable(true)
                .role(Role::Tab)
                .aria_selected(move || chosen.get() == at)
                .on_click(move |_| chosen.set(at))
                .child(name)
        }))
}

/// Buttons with a tooltip on each side, which open with no handler.
fn tooltips() -> Div {
    div()
        .class(css::group)
        .child(tipped(button("Top"), css::top, "Above, if it fits"))
        .child(tipped(button("Right"), css::right, "To the right"))
        .child(tipped(button("Bottom"), css::bottom, "Below it"))
        .child(tipped(
            button("Disabled").set_disabled(true),
            css::top,
            "Select a layer first",
        ))
}

/// `of` with a tooltip that says `words` on a side of it.
fn tipped(of: Div, side: Class, words: &'static str) -> Div {
    let tip = NodeRef::new();
    div().child(of.interest_for(tip)).child(
        div()
            .class([css::popup, css::tip, side])
            .popover(Popover::Hint)
            .node_ref(tip)
            .child(words),
    )
}

/// A menu whose submenus open as they are pointed at. In a narrow window
/// they open on its other side.
fn insert_menu() -> Div {
    let menu = NodeRef::new();
    div().child(button("Insert").popover_target(menu)).child(
        menu_box("Insert", css::below)
            .node_ref(menu)
            .child(item("Text"))
            .child(submenu(
                "Shape",
                [
                    item("Rectangle"),
                    item("Ellipse"),
                    submenu(
                        "Polygon",
                        ["Triangle", "Pentagon", "Star"].map(item),
                    ),
                ],
            ))
            .child(submenu("Media", ["Image", "Video"].map(item)))
            .child(item("Camera")),
    )
}

/// An item and the menu it opens. A click has the menu stay when the
/// pointer goes elsewhere.
fn submenu(
    name: &'static str,
    items: impl IntoIterator<Item = Div>,
) -> Div {
    let menu = NodeRef::new();
    div()
        .child(
            item(name)
                .child(text("›").class(css::arrow))
                .interest_for(menu)
                .popover_target(menu)
                .popover_target_action(PopoverTargetAction::Show),
        )
        .child(
            menu_box(name, css::beside)
                .node_ref(menu)
                .children(items),
        )
}

fn menu_box(name: &'static str, side: Class) -> Div {
    div()
        .class([css::popup, css::menu, side])
        .popover(Popover::Auto)
        .role(Role::Menu)
        .aria_label(name)
}

fn item(name: &'static str) -> Div {
    div()
        .class(css::item)
        .focusable(true)
        .role(Role::MenuItem)
        .child(name)
}

/// A button and a list as wide as it is, however long its label.
fn frame_rates() -> Div {
    let list = NodeRef::new();
    let rate = RwSignal::new("24 frames a second, as in films");
    let rates = [
        "24 frames a second, as in films",
        "30 frames a second",
        "60 frames a second",
    ];
    div()
        .child(
            div()
                .class(css::button)
                .focusable(true)
                .popover_target(list)
                .child(text(move || rate.get())),
        )
        .child(
            menu_box("Frame rate", css::below)
                .class(css::same_width)
                .node_ref(list)
                .children(rates.map(|name| {
                    item(name)
                        .popover_target(list)
                        .popover_target_action(
                            PopoverTargetAction::Hide,
                        )
                        .on_click(move |_| rate.set(name))
                })),
        )
}

/// A dot to drag, and a label that keeps to a side of it with room. They
/// know nothing of each other but the anchor.
fn pad() -> Div {
    let dot = NodeRef::new();
    let at = RwSignal::new(Point::new(340.0, 120.0));
    let to = move |x: f64, y: f64, size: kurbo::Size| {
        at.set(Point::new(
            x.clamp(0.0, size.width),
            y.clamp(0.0, size.height),
        ));
    };
    div()
        .class(css::pad)
        .child(
            div()
                .class(css::dot)
                .node_ref(dot)
                .left(move || px(at.get().x))
                .top(move || px(at.get().y)),
        )
        .child(
            div()
                .class([css::popup, css::label])
                .position_anchor(dot)
                .child("Press or drag anywhere here"),
        )
        .on_pointer(move |cx, event| {
            let pressed = match event {
                PointerEvent::Down(_) => {
                    cx.capture_pointer();
                    true
                }
                PointerEvent::Move(update) => {
                    !update.current.buttons.is_empty()
                }
                _ => false,
            };
            if pressed && let Some(point) = cx.point() {
                to(point.x, point.y, cx.size());
            }
        })
}
