//! One axis of a line chart: its scale, range, ticks, labels and grid.
use crate::Input;
use crate::canvas::chart_view::validate_range;
use crate::canvas::{
    Axis, Color, Group, Handle, Model2d, Object, PlotEdge, Rect,
    Side, Text, TextStyle, TickLook, Ticks, animated_chart::Kept,
    scale::PlotScale,
};
use scenery_chart::{Linear, Log, Pow};
use std::{ops::Range, time::Duration};

/// One axis of a [`LineChart`](super::LineChart): its scale, the range of
/// data it shows, and how its ticks, labels and grid look.
///
/// Its range is either set with [`domain`](Self::domain) or automatic:
/// the extent of the data, widened to [`include`](Self::include) values,
/// with [`padding`](Self::padding) beyond the data, and ending on ticks if
/// [`end_on_ticks`](Self::end_on_ticks). The x axis's automatic range
/// covers all the data; so does the y axis's, unless the chart fits y to
/// the data in view with [`fit_y`](super::LineChart::fit_y).
///
/// Styling set on the chart, its [`grid`](super::LineChart::grid) and
/// [`labels`](super::LineChart::labels), applies to both axes unless an
/// axis sets its own.
///
/// # Examples
///
/// ```
/// use scenery_motiongfx::canvas::{ChartAxis, LineChart, Point, Ticks, prelude::*};
/// let data = [(0.0, 2.0), (10.0, 5.0)].map(Point::from);
/// let chart = LineChart::<_, _>::new(data)
///     .grid(Color::from_rgb8(40, 44, 56))
///     .x(ChartAxis::linear().ticks(Ticks::spacing(120.0)).grid(None))
///     .y(ChartAxis::linear().include(0.0).padding(0.1).end_on_ticks());
/// ```
#[derive(Clone, Debug)]
#[must_use]
pub struct ChartAxis<S: PlotScale, M: Model2d = scenery_2d::World> {
    pub(super) scale: S,
    side: Option<Side>,
    ticks: Ticks<S>,
    gap: f64,
    tick_size: f64,
    format: Option<S::Format>,
    fade: Duration,
    pub(super) domain: Option<Input<M, Range<f64>>>,
    /// The lowest and highest values the automatic range includes.
    include: Option<(f64, f64)>,
    pub(super) padding: f64,
    pub(super) end_on_ticks: bool,
    /// `None` to use the chart's grid; `Some(None)` for none.
    grid: Option<Option<Color>>,
    /// `None` to use the chart's plot edge.
    plot_edge: Option<PlotEdge>,
    labels: Option<TextStyle<M>>,
}

impl<M: Model2d> ChartAxis<Linear, M> {
    /// An axis on a linear scale.
    pub fn linear() -> Self {
        Self::new(crate::canvas::scale::linear())
    }
}

impl<M: Model2d> ChartAxis<Log, M> {
    /// An axis on a base-ten logarithmic scale.
    pub fn log() -> Self {
        Self::new(crate::canvas::scale::log())
    }
}

impl<M: Model2d> ChartAxis<Pow, M> {
    /// An axis on a power scale with `exponent`.
    pub fn pow(exponent: f64) -> Self {
        Self::new(crate::canvas::scale::pow(exponent))
    }
}

#[cfg(feature = "time")]
impl<M: Model2d> ChartAxis<scenery_chart::Time, M> {
    /// An axis on a UTC time scale, in Unix milliseconds, with calendar
    /// ticks.
    pub fn time() -> Self {
        Self::new(crate::canvas::scale::time())
    }
}

impl<S: PlotScale, M: Model2d> ChartAxis<S, M> {
    /// An axis on `scale`. The chart sets its domain and positions.
    pub fn new(scale: S) -> Self {
        Self {
            scale,
            side: None,
            ticks: Ticks::spacing(DEFAULT_SPACING),
            gap: 8.0,
            tick_size: 0.0,
            format: None,
            fade: Duration::from_millis(220),
            domain: None,
            include: None,
            padding: 0.0,
            end_on_ticks: false,
            grid: None,
            plot_edge: None,
            labels: None,
        }
    }

    /// The plot edge it's drawn on: the bottom for x and the left for y
    /// unless set.
    pub fn side(mut self, side: Side) -> Self {
        self.side = Some(side);
        self
    }

    /// Show this domain instead of an automatic range: fixed, or bound
    /// to a source.
    ///
    /// # Panics
    ///
    /// If a fixed domain is not finite and increasing.
    #[track_caller]
    pub fn domain(
        mut self,
        domain: impl Into<Input<M, Range<f64>>>,
    ) -> Self {
        let domain = domain.into();
        if let Some(range) = domain.as_fixed() {
            validate_range(range);
        }
        self.domain = Some(domain);
        self
    }

    /// Widen the automatic range to include `value`, such as 0 so a y
    /// axis starts at zero. Each call adds a value.
    ///
    /// # Panics
    ///
    /// If `value` is not finite.
    #[track_caller]
    pub fn include(mut self, value: f64) -> Self {
        assert!(value.is_finite(), "included values must be finite");
        let (low, high) = self.include.unwrap_or((value, value));
        self.include = Some((low.min(value), high.max(value)));
        self
    }

    /// Room beyond the data at each end of the automatic range that the
    /// data sets, not an included value, as a fraction of the range: 0.1
    /// adds a tenth. None by default.
    ///
    /// # Panics
    ///
    /// If `fraction` is negative or not finite.
    #[track_caller]
    pub fn padding(mut self, fraction: f64) -> Self {
        assert!(
            fraction.is_finite() && fraction >= 0.0,
            "axis padding must be finite and nonnegative"
        );
        self.padding = fraction;
        self
    }

    /// Widen the automatic range so both ends land on ticks, labelled
    /// values, as D3's `scale.nice` does. It applies to ranges fitted at
    /// one moment, the first view and a zoom's end, not to a follow's
    /// continuous fit.
    pub fn end_on_ticks(mut self) -> Self {
        self.end_on_ticks = true;
        self
    }

    /// How its ticks are chosen as the view moves: about 100 canvas
    /// units apart, re-chosen, by default. See [`Ticks`].
    pub fn ticks(mut self, ticks: Ticks<S>) -> Self {
        self.ticks = ticks;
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

    /// Half-duration of the fade for ticks added or dropped as their
    /// spacing changes. Ticks moving past the plot's edge follow the
    /// [`plot_edge`](Self::plot_edge) instead.
    pub fn fade(mut self, duration: Duration) -> Self {
        self.fade = duration;
        self
    }

    /// Grid lines at this axis's ticks in `color`, or none with `None`,
    /// instead of the chart's grid.
    pub fn grid(mut self, color: impl Into<Option<Color>>) -> Self {
        self.grid = Some(color.into());
        self
    }

    /// How this axis's ticks leave as they move past the plot's edge,
    /// instead of the chart's [`plot_edge`](super::LineChart::plot_edge).
    ///
    /// # Panics
    ///
    /// If its width is negative or not finite.
    #[track_caller]
    pub fn plot_edge(mut self, edge: PlotEdge) -> Self {
        self.plot_edge = Some(edge.validated());
        self
    }

    /// Tick labels in `style` instead of the chart's label style.
    ///
    /// # Panics
    ///
    /// If the style contains reactive inputs, since tick labels are
    /// planned.
    #[track_caller]
    pub fn labels(mut self, style: &TextStyle<M>) -> Self {
        assert!(
            style.is_fixed(),
            "planned axis labels require a fixed text style"
        );
        self.labels = Some(style.clone());
        self
    }

    /// The side it's drawn on, `default` unless set.
    ///
    /// # Panics
    ///
    /// If the side runs the other way: x on the left or right, or y on
    /// the top or bottom.
    #[track_caller]
    pub(super) fn resolve_side(&mut self, default: Side) {
        let side = *self.side.get_or_insert(default);
        let horizontal = default.horizontal();
        assert!(
            horizontal == side.horizontal(),
            "axis side must match its coordinate direction"
        );
    }

    /// About how many ticks fit along `length` canvas units: at the
    /// ticks' spacing, or the default one for ticks given by step or
    /// value.
    pub(super) fn tick_count(&self, length: f64) -> f64 {
        self.ticks
            .count(length)
            .unwrap_or((length / DEFAULT_SPACING).max(2.0))
    }

    /// Widens a domain so both ends land on this axis's ticks, for an
    /// axis `length` canvas units long: those it's given, or those its
    /// spacing chooses.
    pub(super) fn rounding(
        &self,
        length: f64,
    ) -> impl Fn(Range<f64>) -> Range<f64> + Send + Sync + 'static
    {
        let (scale, count) =
            (self.scale.clone(), self.tick_count(length));
        let given = self.ticks.given();
        move |domain| match &given {
            Some(kept) => end_on_kept(&scale, kept, domain),
            None => scale.end_on_ticks(domain, count),
        }
    }

    /// The automatic range over data from `low` to `high`: widened to the
    /// included values, padded beyond the data at each end the data sets,
    /// and ending on ticks for an axis `length` canvas units long, if
    /// asked.
    pub(super) fn automatic(
        &self,
        low: f64,
        high: f64,
        length: f64,
    ) -> Range<f64> {
        let range = self.unrounded(low, high);
        if self.end_on_ticks {
            self.rounding(length)(range)
        } else {
            range
        }
    }

    /// The automatic range over data from `low` to `high`, before ending
    /// on ticks.
    pub(super) fn unrounded(
        &self,
        low: f64,
        high: f64,
    ) -> Range<f64> {
        let (start, end) = match self.include {
            Some((include_low, include_high)) => {
                (low.min(include_low), high.max(include_high))
            }
            None => (low, high),
        };
        let pad = (end - start) * self.padding;
        // An included value sets an end exactly; the data's are padded.
        let start = match self.include {
            Some((include_low, _)) if include_low <= low => start,
            _ => low - pad,
        };
        let end = match self.include {
            Some((_, include_high)) if include_high >= high => end,
            _ => high + pad,
        };
        flat_padded(start, end)
    }
}

/// The canvas distance between ticks a chart axis chooses by default.
const DEFAULT_SPACING: f64 = 100.0;

/// `domain` widened to the nearest of `kept`'s ticks outside it, found
/// over three times its width; an end with none past it stays.
fn end_on_kept<S: PlotScale>(
    scale: &S,
    kept: &Kept<S>,
    domain: Range<f64>,
) -> Range<f64> {
    let unit = scale.configure(domain.clone(), (0.0, 1.0));
    let wide = unit
        .clone()
        .with_domain((unit.invert(-1.0), unit.invert(2.0)));
    let mut ticks = Vec::new();
    kept.ticks(&wide, &mut ticks);
    let start = ticks
        .iter()
        .copied()
        .filter(|&tick| tick <= domain.start)
        .max_by(f64::total_cmp)
        .unwrap_or(domain.start);
    let end = ticks
        .iter()
        .copied()
        .filter(|&tick| tick >= domain.end)
        .min_by(f64::total_cmp)
        .unwrap_or(domain.end);
    start..end
}

/// `start..end`, or a small range around them if they're equal.
fn flat_padded(start: f64, end: f64) -> Range<f64> {
    if start < end {
        start..end
    } else {
        let pad = (start.abs() * 0.01).max(0.5);
        (start - pad)..(end + pad)
    }
}

pub(super) struct AxisContext<'a, M: Model2d> {
    pub(super) root: Handle<Group>,
    pub(super) bounds: Rect,
    pub(super) labels: &'a TextStyle<M>,
    pub(super) grid: Option<Color>,
    pub(super) plot_edge: PlotEdge,
}

impl<S: PlotScale, M: Model2d> ChartAxis<S, M> {
    pub(super) fn insert(
        self,
        scene: &mut crate::Scene<M>,
        initial: S,
        source: impl crate::Source<crate::World<M>, Value = S>,
        context: &AxisContext<'_, M>,
    ) {
        let side = self.side.expect("the chart resolves each side");
        let horizontal = side.horizontal();
        let b = context.bounds;
        let length = if horizontal { b.width() } else { b.height() };
        let across = if horizontal {
            (b.y0, b.y1)
        } else {
            (b.x0, b.x1)
        };
        let labels = self.labels.as_ref().unwrap_or(context.labels);
        let label: Object<Text, M> = Text::new("").style(labels);
        let label_color = label.state().kind.fill;
        let grid = self
            .grid
            .unwrap_or(context.grid)
            .unwrap_or(Color::TRANSPARENT);
        let count = self.tick_count(length);
        let (format, ticks) = (self.format, self.ticks);
        let axis = Axis::new(initial, side)
            .ticks(count)
            .across(across)
            .padding(self.gap)
            .tick_size(self.tick_size)
            .follow(source)
            .ticks(ticks)
            .label_style(labels)
            .fade(self.fade)
            .grid_clip(b)
            .plot_edge(self.plot_edge.unwrap_or(context.plot_edge))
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
