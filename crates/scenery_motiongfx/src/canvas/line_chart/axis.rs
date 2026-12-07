//! Guide configuration shared by a chart's inherited scales and dimensions.
use crate::canvas::{
    Axis, Color, Group, Handle, Model2d, Object, Rect, Side, Text,
    TextStyle, TickLook, scale::PlotScale,
};
use std::time::Duration;
/// Axis configuration inherited from a chart's scale and dimensions.
#[derive(Clone, Debug)]
pub struct ChartAxis<S: PlotScale> {
    side: Side,
    spacing: f64,
    gap: f64,
    tick_size: f64,
    format: Option<S::Format>,
    fade: Duration,
}
impl<S: PlotScale> ChartAxis<S> {
    pub(super) fn new(side: Side) -> Self {
        Self {
            side,
            spacing: 100.0,
            gap: 8.0,
            tick_size: 0.0,
            format: None,
            fade: Duration::from_millis(220),
        }
    }
    pub(super) fn rescale<T: PlotScale>(self) -> ChartAxis<T> {
        ChartAxis {
            side: self.side,
            spacing: self.spacing,
            gap: self.gap,
            tick_size: self.tick_size,
            format: None,
            fade: self.fade,
        }
    }
    pub(super) fn validate_side(&self, horizontal: bool) {
        assert!(
            horizontal
                == matches!(self.side, Side::Bottom | Side::Top),
            "axis side must match its coordinate direction"
        );
    }
    /// The plot edge on which this guide appears.
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }
    /// Preferred major-tick distance in canvas units, not a fixed data interval.
    ///
    /// # Panics
    /// If spacing is not finite and positive.
    #[track_caller]
    pub fn spacing(mut self, spacing: f64) -> Self {
        assert!(
            spacing.is_finite() && spacing > 0.0,
            "tick spacing must be finite and positive"
        );
        self.spacing = spacing;
        self
    }
    /// Space between the end of tick marks and the label block.
    ///
    /// # Panics
    /// If the gap is negative or nonfinite.
    #[track_caller]
    pub fn label_gap(mut self, gap: f64) -> Self {
        assert!(
            gap.is_finite() && gap >= 0.0,
            "label gap must be finite and nonnegative"
        );
        self.gap = gap;
        self
    }
    /// Outward tick-mark length; zero by default.
    ///
    /// # Panics
    /// If size is negative or nonfinite.
    #[track_caller]
    pub fn tick_size(mut self, size: f64) -> Self {
        assert!(
            size.is_finite() && size >= 0.0,
            "tick size must be finite and nonnegative"
        );
        self.tick_size = size;
        self
    }
    /// Override the scale's adaptive label format.
    pub fn format(mut self, format: S::Format) -> Self {
        self.format = Some(format);
        self
    }
    /// Tick entry/exit fade half-duration, using planned timeline presence.
    pub fn fade(mut self, duration: Duration) -> Self {
        self.fade = duration;
        self
    }
}

pub(super) struct AxisContext<'a, M: Model2d> {
    pub(super) root: Handle<Group>,
    pub(super) bounds: Rect,
    pub(super) labels: &'a TextStyle<M>,
    pub(super) grid: Color,
}
impl<S: PlotScale> ChartAxis<S> {
    pub(super) fn insert<M: Model2d>(
        self,
        scene: &mut crate::Scene<M>,
        initial: S,
        source: impl crate::Source<crate::World<M>, Value = S>,
        context: &AxisContext<'_, M>,
    ) {
        let horizontal =
            matches!(self.side, Side::Bottom | Side::Top);
        let b = context.bounds;
        let length = if horizontal { b.width() } else { b.height() };
        let across = if horizontal {
            (b.y0, b.y1)
        } else {
            (b.x0, b.x1)
        };
        let label: Object<Text, M> =
            Text::new("").style(context.labels);
        let label_color = label.state().kind.fill;
        let grid = context.grid;
        let format = self.format;
        let axis = Axis::new(initial, self.side)
            .ticks((length / self.spacing).max(2.0))
            .across(across)
            .padding(self.gap)
            .tick_size(self.tick_size)
            .follow(source)
            .label_style(context.labels)
            .fade(self.fade)
            .grid_clip(b)
            .format_with(move |scale, ticks| {
                format
                    .clone()
                    .unwrap_or_else(|| scale.axis_format(ticks))
            })
            .look(move |tick| {
                TickLook::new()
                    .grid(grid)
                    .label(label_color)
                    .opacity(tick.presence)
            });
        scene.add_to(context.root, axis);
    }
}
