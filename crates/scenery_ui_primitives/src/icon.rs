//! One shape in one colour.

use std::fmt;

use kurbo::{Affine, BezPath, Cap, Join, Rect, Stroke, Vec2};
use std::sync::Arc;

use scenery_render::{DisplayList, Paint, Sink, StrokePaint};
use scenery_ui::{
    AsNode, Element, IntoNode, NodeBuilder, NodeProps, PaintCx,
    Widget, custom, div,
};

mod css {
    scenery_ui::include_css!("icon.css");
}

/// A shape in the colour of the text, from the outline of an SVG's `path`.
///
/// It can be a constant, for each use to have a copy of:
///
/// ```
/// use scenery_ui::{NodeBuilder, ParentBuilder};
/// use scenery_ui_primitives::{Button, Icon};
///
/// const PLAY: Icon = Icon::new("M8 5v14l11-7z");
/// const CLOSE: Icon = Icon::new("M6 6l12 12M18 6L6 18").stroke(2.0);
///
/// let play = Button::new().aria_label("Play").child(PLAY);
/// let close = Button::new().aria_label("Close").child(CLOSE);
/// # let _ = (play, close);
/// ```
///
/// It is as large as the letters beside it, `1em`, unless a class says
/// otherwise, and is in the middle of its box if that is of another shape.
/// Assistive technology isn't told of it unless it has an
/// [`aria_label`](NodeBuilder::aria_label).
#[must_use]
pub struct Icon {
    path: &'static str,
    /// Where it starts and how large it is.
    view_box: [f64; 4],
    /// How thick its lines are, if it isn't filled.
    stroke: Option<f64>,
    /// Its node, once something of it is set: a constant can't have one.
    props: Option<NodeProps>,
}

impl Icon {
    /// The shape that `path`, an SVG `path`'s `d`, draws on a square of 24
    /// by 24, filled.
    pub const fn new(path: &'static str) -> Self {
        Self {
            path,
            view_box: [0.0, 0.0, 24.0, 24.0],
            stroke: None,
            props: None,
        }
    }

    /// This icon, drawn as lines `width` thick, on the scale of its
    /// [`view_box`](Self::view_box), with round ends and corners.
    pub const fn stroke(mut self, width: f64) -> Self {
        self.stroke = Some(width);
        self
    }

    /// This icon, whose path is on a box from `x` and `y` that is `width`
    /// by `height`: an SVG's `viewBox`.
    pub const fn view_box(
        mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Self {
        self.view_box = [x, y, width, height];
        self
    }
}

/// What every icon's node has.
fn default_props() -> NodeProps {
    std::mem::take(div().class(css::icon).props_mut())
}

impl fmt::Debug for Icon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Icon")
            .field("path", &self.path)
            .field("view_box", &self.view_box)
            .field("stroke", &self.stroke)
            .finish_non_exhaustive()
    }
}

impl AsNode for Icon {
    type Props = NodeProps;

    fn props_mut(&mut self) -> &mut NodeProps {
        self.props.get_or_insert_with(default_props)
    }
}

impl IntoNode for Icon {
    /// # Panics
    ///
    /// If its path isn't one.
    fn into_element(self) -> Element {
        let path = match BezPath::from_svg(self.path) {
            Ok(path) => path,
            Err(error) => panic!(
                "an icon's path isn't an SVG path: {error}: {:?}",
                self.path
            ),
        };
        let [x, y, width, height] = self.view_box;
        let mut node = custom(Drawing {
            path: Arc::new(path),
            view_box: Rect::new(x, y, x + width, y + height),
            stroke: self.stroke.map(|width| {
                Stroke::new(width)
                    .with_caps(Cap::Round)
                    .with_join(Join::Round)
            }),
        });
        *node.props_mut() = self.props.unwrap_or_else(default_props);
        node.into_element()
    }
}

/// What draws an [`Icon`].
struct Drawing {
    path: Arc<BezPath>,
    view_box: Rect,
    stroke: Option<Stroke>,
}

impl Widget for Drawing {
    fn name(&self) -> &'static str {
        "Icon"
    }

    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let (size, from) = (cx.size(), self.view_box);
        let scale = (size.width / from.width())
            .min(size.height / from.height());
        let middle = size.to_vec2() / 2.0;
        let place = Affine::translate(middle)
            * Affine::scale(scale)
            * Affine::translate(Vec2::ZERO - from.center().to_vec2());
        let color = cx.color();
        let paint = match &self.stroke {
            None => Paint {
                fill: Some(color.into()),
                stroke: None,
            },
            Some(style) => Paint {
                fill: None,
                stroke: Some(StrokePaint { style, color }),
            },
        };
        list.path(place, &self.path, paint);
    }
}
