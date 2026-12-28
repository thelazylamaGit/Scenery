//! What stays while the movie plays: the ruler, the lane with its bands,
//! and the navigator. It is drawn again only as the view changes.

use kurbo::{Point, Rect, Size};
use peniko::Color;
use scenery_render::{DisplayList, RoundedBox};
use scenery_ui::style::var;
use scenery_ui::{PaintCx, RwSignal, Widget};

use super::viewport::Viewport;
use super::{
    LANE_RADIUS, RULER, fill, lane, navigator, ruler, thumb,
};

/// How tall ticks are, with a label and without.
const MAJOR_TICK: f64 = 11.0;
const MINOR_TICK: f64 = 5.0;

/// How far a label is from its tick, and from the ruler's bottom.
const LABEL_GAP: f64 = 4.0;
const LABEL_RAISE: f64 = 6.0;

/// How strongly each part shows the text's colour.
const MINOR_ALPHA: f32 = 0.4;
const MAJOR_ALPHA: f32 = 0.8;
const BAND_ALPHA: f32 = 0.06;
const NAVIGATOR_ALPHA: f32 = 0.15;
const THUMB_ALPHA: f32 = 0.55;

/// Draws the marks for the stretch of time in view.
pub(super) struct Marks {
    view: RwSignal<Viewport>,
    /// What it last drew, or is about to.
    drawn: Viewport,
}

impl Marks {
    pub(super) fn new(view: RwSignal<Viewport>) -> Self {
        Self {
            view,
            drawn: view.get_untracked(),
        }
    }

    /// Follows the view. Returns what of `size` is to be drawn again.
    pub(super) fn redraw(&mut self, size: Size) -> Option<Rect> {
        let view = self.view.get_untracked();
        let was = std::mem::replace(&mut self.drawn, view);
        (was != view).then(|| size.to_rect())
    }

    fn ruler(&self, cx: &mut PaintCx<'_>, list: &mut DisplayList) {
        let (view, width) = (self.drawn, cx.size().width);
        let color = cx.color();
        // A pixel of the display's, and on one, to be sharp.
        let scale = cx.scale_factor();
        let hairline = scale.recip();
        for tick in ruler::ticks(view, width) {
            let x = view.fraction_of(tick.time) * width;
            let x = (x * scale).round() / scale;
            // The last is inside the edge too.
            let x = x.min(width - hairline).max(0.0);
            let (height, alpha) = if tick.is_major {
                (MAJOR_TICK, MAJOR_ALPHA)
            } else {
                (MINOR_TICK, MINOR_ALPHA)
            };
            let line =
                Rect::new(x, RULER - height, x + hairline, RULER);
            fill(
                list,
                RoundedBox::sharp(line),
                color.multiply_alpha(alpha),
            );
            if !tick.is_major {
                continue;
            }
            let text = cx.layout_text(&ruler::label(tick.time));
            let x = x + LABEL_GAP;
            // Else it would hang over the end.
            if x + text.size().width <= width {
                let y = RULER - LABEL_RAISE - text.size().height;
                cx.paint_text(list, &text, Point::new(x, y));
            }
        }
    }

    /// Shades every other step between the ruler's labels, so that the lane
    /// shows how far it is zoomed in.
    fn bands(
        &self,
        list: &mut DisplayList,
        lane: Rect,
        color: Color,
    ) {
        let (view, width) = (self.drawn, lane.width());
        let (step, _) = ruler::step(view.length(), width);
        let at = |index: u64| {
            let x = view.fraction_of(index as f64 * step) * width;
            x.clamp(0.0, width)
        };
        let first = (view.start() / step) as u64 / 2;
        let odd = (first..).map(|pair| 2 * pair + 1);
        let color = color.multiply_alpha(BAND_ALPHA);
        for index in odd {
            let (x0, x1) = (at(index), at(index + 1));
            if x0 >= width {
                break;
            }
            // At either end, inside the lane's corners.
            let round =
                |is_end| if is_end { LANE_RADIUS } else { 0.0 };
            let (left, right) =
                (round(x0 <= 0.0), round(x1 >= width));
            let band = RoundedBox::new(
                Rect { x0, x1, ..lane },
                (left, right, right, left),
            );
            fill(list, band, color);
        }
    }

    /// The whole movie as a bar, with what is in view as a thumb.
    fn navigator(
        &self,
        list: &mut DisplayList,
        bar: Rect,
        color: Color,
    ) {
        let radius = bar.height() / 2.0;
        fill(
            list,
            RoundedBox::new(bar, radius),
            color.multiply_alpha(NAVIGATOR_ALPHA),
        );
        fill(
            list,
            RoundedBox::new(thumb(self.drawn, bar), radius),
            color.multiply_alpha(THUMB_ALPHA),
        );
    }
}

impl Widget for Marks {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let size = cx.size();
        self.ruler(cx, list);
        let lane = lane(size);
        let color = cx.color();
        if let Some(muted) = cx.color_var(var("muted")) {
            fill(list, RoundedBox::new(lane, LANE_RADIUS), muted);
        }
        self.bands(list, lane, color);
        if self.drawn.is_zoomed() {
            self.navigator(list, navigator(size), color);
        }
    }
}
