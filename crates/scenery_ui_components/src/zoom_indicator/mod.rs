//! How far the window is zoomed, shown for a while as that changes.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::style::{Styled, px};
use scenery_ui::{
    AsNode, Base, Div, Element, Flags, IntoNode, NodeBuilder, NodeId,
    ParentBuilder, Popover, Role, RwSignal, TimeoutId, Ui, div, text,
};

use scenery_ui_primitives::Button;

mod css {
    scenery_ui::include_css!("zoom_indicator.css");
}

/// How long it shows after the last change.
const SHOWN_FOR: Duration = Duration::from_secs(2);

/// How large its letters are, however far the window is zoomed.
const FONT_SIZE: f64 = 13.0;

/// How far the window is zoomed, in the corner for a while each time that
/// changes. A click on it puts the zoom back, so it isn't there at 100%.
///
/// Put one anywhere in a window, and [`Ui::set_zoom`], by a person or the
/// program, opens it. It goes after two seconds, or once the pointer has
/// left it. It isn't zoomed itself, so it can be read and pressed at any
/// zoom:
///
/// ```
/// use scenery_ui::{ParentBuilder, div};
/// use scenery_ui_components::ZoomIndicator;
///
/// let app = div().child("All else").child(ZoomIndicator::new());
/// # let _ = app;
/// ```
///
/// Its sizes are in `em`, which is how it keeps its own, so give those of
/// another look in it too.
#[derive(Debug)]
#[must_use]
pub struct ZoomIndicator(Div);

impl ZoomIndicator {
    /// One that shows when the window it is in is next zoomed.
    pub fn new() -> Self {
        let zoom = RwSignal::new(1.0);
        let closing = Rc::new(Cell::new(None));
        let reset = Button::new()
            .class(css::reset)
            .aria_label(move || {
                format!("Zoomed to {}%, reset", percent(zoom.get()))
            })
            .on_click(|cx| {
                let window = cx.window();
                cx.defer(move |ui| ui.set_zoom(window, 1.0));
            })
            .child(text(move || format!("{}%", percent(zoom.get()))));
        Self(
            div()
                .popover(Popover::Manual)
                .role(Role::Status)
                .class(css::zoom_indicator)
                .class_if(
                    move || percent(zoom.get()) == 100.0,
                    css::unzoomed,
                )
                .font_size(move || px(FONT_SIZE / zoom.get()))
                .on_zoom(move |cx, to| {
                    zoom.set(to);
                    let (id, closing) = (cx.node(), closing.clone());
                    cx.defer(move |ui| {
                        if percent(to) == 100.0 {
                            ui.hide_popover(id);
                        } else {
                            ui.show_popover(id);
                            close_later(ui, id, closing);
                        }
                    });
                })
                .child(reset),
        )
    }
}

fn percent(zoom: f64) -> f64 {
    (zoom * 100.0).round()
}

impl Default for ZoomIndicator {
    fn default() -> Self {
        Self::new()
    }
}

/// Closes `id` after a while, or as long again after that if the pointer is
/// on it then. `closing` is what was to close it before, which no longer
/// does.
fn close_later(
    ui: &mut Ui,
    id: NodeId,
    closing: Rc<Cell<Option<TimeoutId>>>,
) {
    if let Some(before) = closing.take() {
        ui.clear_timeout(before);
    }
    let next = closing.clone();
    let timeout = ui.set_timeout(SHOWN_FOR, move |ui| {
        if ui.flags(id).is_some_and(|f| f.contains(Flags::HOVER)) {
            close_later(ui, id, next);
        } else {
            ui.hide_popover(id);
        }
    });
    closing.set(Some(timeout));
}

impl AsNode for ZoomIndicator {
    type Node = Base;

    fn node_mut(&mut self) -> &mut Base {
        self.0.node_mut()
    }
}

impl IntoNode for ZoomIndicator {
    fn into_element(self) -> Element {
        self.0.into_element()
    }
}
