//! Developer tools for [`scenery_ui`], as browsers have them: what a
//! window is made of, seen as it runs.
//!
//! [`DevTools`] is a [`Ui`] of its own beside the one it looks into, so
//! neither the application's styles nor its pauses reach it, and its own
//! frames aren't among those it tells of. All it shows it asks of
//! [`scenery_ui::devtools`], which answers in text too.
//!
//! It knows nothing of a platform. A host draws its window over the
//! inspected one, and has it look at input first: `scenery_ui_winit` does
//! with its `devtools` feature.
#![warn(missing_docs)]

mod highlight;

use std::time::Duration;

use kurbo::Point;
use scenery_ui::scenery_text::FontSystem;
use scenery_ui::ui_events::keyboard::{
    Key, KeyState, KeyboardEvent, Modifiers, NamedKey,
};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{NodeId, RwSignal, Ui, WindowId};

use highlight::Shown;

/// Developer tools for a window of a [`Ui`].
#[derive(Debug)]
pub struct DevTools {
    ui: Ui,
    over: WindowId,
    picking: bool,
    /// Where the pointer last was while picking, in the inspected
    /// window's logical pixels.
    pointer: Option<Point>,
    highlight: RwSignal<Option<Shown>>,
    selected: Option<NodeId>,
}

impl DevTools {
    /// Tools with nothing selected, their text set in `fonts`.
    #[must_use]
    pub fn new(fonts: FontSystem) -> Self {
        let mut ui = Ui::with_fonts(fonts);
        let over = ui.add_window();
        let highlight = RwSignal::new(None);
        ui.mount_view(ui.content(over), || {
            highlight::view(highlight)
        })
        .expect("a window's root holds children");
        Self {
            ui,
            over,
            picking: false,
            pointer: None,
            highlight,
            selected: None,
        }
    }

    /// The tools' own nodes, for a host to draw.
    #[must_use]
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The window to draw over all of the inspected one: what points at a
    /// node there. It takes no input.
    #[must_use]
    pub fn over(&self) -> WindowId {
        self.over
    }

    /// Whether a node is being picked. The inspected window's pointer is
    /// then for [`point`](Self::point), all but its scrolls.
    #[must_use]
    pub fn is_picking(&self) -> bool {
        self.picking
    }

    /// Starts picking a node or, with `false`, stops.
    pub fn set_picking(&mut self, picking: bool) {
        self.picking = picking;
        self.pointer = None;
        if !picking {
            self.point_at(None);
        }
    }

    /// The node last picked, which may have been removed since.
    #[must_use]
    pub fn selected(&self) -> Option<NodeId> {
        self.selected
    }

    /// Does what `event` is a shortcut for, and returns whether it is
    /// one, which no one else should then be sent.
    ///
    /// Ctrl+Shift+C, or with Cmd, starts and stops picking, and Escape
    /// stops it.
    pub fn shortcut(&mut self, event: &KeyboardEvent) -> bool {
        let held = event.modifiers;
        let command = held == Modifiers::CONTROL | Modifiers::SHIFT
            || held == Modifiers::META | Modifiers::SHIFT;
        let picks = match &event.key {
            Key::Character(c) if command => {
                c.eq_ignore_ascii_case("c")
            }
            Key::Named(NamedKey::Escape) => self.picking,
            _ => false,
        };
        if picks && event.state == KeyState::Down && !event.repeat {
            self.set_picking(!self.picking);
        }
        picks
    }

    /// Follows the pointer over `window` of `app` while picking: what is
    /// drawn under it is highlighted, and a press selects that and ends
    /// the picking.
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
            self.selected = node;
            self.set_picking(false);
        } else {
            self.point_at(
                node.and_then(|id| Shown::of(app, window, id)),
            );
        }
    }

    /// Readies a frame for `now`, after `app` had its own: what it points
    /// at in `window` is followed as that moves.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn frame(
        &mut self,
        app: &Ui,
        window: WindowId,
        now: Duration,
    ) {
        let (size, scale) = app.viewport(window);
        self.ui.set_viewport(self.over, size, scale);
        if let Some(at) = self.pointer {
            // What is under the pointer may have scrolled away.
            let node = app.pick(window, at);
            self.point_at(
                node.and_then(|id| Shown::of(app, window, id)),
            );
        }
        self.ui.frame(now);
    }

    fn point_at(&self, shown: Option<Shown>) {
        if self.highlight.with(|before| *before != shown) {
            self.highlight.set(shown);
        }
    }
}
