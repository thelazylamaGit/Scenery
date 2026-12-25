//! The panel: its bar of buttons and tabs, and the sections in each tab.
//!
//! A section is apart from the others: it has its own nodes, and asks the
//! inspected `Ui` for what they show. Another is added to a tab here.

use std::rc::Rc;
use std::time::Duration;

use scenery_ui::devtools::FrameReport;
use scenery_ui::{
    Child, Div, IntoChild, IntoNode, NodeBuilder, ParentBuilder,
    Role, RwSignal, Ui, WindowId, div, show, text,
};

use crate::Dock;
use crate::element::ElementSection;
use crate::frames::FramesSection;
use crate::shared::Shared;
use crate::tree::TreeSection;

pub(crate) mod css {
    scenery_ui::include_css!("panel.css");
}

/// Something the panel shows of a window.
pub(crate) trait Section {
    /// The nodes it shows it with, made each time its tab is opened.
    fn view(&self) -> Div;

    /// Asks `app` for what it shows of `window`, and does there what it
    /// was asked to. Called after each of `app`'s frames while it is
    /// shown in `tools`.
    fn read(&self, app: &mut Ui, window: WindowId, tools: &mut Ui);

    /// Takes what a frame of `app`'s `window`, for the moment `now`, did.
    /// Called for each while the panel is open, shown or not.
    fn hear(
        &self,
        app: &Ui,
        report: &FrameReport,
        window: WindowId,
        now: Duration,
    ) {
        let _ = (app, report, window, now);
    }

    /// Takes how long drawing what was heard of last took the CPU.
    fn drew(&self, took: Duration) {
        let _ = took;
    }
}

struct Tab {
    name: &'static str,
    sections: Vec<Box<dyn Section>>,
}

/// The panel's tabs, and which is open.
#[derive(Clone)]
pub(crate) struct Tabs {
    all: Rc<[Tab]>,
    open: RwSignal<usize>,
}

impl Tabs {
    pub(crate) fn new(shared: Shared) -> Self {
        Self {
            all: Rc::new([
                Tab {
                    name: "Elements",
                    sections: vec![
                        Box::new(TreeSection::new(shared)),
                        Box::new(ElementSection::new(shared)),
                    ],
                },
                Tab {
                    name: "Rendering",
                    sections: vec![Box::new(FramesSection::new(
                        shared,
                    ))],
                },
            ]),
            open: RwSignal::new(0),
        }
    }

    /// Opens the tab a selected node is looked at in.
    pub(crate) fn show_elements(&self) {
        self.open.set(0);
    }

    pub(crate) fn read(
        &self,
        app: &mut Ui,
        window: WindowId,
        tools: &mut Ui,
        now: Duration,
    ) {
        if let Some(report) = app.frame_report() {
            for section in self.all.iter().flat_map(|t| &t.sections) {
                section.hear(app, report, window, now);
            }
        }
        let tab = &self.all[self.open.get_untracked()];
        for section in &tab.sections {
            section.read(app, window, tools);
        }
    }

    pub(crate) fn drew(&self, took: Duration) {
        for section in self.all.iter().flat_map(|t| &t.sections) {
            section.drew(took);
        }
    }
}

/// All of the panel, there only while it is open.
pub(crate) fn view(shared: Shared, tabs: Tabs) -> impl IntoNode {
    div().class(css::all).child(show(
        move || shared.open.get(),
        move || {
            div()
                .class(css::panel)
                .child(bar(shared, &tabs))
                .children(body(&tabs))
        },
    ))
}

fn bar(shared: Shared, tabs: &Tabs) -> Div {
    let Shared {
        picking,
        dock,
        open,
        ..
    } = shared;
    let tab = |(index, tab): (usize, &Tab)| {
        let opened = tabs.open;
        toggle(tab.name, move || opened.get() == index)
            .role(Role::Tab)
            .on_click(move |_| opened.set(index))
    };
    let place = |name, at| {
        toggle(name, move || dock.get() == at)
            .on_click(move |_| dock.set(at))
    };
    div()
        .class(css::bar)
        .child(
            toggle("Pick", move || picking.get())
                .on_click(move |_| picking.update(|on| *on = !*on)),
        )
        .children(tabs.all.iter().enumerate().map(tab))
        .child(div().class(css::space))
        .child(place("Right", Dock::Right))
        .child(place("Bottom", Dock::Bottom))
        .child(button("Close").on_click(move |_| open.set(false)))
}

fn body(tabs: &Tabs) -> Vec<Child> {
    let open = tabs.open;
    let shown = |index: usize| {
        let all = tabs.all.clone();
        show(
            move || open.get() == index,
            move || {
                let sections = &all[index].sections;
                div()
                    .class(css::tab)
                    .children(sections.iter().map(|s| s.view()))
            },
        )
    };
    let all = 0..tabs.all.len();
    all.map(|index| shown(index).into_child()).collect()
}

/// A button that says `name`.
pub(crate) fn button(name: &'static str) -> Div {
    div()
        .class(css::button)
        .role(Role::Button)
        .focusable(true)
        .child(text(name))
}

/// A button that stays pressed while `on` holds.
pub(crate) fn toggle(
    name: &'static str,
    on: impl Fn() -> bool + Copy + 'static,
) -> Div {
    button(name).class_if(on, css::on).aria_checked(on)
}
