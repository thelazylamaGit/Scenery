//! Developer tools for [`scenery_ui`], as browsers have them: what a
//! window is made of, seen as it runs.
//!
//! [`DevTools`] is a [`Ui`] of its own beside the one it looks into, so
//! neither the application's styles nor its pauses reach it, and its own
//! frames aren't among those it tells of. All it shows it asks of
//! [`scenery_ui::devtools`], which answers in text too.
//!
//! It knows nothing of a platform. A host draws one of its windows over
//! the inspected one and the other, the panel, where it likes, and sends
//! input to each: `scenery_ui_winit` does with its `devtools` feature.
#![warn(missing_docs)]

mod element;
mod frames;
mod graph;
mod highlight;
mod panel;
mod shared;
mod tree;

use std::time::Duration;

use kurbo::Point;
use scenery_ui::scenery_text::FontSystem;
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{NodeId, Ui, WindowId};

use highlight::Shown;
use panel::Tabs;
use shared::Shared;

/// Developer tools for a window of a [`Ui`].
///
/// A host has one for each window with tools. For each frame it calls
/// [`Ui::frame`] on the application's and then [`frame`](Self::frame)
/// here, and draws again when either's [`next_frame`](Ui::next_frame) is
/// due.
pub struct DevTools {
    ui: Ui,
    over: WindowId,
    panel: WindowId,
    shared: Shared,
    tabs: Tabs,
    /// Where the pointer last was while picking, in the inspected
    /// window's logical pixels.
    pointer: Option<Point>,
    /// Whether the panel was open in the last frame.
    was_open: bool,
}

/// Where the panel was asked to be, beside the window it looks into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Dock {
    /// At its right.
    #[default]
    Right,
    /// Below it.
    Bottom,
}

impl DevTools {
    /// Tools with nothing selected and the panel closed, their text set
    /// in `fonts`.
    #[must_use]
    pub fn new(fonts: FontSystem) -> Self {
        let mut ui = Ui::with_fonts(fonts);
        let (over, panel) = (ui.add_window(), ui.add_window());
        // Made as the panel's view is, for the signals to go with it.
        let mut made = None;
        ui.mount_view(ui.content(panel), || {
            let shared = Shared::new();
            let tabs = Tabs::new(shared);
            made = Some((shared, tabs.clone()));
            panel::view(shared, tabs)
        })
        .expect("a window's root holds children");
        let (shared, tabs) = made.expect("the view was made");
        ui.mount_view(ui.content(over), || highlight::view(shared))
            .expect("a window's root holds children");
        Self {
            ui,
            over,
            panel,
            shared,
            tabs,
            pointer: None,
            was_open: false,
        }
    }

    /// The tools' own nodes, for a host to draw.
    #[must_use]
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The tools' own nodes, for a host to size the
    /// [panel's](Self::panel) window and send it input.
    pub fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// The window to draw over all of the inspected one: what points at a
    /// node there. It takes no input, and is sized as that is.
    #[must_use]
    pub fn over(&self) -> WindowId {
        self.over
    }

    /// The panel's window, to draw while it is [open](Self::is_open).
    #[must_use]
    pub fn panel(&self) -> WindowId {
        self.panel
    }

    /// Whether the panel is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.shared.open.get_untracked()
    }

    /// Opens or closes the panel.
    pub fn set_open(&mut self, open: bool) {
        self.shared.open.set(open);
    }

    /// Where the panel is asked to be, by its own buttons.
    #[must_use]
    pub fn dock(&self) -> Dock {
        self.shared.dock.get_untracked()
    }

    /// Whether a node is being picked. The inspected window's pointer is
    /// then for [`point`](Self::point), all but its scrolls.
    #[must_use]
    pub fn is_picking(&self) -> bool {
        self.shared.picking.get_untracked()
    }

    /// Starts picking a node or, with `false`, stops.
    pub fn set_picking(&mut self, picking: bool) {
        self.shared.picking.set(picking);
        self.pointer = None;
        if !picking {
            self.point_at(None);
        }
    }

    /// The node selected, by picking it or in the panel. It may have been
    /// removed since.
    #[must_use]
    pub fn selected(&self) -> Option<NodeId> {
        self.shared.selected.get_untracked()
    }

    /// Selects a node of the inspected window, or none.
    pub fn select(&mut self, node: Option<NodeId>) {
        self.shared.select(node);
    }

    /// Does what `event` is a shortcut for, and returns whether it is
    /// one, which no one else should then be sent.
    ///
    /// Ctrl+Shift+C, or with Cmd, starts and stops picking, and Escape
    /// stops it. F12 and Ctrl+Shift+I open and close the panel.
    pub fn shortcut(&mut self, event: &KeyboardEvent) -> bool {
        let held = event.modifiers;
        let command = held == Modifiers::CONTROL | Modifiers::SHIFT
            || held == Modifiers::META | Modifiers::SHIFT;
        let is = |letter: &str| match &event.key {
            Key::Character(c) => {
                command && c.eq_ignore_ascii_case(letter)
            }
            _ => false,
        };
        let named = |key| event.key == Key::Named(key);
        let picks =
            is("c") || (named(NamedKey::Escape) && self.is_picking());
        let opens = is("i") || named(NamedKey::F12);
        if event.state == KeyState::Down && !event.repeat {
            if picks {
                self.set_picking(!self.is_picking());
            } else if opens {
                self.set_open(!self.is_open());
            }
        }
        picks || opens
    }

    /// Follows the pointer over `window` of `app` while picking: what is
    /// drawn under it is highlighted, and a press selects that, opens the
    /// panel on it and ends the picking.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn point(
        &mut self,
        app: &Ui,
        window: WindowId,
        event: &PointerEvent,
    ) {
        let (_, scale) = app.viewport(window);
        let state = match event {
            PointerEvent::Move(update) => &update.current,
            PointerEvent::Down(press) => &press.state,
            PointerEvent::Leave(_) | PointerEvent::Cancel(_) => {
                self.pointer = None;
                self.point_at(None);
                return;
            }
            _ => return,
        };
        let at = Point::new(state.position.x, state.position.y);
        let at = (at.to_vec2() / scale).to_point();
        self.pointer = Some(at);
        let node = app.pick(window, at);
        if let PointerEvent::Down(_) = event {
            self.set_picking(false);
            self.select(node);
            self.tabs.show_elements();
            self.set_open(true);
        } else {
            self.point_at(
                node.and_then(|id| Shown::of(app, window, id)),
            );
        }
    }

    /// Readies a frame for `now`, after `app` had its own: asks it for
    /// what the panel shows of `window`, and does there what was asked
    /// for in the panel. `app` may then need another.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn frame(
        &mut self,
        app: &mut Ui,
        window: WindowId,
        now: Duration,
    ) {
        let (size, scale) = app.viewport(window);
        self.ui.set_viewport(self.over, size, scale);
        let open = self.is_open();
        if open != self.was_open {
            self.was_open = open;
            app.report_frames(open);
            self.shared.hovered.set(None);
            self.shared.alike.set(Vec::new());
            // For there to be a panel to tell of what is read below.
            self.ui.frame(now);
        }
        if open {
            self.tabs.read(app, window, &mut self.ui, now);
        }
        let pointed = match self.pointer {
            // What is under the pointer may have scrolled away.
            Some(at) => app.pick(window, at),
            None => self.shared.hovered.get_untracked(),
        };
        self.point_at(
            pointed.and_then(|id| Shown::of(app, window, id)),
        );
        let outlined = self.shared.alike.with_untracked(|alike| {
            highlight::areas(app, window, alike)
        });
        self.shared.set(self.shared.outlined, outlined);
        self.ui.frame(now);
    }

    /// Takes how long drawing and submitting the last
    /// [`frame`](Self::frame) took the CPU, for a host that measures it.
    /// Waiting for the display shouldn't be in it. The panel may then want
    /// [another frame](Ui::next_frame), to show it.
    ///
    /// Once told of one, it shows each frame when it has been told of it,
    /// or of the next.
    pub fn drew(&mut self, took: Duration) {
        if self.is_open() {
            self.tabs.drew(took);
        }
    }

    fn point_at(&self, shown: Option<Shown>) {
        self.shared.set(self.shared.highlight, shown);
    }
}

impl std::fmt::Debug for DevTools {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("DevTools")
            .field("open", &self.is_open())
            .field("picking", &self.is_picking())
            .field("selected", &self.selected())
            .finish_non_exhaustive()
    }
}
