//! The example's nodes and state, apart from its window so that tests can
//! use them without one.

use scenery_ui::style::Class;
use scenery_ui::{
    ClosedBy, Content, Dialog, Div, EventCx, IntoNode, NodeBuilder,
    NodeRef, ParentBuilder, Popover, PopoverTargetAction, Role,
    RwSignal, bind, dialog, div, text,
};

mod css {
    scenery_ui::include_css!("popovers.css");
}

/// The whole window.
pub fn popovers_app() -> impl IntoNode {
    let said = RwSignal::new("Nothing chosen yet".to_owned());
    let deleting = RwSignal::new(false);
    let sharing = RwSignal::new(false);
    div()
        .class(css::app)
        .child(
            text("Popovers and dialogs")
                .class(css::title)
                .role(Role::Heading),
        )
        .child(
            // It clips what is in it, but not what opens from it.
            div()
                .class(css::bar)
                .child(file_menu(said))
                .child(toast())
                .child(hinted())
                .child(
                    button("Share…")
                        .on_click(move |_| sharing.set(true)),
                )
                .child(
                    button("Delete…")
                        .on_click(move |_| deleting.set(true)),
                )
                .child(share_dialog(sharing, said))
                .child(delete_dialog(deleting, said)),
        )
        .child(text(move || said.get()).class(css::said))
}

fn button(label: impl Into<Content>) -> Div {
    div().class(css::button).focusable(true).child(text(label))
}

/// A menu with another in it. The buttons open them with no handler, and
/// Escape, a press elsewhere or another popover closes them.
///
/// The second opens as it is pointed at, too. A click then has it stay
/// when the pointer goes elsewhere, rather than close it.
fn file_menu(said: RwSignal<String>) -> Div {
    let (menu, recent) = (NodeRef::new(), NodeRef::new());
    // Closing the first closes what was opened from it.
    let item = move |label: &'static str| {
        menu_item(label).on_click(move |cx| {
            said.set(format!("Chose “{label}”"));
            if let Some(menu) = menu.get_untracked() {
                cx.defer(move |ui| {
                    ui.hide_popover(menu);
                });
            }
        })
    };
    div().child(button("File").popover_target(menu)).child(
        menu_box("File", css::below)
            .node_ref(menu)
            .child(item("New project"))
            .child(item("Open…"))
            .child(
                menu_item("Open recent  ›")
                    .interest_for(recent)
                    .popover_target(recent)
                    .popover_target_action(PopoverTargetAction::Show),
            )
            .child(item("Save"))
            .child(
                menu_box("Open recent", css::beside)
                    .node_ref(recent)
                    .child(item("intro.scenery"))
                    .child(item("titles.scenery"))
                    .child(item("credits.scenery")),
            ),
    )
}

fn menu_box(name: &'static str, place: Class) -> Div {
    div()
        .class([css::popup, css::menu, place])
        .popover(Popover::Auto)
        .role(Role::Menu)
        .aria_label(name)
}

fn menu_item(label: &'static str) -> Div {
    div()
        .class(css::item)
        .focusable(true)
        .role(Role::MenuItem)
        .child(label)
}

/// A message that stays until it is told to go. It leaves the rest of the
/// window as it is, so it is a manual popover and no dialog.
fn toast() -> Div {
    let shown = RwSignal::new(false);
    let toast = NodeRef::new();
    let label = move || {
        if shown.get() {
            "Hide toast"
        } else {
            "Show toast"
        }
    };
    div()
        .child(
            button(label)
                .on_click(move |_| shown.update(|s| *s = !*s)),
        )
        .child(
            div()
                .class([css::popup, css::toast])
                .popover(Popover::Manual)
                .node_ref(toast)
                .open(bind(shown))
                .role(Role::Status)
                .child("Exported titles.mp4")
                .child(
                    button("Dismiss")
                        .popover_target(toast)
                        .popover_target_action(
                            PopoverTargetAction::Hide,
                        ),
                ),
        )
}

/// A button that says what it does while the pointer or the keyboard is
/// on it. A hint leaves menus open.
fn hinted() -> Div {
    let hint = NodeRef::new();
    div().child(button("Hover me").interest_for(hint)).child(
        div()
            .class([css::popup, css::hint])
            .popover(Popover::Hint)
            .node_ref(hint)
            .child("A hint, which leaves menus open"),
    )
}

/// A dialog that a press outside it closes too.
fn share_dialog(
    sharing: RwSignal<bool>,
    said: RwSignal<String>,
) -> Dialog {
    dialog_box(
        "Share the project",
        "Anyone with the link can view it.",
    )
    .open(bind(sharing))
    .closed_by(ClosedBy::Any)
    .on_toggle(move |_, open| {
        if !open {
            said.set("Closed the share dialog".into());
        }
    })
    .child(buttons([
        button("Copy link").autofocus(true),
        button("Done").on_click(move |_| sharing.set(false)),
    ]))
}

/// A dialog that asks once more before Escape closes it.
fn delete_dialog(
    deleting: RwSignal<bool>,
    said: RwSignal<String>,
) -> Dialog {
    let warned = RwSignal::new(false);
    let answer = move |label, says: &'static str| {
        button(label).on_click(move |_| {
            said.set(says.into());
            deleting.set(false);
        })
    };
    dialog_box("Delete the project?", "This can't be undone.")
        .open(bind(deleting))
        .on_toggle(move |_, _| warned.set(false))
        .on_cancel(move |cx: &mut EventCx<'_>| {
            if !warned.get_untracked() {
                warned.set(true);
                cx.prevent_default();
            }
        })
        .child(
            text("Press Escape once more to keep it.")
                .class(css::warning)
                .class_if(move || warned.get(), css::warned),
        )
        .child(buttons([
            answer("Keep it", "Kept the project"),
            answer("Delete", "Deleted the project")
                .class(css::danger),
        ]))
}

/// A dialog called what its heading says.
fn dialog_box(title: &'static str, about: &'static str) -> Dialog {
    let heading = NodeRef::new();
    dialog()
        .class([css::popup, css::dialog])
        .aria_labelled_by(heading)
        .child(
            text(title)
                .class(css::heading)
                .role(Role::Heading)
                .node_ref(heading),
        )
        .child(text(about).class(css::about))
}

fn buttons(buttons: [Div; 2]) -> Div {
    div().class(css::buttons).children(buttons)
}
