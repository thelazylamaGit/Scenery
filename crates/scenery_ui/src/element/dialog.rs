//! The box that keeps the rest of its window out of reach.

use scenery_ui_style::Tag;

use super::{
    Child, Element, ElementKind, IntoNode, NodeProps, ParentBuilder,
};
use crate::bindable::IntoBindable;
use crate::event::EventCx;
use crate::popup::{ClosedBy, Kind};

/// A box that asks something of a person before they go on: HTML's
/// `<dialog>`, opened as a modal one.
///
/// Like a [popover](crate::Div::popover) it is there only while it is
/// [`open`](Dialog::open), over everything in its window. While it is,
/// nothing else in the window takes the pointer, has focus or is told to
/// assistive technology; Tab goes round in it, and Escape closes it. It
/// gives focus back when it closes. `:open`, `:modal` and `::backdrop`
/// style it. For a panel that leaves the rest in reach, use a
/// [`Popover::Manual`](crate::Popover::Manual).
///
/// ```
/// use scenery_ui::{
///     IntoNode, NodeBuilder, NodeRef, ParentBuilder, RwSignal, bind,
///     dialog, div,
/// };
///
/// fn confirm(asking: RwSignal<bool>) -> impl IntoNode {
///     let title = NodeRef::new();
///     dialog()
///         .open(bind(asking))
///         .aria_labelled_by(title)
///         .child(div().node_ref(title).child("Delete the clip?"))
///         .child(
///             div()
///                 .focusable(true)
///                 .on_click(move |_| asking.set(false))
///                 .child("Cancel"),
///         )
/// }
/// ```
pub fn dialog() -> Dialog {
    let mut props = NodeProps {
        tag: Some(Tag::Dialog),
        ..NodeProps::default()
    };
    props.set_popup(Kind::Dialog(ClosedBy::default()));
    Dialog {
        props,
        children: Vec::new(),
    }
}

/// A box that opens over everything in its window and keeps the rest out
/// of reach until it closes; made with [`dialog`].
#[derive(Debug)]
#[must_use]
pub struct Dialog {
    props: NodeProps,
    children: Vec<Child>,
}

holds_props!(Dialog);

impl Dialog {
    /// This dialog, open or not: a `bool` to start with, a closure that
    /// returns one, called again when a signal it read changes, or a
    /// binding, which is also set when a person closes it:
    /// `open(bind(asking))`. See [`IntoBindable`].
    pub fn open<M>(
        mut self,
        open: impl IntoBindable<bool, M>,
    ) -> Self {
        self.props.set_open(open.into_bindable().0);
        self
    }

    /// Calls `f` when this dialog has opened or closed, by whatever did
    /// it, with whether it is open now.
    pub fn on_toggle(
        mut self,
        f: impl FnMut(&mut EventCx<'_>, bool) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_toggle(f));
        self
    }

    /// Calls `f` when a person asks for this dialog to close, with Escape
    /// or a press outside it. It stays open if `f`
    /// [prevents](EventCx::prevent_default) that.
    pub fn on_cancel(
        mut self,
        f: impl FnMut(&mut EventCx<'_>) + 'static,
    ) -> Self {
        self.props.add_handler(|h| h.on_cancel(f));
        self
    }

    /// This dialog, closed by a person with `closed_by`:
    /// [`ClosedBy::CloseRequest`] if it doesn't say.
    pub fn closed_by(mut self, closed_by: ClosedBy) -> Self {
        self.props.set_popup(Kind::Dialog(closed_by));
        self
    }
}

impl ParentBuilder for Dialog {
    fn children_mut(&mut self) -> &mut Vec<Child> {
        &mut self.children
    }
}

impl IntoNode for Dialog {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Div,
            props: self.props,
            children: self.children,
        }
    }
}
