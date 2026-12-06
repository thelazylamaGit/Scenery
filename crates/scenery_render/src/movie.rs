//! What a player shows: a picture that changes over time, and how its
//! canvas fits the pixels it is drawn into.
use crate::Sink;
use kurbo::{Affine, Size};
use peniko::Color;
use std::time::Duration;

/// How a canvas maps onto the pixels it is drawn into: the canvas (the
/// scene's coordinate space, centred on the origin) is scaled to fit the
/// viewport, then by the scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The drawing area, in logical pixels.
    pub viewport: Size,
    /// The part of the canvas to fit into it.
    pub canvas: Size,
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
}

impl View {
    /// From canvas coordinates (y up) to the target's pixels (y down), for
    /// a canvas seen through `camera`.
    #[inline]
    #[must_use]
    pub fn screen_transform(&self, camera: Affine) -> Affine {
        let fit = (self.viewport.width / self.canvas.width)
            .min(self.viewport.height / self.canvas.height);
        Affine::scale(self.scale_factor)
            * Affine::translate((
                self.viewport.width / 2.0,
                self.viewport.height / 2.0,
            ))
            * Affine::scale(fit)
            * camera
    }
}

/// A picture that changes over time, which a player can show at any
/// moment, in any order: seeking backwards shows the same picture as
/// playing to that time.
///
/// # Examples
///
/// ```
/// use kurbo::{Affine, Circle, Size};
/// use peniko::Color;
/// use scenery_render::{DisplayList, Movie, Paint, Sink, View};
/// use std::time::Duration;
///
/// /// A dot moving right for one second.
/// struct Dot;
///
/// impl Movie for Dot {
///     fn duration(&self) -> Duration {
///         Duration::from_secs(1)
///     }
///     fn background(&self) -> Color {
///         Color::BLACK
///     }
///     fn paint(&mut self, time: Duration, view: View, sink: &mut impl Sink) {
///         let x = 100.0 * time.as_secs_f64();
///         let place = view.screen_transform(Affine::translate((x, 0.0)));
///         let fill = Paint { fill: Some(Color::WHITE.into()), stroke: None };
///         sink.circle(place, Circle::new((0.0, 0.0), 10.0), fill);
///     }
/// }
///
/// let size = Size::new(400.0, 300.0);
/// let view = View { viewport: size, canvas: size, scale_factor: 1.0 };
/// let mut list = DisplayList::new();
/// Dot.paint(Duration::from_millis(500), view, &mut list);
/// assert_eq!(list.len(), 1);
/// ```
pub trait Movie {
    /// How long it runs.
    fn duration(&self) -> Duration;
    /// The colour behind everything it paints.
    fn background(&self) -> Color;
    /// Sends the picture at `time`, seen through `view`, to `sink`, after
    /// whatever `sink` already holds.
    fn paint(
        &mut self,
        time: Duration,
        view: View,
        sink: &mut impl Sink,
    );
}
