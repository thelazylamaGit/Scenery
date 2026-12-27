//! Zooming a window, as browsers do.

use kurbo::{Rect, Size};
use ui_events::ScrollDelta;
use ui_events::keyboard::{Key, KeyboardEvent, Modifiers};

use super::{Ui, WindowId};
use crate::event::{Handlers, Payload, ScrollPhase};
use crate::flags::Flags;
use crate::node::{Kind, NodeId};

/// What the keys and the wheel step through: Chrome's.
const LEVELS: [f64; 17] = [
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    0.75,
    0.8,
    0.9,
    1.0,
    1.1,
    1.25,
    1.5,
    1.75,
    2.0,
    2.5,
    3.0,
    4.0,
    5.0,
];

const LEAST: f64 = LEVELS[0];
const MOST: f64 = LEVELS[LEVELS.len() - 1];

/// How far apart two zooms are that aren't the same level: enough for one
/// that was saved as a rounded percentage.
const APART: f64 = 0.005;

/// How far a touchpad moves for a level, in logical pixels before the zoom.
const PIXELS_PER_LEVEL: f64 = 100.0;

/// The key that zooms with the wheel, `+`, `-` or `0`.
const COMMAND: Modifiers = if cfg!(target_os = "macos") {
    Modifiers::META
} else {
    Modifiers::CONTROL
};

impl Ui {
    /// How far `window` is zoomed: 1 unless it was, 2 for twice as large.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    #[must_use]
    pub fn zoom(&self, window: WindowId) -> f64 {
        self.window(window).zoom
    }

    /// Zooms `window` as a browser does a page: everything in it is `zoom`
    /// times as large, and laid out again in the room that leaves. From a
    /// quarter to 5 times; what is beyond is as near as that allows.
    ///
    /// A stylesheet's `@media` widths are of the window as zoomed, and what
    /// is drawn stays sharp. The zoom is kept as the window is resized or
    /// moves to a display of another scale.
    ///
    /// Users zoom with Ctrl (Cmd on macOS) and `+`, `-` or the wheel, and
    /// go back to 1 with `0`. A handler that wants one of those for itself
    /// [prevents](crate::EventCx::prevent_default) it, and
    /// [`set_user_zoom`](Self::set_user_zoom) has none of them zoom.
    ///
    /// ```
    /// use scenery_ui::Ui;
    ///
    /// let mut ui = Ui::new();
    /// let window = ui.add_window();
    /// ui.set_zoom(window, 1.25);
    /// // 800 across before.
    /// assert_eq!(ui.viewport(window).0.width, 640.0);
    /// ```
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`, or `zoom` is NaN.
    pub fn set_zoom(&mut self, window: WindowId, zoom: f64) {
        assert!(!zoom.is_nan(), "a zoom is a number");
        let index = self.window_index(window);
        let zoom = zoom.clamp(LEAST, MOST);
        let before =
            std::mem::replace(&mut self.windows[index].zoom, zoom);
        self.fit_viewport(index);
        if before != zoom {
            self.tell_of_zoom(window, zoom);
        }
    }

    /// Whether users can zoom `window` with the keys and the wheel, as they
    /// can unless told otherwise. [`set_zoom`](Self::set_zoom) zooms it
    /// either way.
    ///
    /// Without it, the wheel scrolls with Ctrl held as it does without. For
    /// an application whose window has one size, as a video player's, or
    /// that has its own controls for the zoom.
    ///
    /// # Panics
    ///
    /// If `window` is from another `Ui`.
    pub fn set_user_zoom(&mut self, window: WindowId, zooms: bool) {
        let index = self.window_index(window);
        self.windows[index].user_zoom = zooms;
    }

    /// Whether a key or the wheel zooms `window` with `held` held. Alt with
    /// it types on some keyboards.
    pub(super) fn zooms(
        &self,
        window: usize,
        held: Modifiers,
    ) -> bool {
        self.windows[window].user_zoom
            && held.contains(COMMAND)
            && !held.contains(Modifiers::ALT)
    }

    /// Tells what listens in `window` that it is zoomed by `zoom` now.
    fn tell_of_zoom(&mut self, window: WindowId, zoom: f64) {
        // Looked for each time, as the next frame lays all of them out.
        let hears = |id: &NodeId| {
            let handlers = self.handlers[id.slot()].as_deref();
            handlers.is_some_and(Handlers::hears_zooms)
        };
        let listening: Vec<NodeId> =
            self.descendants(window.0).filter(hears).collect();
        for id in listening {
            self.dispatch_alone_to(id, Payload::Zoom(zoom));
        }
    }

    /// Has a window's drawing area be what its host gave, zoomed. If that
    /// is a change, the next frame lays it out again and damages all of it.
    pub(super) fn fit_viewport(&mut self, index: usize) {
        let state = &mut self.windows[index];
        let (given, scale_factor) = state.given;
        let size = given / state.zoom;
        let scale = scale_factor * state.zoom;
        let before = (state.size, state.scale);
        if before == (size, scale) {
            return;
        }
        (state.size, state.scale) = (size, scale);
        state.pending.add(Rect::from_origin_size((0.0, 0.0), size));
        let root = state.content;
        // The scale is told to assistive technology by the root.
        self.mark(
            root,
            Flags::STYLE | Flags::LAYOUT | Flags::ACCESSIBILITY,
        );
        if before.1 != scale {
            // Every edge snaps to a new grid at a new scale.
            self.mark_subtree(root, Flags::TRANSFORM);
            self.mark_scaled(root);
            self.rescale_pointers(index, before.1 / scale);
        }
        let Size { width, .. } = before.0;
        self.width_changed(WindowId(root), width, size.width);
    }

    /// Marks the widgets under `root` that draw by the scale to be painted
    /// again.
    fn mark_scaled(&self, root: NodeId) {
        for id in self.descendants(root) {
            if let Some(node) = self.nodes.get(id.0)
                && let Kind::Custom(key) = node.kind
                && self
                    .widgets
                    .get(key)
                    .is_some_and(|w| w.reads_scale)
            {
                self.mark(id, Flags::PAINT);
            }
        }
    }

    /// Does what `event`, the press of a key, asks of the zoom, if it is
    /// one of its shortcuts.
    pub(super) fn zoom_by_key(
        &mut self,
        window: usize,
        event: &KeyboardEvent,
    ) {
        if !self.zooms(window, event.modifiers) {
            return;
        }
        let Key::Character(typed) = &event.key else {
            return;
        };
        match typed.as_str() {
            // `=` has the `+` of many keyboards on it, and `-` the `_`.
            "+" | "=" => self.zoom_by_levels(window, 1),
            "-" | "_" => self.zoom_by_levels(window, -1),
            "0" => {
                let window = WindowId(self.windows[window].content);
                self.set_zoom(window, 1.0);
            }
            _ => {}
        }
    }

    /// Zooms by a wheel's or touchpad's `delta`: in as it turns away from
    /// the user, a level for each notch.
    pub(super) fn zoom_by_wheel(
        &mut self,
        window: usize,
        delta: &ScrollDelta,
        phase: ScrollPhase,
    ) {
        // The fingers have lifted.
        if phase == ScrollPhase::Momentum {
            return;
        }
        let state = &mut self.windows[window];
        let levels = match *delta {
            ScrollDelta::LineDelta(_, y)
            | ScrollDelta::PageDelta(_, y) => f64::from(y),
            ScrollDelta::PixelDelta(by) => {
                by.y / state.given.1 / PIXELS_PER_LEVEL
            }
        };
        // Turning back, or a new gesture, starts from nothing.
        if phase == ScrollPhase::Started
            || state.part_level * levels < 0.0
        {
            state.part_level = 0.0;
        }
        let levels = state.part_level + levels;
        state.part_level = levels.fract();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "saturates, far beyond the last level"
        )]
        self.zoom_by_levels(window, levels.trunc() as i32);
    }

    /// Zooms in by `levels`, or out by as many below none.
    fn zoom_by_levels(&mut self, window: usize, levels: i32) {
        let state = &self.windows[window];
        let (id, zoom) = (WindowId(state.content), state.zoom);
        let further = levels.unsigned_abs() as usize;
        let Some(skipped) = further.checked_sub(1) else {
            return;
        };
        let level = if levels > 0 {
            let mut above =
                LEVELS.iter().filter(|&&l| l > zoom + APART);
            above.nth(skipped).unwrap_or(&MOST)
        } else {
            let mut below =
                LEVELS.iter().rev().filter(|&&l| l < zoom - APART);
            below.nth(skipped).unwrap_or(&LEAST)
        };
        self.set_zoom(id, *level);
    }
}
