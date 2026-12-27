//! Nodes that draw themselves: widgets, canvases and surfaces.

use std::fmt;

use scenery_render::DisplayList;

use super::{Element, ElementKind, IntoNode, NodeProps};
use crate::widget::{PaintCx, Widget};

/// A node that is `widget`.
pub fn custom(widget: impl Widget) -> Custom {
    Custom {
        widget: Box::new(widget),
        props: NodeProps::default(),
    }
}

/// A node that is a [`Widget`]; made with [`custom`].
#[must_use]
pub struct Custom {
    widget: Box<dyn Widget>,
    props: NodeProps,
}

holds_props!(Custom);

impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Custom")
            .field("widget", &self.widget.name())
            .finish_non_exhaustive()
    }
}

impl IntoNode for Custom {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Custom(self.widget),
            props: self.props,
            children: Vec::new(),
        }
    }
}

/// A node that draws with `paint`: charts, curves, anything boxes and
/// text can't express. What it draws is kept until its size changes or
/// it is [marked](crate::Ui::mark_dirty) to be painted again. Size it
/// with its style; it measures nothing.
///
/// `paint` is as [`Widget::paint`], which a widget of its own adds
/// measuring, input and fields to reach later.
///
/// ```
/// use kurbo::{Affine, Circle};
/// use peniko::Color;
/// use scenery_render::{Paint, Sink};
/// use scenery_ui::canvas;
/// use scenery_ui::style::Tailwind;
///
/// let dot = canvas(|cx, list| {
///     let size = cx.size();
///     list.circle(
///         Affine::IDENTITY,
///         Circle::new(size.to_rect().center(), size.width / 2.0),
///         Paint {
///             fill: Some(Color::WHITE.into()),
///             stroke: None,
///         },
///     );
/// })
/// .size(4);
/// ```
pub fn canvas(
    paint: impl FnMut(&mut PaintCx<'_>, &mut DisplayList) + 'static,
) -> Custom {
    custom(Canvas(paint))
}

struct Canvas<F>(F);

impl<F> Widget for Canvas<F>
where
    F: FnMut(&mut PaintCx<'_>, &mut DisplayList) + 'static,
{
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        (self.0)(cx, list);
    }
}

/// A box something outside the tree paints straight into the window, each
/// time the window is painted: a movie, a game's view. Unlike a
/// [`canvas`]'s, what it draws isn't kept and copied. Size it with its
/// style; it measures nothing. [`Ui::paint`](crate::Ui::paint) hands the
/// host its place.
pub fn surface() -> Surface {
    Surface::default()
}

/// A box the host paints into; made with [`surface`].
#[derive(Debug, Default)]
#[must_use]
pub struct Surface {
    props: NodeProps,
}

holds_props!(Surface);

impl IntoNode for Surface {
    fn into_element(self) -> Element {
        Element {
            kind: ElementKind::Surface,
            props: self.props,
            children: Vec::new(),
        }
    }
}
