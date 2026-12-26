//! Nodes whose behaviour is their own code.

use std::any::Any;

use kurbo::{Point, Rect, Size};
use peniko::Color;
use scenery_render::DisplayList;
use scenery_text::FontSystem;
use ui_events::keyboard::KeyboardEvent;
use ui_events::pointer::PointerEvent;

use crate::access::{AccessCx, AccessEvent};
use crate::event::{DragEvent, EventCx, FocusEvent, TextEvent};

/// A node that draws and behaves by its own code, for what boxes and text
/// can't express (a timeline's track, a curve editor). Made with
/// [`custom`](crate::custom); reached again with
/// [`Ui::widget`](crate::Ui::widget).
///
/// Every method is optional: a widget implements only what it needs.
///
/// Events reach its own methods before the handlers added to its node.
/// Those methods change its own fields directly, ask for a new recording
/// with [`EventCx::request_paint`], and [defer](EventCx::defer) changes
/// to other nodes.
pub trait Widget: Any {
    /// A short name for the widget in outlines and, later, the inspector:
    /// by default its type's name without the path.
    fn name(&self) -> &'static str {
        let path = std::any::type_name::<Self>();
        let base = path.split('<').next().unwrap_or(path);
        base.rsplit("::").next().unwrap_or(base)
    }

    /// The size of its content (inside its padding and border) for the
    /// space `available`. Asked only when its style leaves a size to
    /// layout; the answer for each question is kept until the widget is
    /// marked for layout again. By default it has no content of its own.
    fn measure(
        &mut self,
        cx: &mut MeasureCx<'_>,
        available: Available,
    ) -> Size {
        let _ = (cx, available);
        Size::ZERO
    }

    /// Records what it draws into `list`, in its own space: the origin
    /// at its border box's top-left, in logical pixels. Called when it is
    /// first shown, when its size changes, and when it asks to be painted
    /// again; the recording is kept and replayed in between. Its box's
    /// background and border are painted before it.
    ///
    /// Keep to the box: when the recording changes only the box is drawn
    /// again, and while the box is out of view none of it is.
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let _ = (cx, list);
    }

    /// Whether the pointer at `point`, inside its border box of `size`,
    /// is over the widget, in its own space: anywhere, by default. Where
    /// it isn't, the pointer finds what is behind.
    fn hit(&self, point: Point, size: Size) -> bool {
        let _ = (point, size);
        true
    }

    /// Handles a pointer over the widget, or that it
    /// [captured](EventCx::capture_pointer): presses, moves, the wheel
    /// and gestures. [`EventCx::point`] says where, for finding which of
    /// its items that is.
    fn pointer(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &PointerEvent,
    ) {
        let _ = (cx, event);
    }

    /// Handles a key pressed or released while its node has focus.
    fn key(&mut self, cx: &mut EventCx<'_>, event: &KeyboardEvent) {
        let _ = (cx, event);
    }

    /// Handles text entered while its node has focus.
    fn text(&mut self, cx: &mut EventCx<'_>, event: &TextEvent) {
        let _ = (cx, event);
    }

    /// Handles something dragged over the widget.
    fn drag(&mut self, cx: &mut EventCx<'_>, event: &DragEvent) {
        let _ = (cx, event);
    }

    /// Handles its node gaining or losing focus.
    fn focus(&mut self, cx: &mut EventCx<'_>, event: &FocusEvent) {
        let _ = (cx, event);
    }

    /// Describes the widget to assistive technology: what it is, its
    /// value, what can be done with it, and
    /// [things in it](AccessCx::item) that aren't nodes of their own.
    /// Called, while something listens, when it is painted again or its
    /// node changes. By default it is only what its node says.
    ///
    /// Round a value that keeps changing, as each change may be read
    /// out.
    fn accessibility(&self, cx: &mut AccessCx<'_>) {
        let _ = cx;
    }

    /// Does what assistive technology asks: one of the actions
    /// [`accessibility`](Self::accessibility) said it has. Clicks and
    /// focus asked of a node that has them go through those instead.
    fn access(&mut self, cx: &mut EventCx<'_>, event: &AccessEvent) {
        let _ = (cx, event);
    }

    /// Where its text caret is, in its own space, if it is editing text:
    /// input methods open their window beside it.
    fn caret(&self) -> Option<Rect> {
        None
    }
}

/// The space a widget is measured in, along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    /// This many logical pixels.
    Definite(f64),
    /// As little as its content can take: the min-content size.
    MinContent,
    /// As much as its content would like: the max-content size.
    MaxContent,
}

/// The space a widget is measured in. A size layout has already fixed
/// arrives as [`Space::Definite`], and the widget's answer on that axis
/// is replaced by it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Available {
    /// Across.
    pub width: Space,
    /// Down.
    pub height: Space,
}

/// What a widget may use while it is measured.
pub struct MeasureCx<'a> {
    pub(crate) fonts: &'a mut FontSystem,
}

impl MeasureCx<'_> {
    /// The fonts, to lay out text the widget measures.
    pub fn fonts(&mut self) -> &mut FontSystem {
        self.fonts
    }
}

impl std::fmt::Debug for MeasureCx<'_> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("MeasureCx").finish_non_exhaustive()
    }
}

/// What a widget may use while it paints.
pub struct PaintCx<'a> {
    pub(crate) size: Size,
    pub(crate) fonts: &'a mut FontSystem,
    pub(crate) color: Color,
    /// Whether it was asked for that.
    pub(crate) draws_color: bool,
}

impl PaintCx<'_> {
    /// The colour of text in it: CSS's `currentcolor`. A widget that asks
    /// for it is painted again when it changes.
    #[must_use]
    pub fn color(&mut self) -> Color {
        self.draws_color = true;
        self.color
    }

    /// The size of its border box, as layout left it.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// The fonts, to lay out text the widget paints.
    pub fn fonts(&mut self) -> &mut FontSystem {
        self.fonts
    }
}

impl std::fmt::Debug for PaintCx<'_> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("PaintCx")
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Track;
    impl Widget for Track {}

    struct Wrapper<T>(T);
    impl<T: 'static> Widget for Wrapper<T> {}

    #[test]
    fn names_drop_paths_and_parameters() {
        assert_eq!(Track.name(), "Track");
        assert_eq!(Wrapper(Track).name(), "Wrapper");
    }
}
