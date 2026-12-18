//! A [`Ui`] with one window and no event loop or renderer, for tests.

use std::fmt::Write;

use kurbo::{Rect, Size};
use scenery_render::DisplayList;

use crate::element::IntoNode;
use crate::node::{NodeId, NodeKind};
use crate::ui::{Ui, WindowId};

/// A [`Ui`] with one window, driven by hand: mount nodes, run frames,
/// read the trees back as an [outline](Self::outline), and where nodes
/// were put and what the window paints. Needs no window system and no
/// GPU.
///
/// ```
/// use scenery_ui::harness::Harness;
/// use scenery_ui::{text, view};
///
/// let mut harness = Harness::new();
/// harness.mount(view().child(text("Play")).child("Stop"));
/// assert_eq!(
///     harness.outline(),
///     "window\n  view\n    text \"Play\"\n    text \"Stop\"\noverlay\n",
/// );
/// ```
#[derive(Debug)]
pub struct Harness {
    ui: Ui,
    window: WindowId,
}

impl Harness {
    /// A UI with one empty window.
    #[must_use]
    pub fn new() -> Self {
        let mut ui = Ui::new();
        let window = ui.add_window();
        Self { ui, window }
    }

    /// The UI.
    #[must_use]
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The UI, to change.
    pub fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// The window.
    #[must_use]
    pub fn window(&self) -> WindowId {
        self.window
    }

    /// The window's content root.
    #[must_use]
    pub fn root(&self) -> NodeId {
        self.ui.content(self.window)
    }

    /// Mounts `element` as the content root's last child.
    pub fn mount(&mut self, element: impl IntoNode) -> NodeId {
        self.ui
            .mount(self.root(), element)
            .expect("the content root is live and holds children")
    }

    /// Runs a frame.
    pub fn frame(&mut self) {
        self.ui.frame();
    }

    /// Sets the window's drawing area, in logical pixels, at a scale
    /// factor of one.
    pub fn resize(&mut self, size: Size) {
        self.ui.set_viewport(self.window, size, 1.0);
    }

    /// Where the last frame put `id`'s border box.
    ///
    /// # Panics
    ///
    /// If `id` was removed.
    #[must_use]
    pub fn rect(&self, id: NodeId) -> Rect {
        self.ui.rect(id).expect("the node is live")
    }

    /// What the window paints, as the last frame left it, with no movie
    /// painted in movie nodes.
    #[must_use]
    pub fn paint(&self) -> DisplayList {
        let mut list = DisplayList::new();
        self.ui.paint(self.window, &mut list, |_, _| {});
        list
    }

    /// The window's trees, one node a line, indented by depth: its content
    /// under `window`, then its overlay under `overlay`.
    #[must_use]
    pub fn outline(&self) -> String {
        let mut out = String::new();
        let roots = [
            ("window", self.root()),
            ("overlay", self.ui.overlay(self.window)),
        ];
        for (name, root) in roots {
            out.push_str(name);
            out.push('\n');
            for child in self.ui.children(root) {
                self.write_node(&mut out, child, 1);
            }
        }
        out
    }

    fn write_node(&self, out: &mut String, id: NodeId, depth: usize) {
        let indent = depth * 2;
        let _ = match self.ui.kind(id) {
            Some(NodeKind::View) => {
                writeln!(out, "{:indent$}view", "")
            }
            Some(NodeKind::Text) => {
                let text = self.ui.text(id).unwrap_or_default();
                writeln!(out, "{:indent$}text {text:?}", "")
            }
            Some(NodeKind::Custom) => {
                let name =
                    self.ui.widget_name(id).unwrap_or_default();
                writeln!(out, "{:indent$}custom {name}", "")
            }
            Some(NodeKind::Movie) => {
                writeln!(out, "{:indent$}movie", "")
            }
            None => return,
        };
        for child in self.ui.children(id) {
            self.write_node(out, child, depth + 1);
        }
    }
}

impl Default for Harness {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Widget, custom, view};

    struct Track;
    impl Widget for Track {}

    #[test]
    fn outlines_show_both_roots_and_every_kind() {
        let mut harness = Harness::new();
        let menu =
            harness.mount(view().child("Open").child(custom(Track)));
        let overlay = harness.ui().overlay(harness.window());
        harness.ui_mut().append(overlay, menu).unwrap();
        harness.frame();
        assert_eq!(
            harness.outline(),
            "window\noverlay\n  view\n    text \"Open\"\n    custom Track\n"
        );
    }
}
