//! Multi-series charts composed from ordinary plot parts and animation properties.

use super::chart_view::{ChartView, ChartViewHandle, FitData, Zoom};
use super::{
    AnimatedPlot, Axis, Color, Component, Gradient, Group, Handle,
    Model2d, NodeId, Object, Path, Plot, Point, Rect, Side, Size,
    Text, TextStyle, TickLook, scale::PlotScale,
};
use crate::{Input, Property, Signal, SignalId, computed, signal};
use scenery_2d::Insert;
use scenery_chart::{Curve, Domain, Linear, Series};
use std::{sync::Arc, time::Duration};

/// One ordered line and its optional filled area, sharing immutable point data.
#[derive(Clone, Debug)]
#[must_use]
pub struct LineSeries {
    points: Arc<[Point]>,
    name: Arc<str>,
    stroke: Color,
    width: f64,
    fill: Option<Color>,
    gradient: Option<Gradient>,
    baseline: f64,
    curve: Curve,
}
impl LineSeries {
    /// Describe a line through finite samples in nondecreasing x order.
    ///
    /// # Panics
    /// If the data is empty, nonfinite or out of x order.
    #[track_caller]
    pub fn new(points: impl Into<Arc<[Point]>>) -> Self {
        let points = points.into();
        assert!(
            !points.is_empty(),
            "a line series needs observations"
        );
        assert!(
            points.iter().all(|p| p.x.is_finite() && p.y.is_finite()),
            "line series coordinates must be finite"
        );
        let _ = Series::new(&points);
        Self {
            points,
            name: "".into(),
            stroke: Color::WHITE,
            width: 2.0,
            fill: None,
            gradient: None,
            baseline: 0.0,
            curve: Curve::Linear,
        }
    }
    /// Convert application records into shared points once, during construction.
    ///
    /// # Panics
    /// If the converted samples violate [`new`](Self::new)'s requirements.
    #[track_caller]
    pub fn from_records<T, P: Into<Point>>(
        records: impl IntoIterator<Item = T>,
        point: impl FnMut(T) -> P,
    ) -> Self {
        Self::new(
            records
                .into_iter()
                .map(point)
                .map(Into::into)
                .collect::<Vec<_>>(),
        )
    }
    /// The display name used by generated legends.
    pub fn name(mut self, name: impl Into<Arc<str>>) -> Self {
        self.name = name.into();
        self
    }
    /// The data line's colour and canvas-unit width; it never outlines the area.
    ///
    /// # Panics
    /// If the width is negative or nonfinite.
    #[track_caller]
    pub fn stroke(mut self, color: Color, width: f64) -> Self {
        assert!(
            width.is_finite() && width >= 0.0,
            "line width must be finite and nonnegative"
        );
        self.stroke = color;
        self.width = width;
        self
    }
    /// Enable a solid area beneath the line, replacing any gradient.
    pub fn fill(mut self, color: Color) -> Self {
        self.fill = Some(color);
        self.gradient = None;
        self
    }
    /// Enable a gradient area beneath the line, in plot-local canvas coordinates.
    pub fn gradient(mut self, gradient: Gradient) -> Self {
        self.gradient = Some(gradient);
        self
    }
    /// The filled area's other edge, in data coordinates; zero by default.
    /// The baseline must be defined by the y scale (for example, positive
    /// for a positive logarithmic scale).
    ///
    /// # Panics
    /// If the baseline is nonfinite.
    #[track_caller]
    pub fn baseline(mut self, baseline: f64) -> Self {
        assert!(baseline.is_finite(), "area baseline must be finite");
        self.baseline = baseline;
        self
    }
    /// The curve through observations; linear by default.
    pub fn curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }
    /// The underlying shared data, for custom marks and calculations.
    pub fn points(&self) -> &[Point] {
        &self.points
    }
}
impl From<Arc<[Point]>> for LineSeries {
    fn from(p: Arc<[Point]>) -> Self {
        Self::new(p)
    }
}
impl From<Vec<Point>> for LineSeries {
    fn from(p: Vec<Point>) -> Self {
        Self::new(p)
    }
}
impl<const N: usize> From<[Point; N]> for LineSeries {
    fn from(p: [Point; N]) -> Self {
        Self::new(Arc::<[Point]>::from(p))
    }
}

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
    fn new(side: Side) -> Self {
        Self {
            side,
            spacing: 100.0,
            gap: 8.0,
            tick_size: 0.0,
            format: None,
            fade: Duration::from_millis(220),
        }
    }
    fn rescale<T: PlotScale>(self) -> ChartAxis<T> {
        ChartAxis {
            side: self.side,
            spacing: self.spacing,
            gap: self.gap,
            tick_size: self.tick_size,
            format: None,
            fade: self.fade,
        }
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

/// A multi-series Cartesian line chart, assembled from public plot and axis tools.
///
/// Fixed or reactive domains use the same builders. A reactive domain is bound;
/// animating that domain as well is rejected by the normal binding checks.
///
/// # Examples
/// ```
/// use scenery_motiongfx::canvas::{LineChart, Point, prelude::*};
/// use motiongfx::prelude::ms;
/// let data = [Point::new(0.0, 2.0), Point::new(10.0, 5.0)];
/// let mut scene = Scene::new();
/// let chart = scene.add(LineChart::new(data).size((600.0, 300.0)));
/// let full = chart.full_range();
/// scene.compile([
///     chart.reveal().set(full.start),
///     chart.reveal().to(full.end).over(ms(500)),
///     chart.zoom_to(2.0..6.0).over(ms(500)),
/// ]);
/// ```
#[derive(Debug)]
#[must_use = "a chart is drawn after it is added to a scene"]
pub struct LineChart<
    X: PlotScale = Linear,
    Y: PlotScale = Linear,
    M: Model2d = scenery_2d::World,
> {
    root: Object<Group, M>,
    series: Vec<LineSeries>,
    size: Size,
    x: X,
    y: Y,
    x_domain: Option<Input<M, Domain>>,
    y_domain: Option<Input<M, Domain>>,
    reveal: Option<Input<M, f64>>,
    fit: Option<(f64, f64)>,
    x_axis: ChartAxis<X>,
    y_axis: ChartAxis<Y>,
    labels: TextStyle<M>,
    grid: Color,
    legend: Option<super::Legend<M>>,
}
impl<M: Model2d> LineChart<Linear, Linear, M> {
    /// Create a chart with one series and linear scales.
    ///
    /// # Panics
    /// If raw data violates [`LineSeries::new`]'s requirements.
    pub fn new(series: impl Into<LineSeries>) -> Self {
        Self {
            root: Group::new(),
            series: vec![series.into()],
            size: Size::new(800.0, 400.0),
            x: super::scale::linear(),
            y: super::scale::linear(),
            x_domain: None,
            y_domain: None,
            reveal: None,
            fit: None,
            x_axis: ChartAxis::new(Side::Bottom),
            y_axis: ChartAxis::new(Side::Left),
            labels: TextStyle::new().font_size(16.0),
            grid: Color::TRANSPARENT,
            legend: None,
        }
    }
}
impl<X: PlotScale, Y: PlotScale, M: Model2d> LineChart<X, Y, M> {
    /// Add another series sharing the view and guides, regardless of sample dates.
    ///
    /// # Panics
    /// If raw data violates [`LineSeries::new`]'s requirements.
    pub fn series(mut self, series: impl Into<LineSeries>) -> Self {
        self.series.push(series.into());
        self
    }
    /// Set the inner data rectangle's dimensions; labels extend outside it.
    ///
    /// # Panics
    /// If either dimension is not finite and positive.
    #[track_caller]
    pub fn size(mut self, size: impl Into<Size>) -> Self {
        let size = size.into();
        assert!(
            size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0,
            "plot size must be finite and positive"
        );
        self.size = size;
        self
    }
    /// Select the horizontal scale; configure its axis format afterwards.
    pub fn x_scale<T: PlotScale>(self, x: T) -> LineChart<T, Y, M> {
        LineChart {
            root: self.root,
            series: self.series,
            size: self.size,
            x,
            y: self.y,
            x_domain: self.x_domain,
            y_domain: self.y_domain,
            reveal: self.reveal,
            fit: self.fit,
            x_axis: self.x_axis.rescale(),
            y_axis: self.y_axis,
            labels: self.labels,
            grid: self.grid,
            legend: self.legend,
        }
    }
    /// Select the vertical scale; configure its axis format afterwards.
    pub fn y_scale<T: PlotScale>(self, y: T) -> LineChart<X, T, M> {
        LineChart {
            root: self.root,
            series: self.series,
            size: self.size,
            x: self.x,
            y,
            x_domain: self.x_domain,
            y_domain: self.y_domain,
            reveal: self.reveal,
            fit: self.fit,
            x_axis: self.x_axis,
            y_axis: self.y_axis.rescale(),
            labels: self.labels,
            grid: self.grid,
            legend: self.legend,
        }
    }
    /// Use a fixed domain or follow a domain source instead of the data extent.
    pub fn x_domain(
        mut self,
        domain: impl Into<Input<M, Domain>>,
    ) -> Self {
        self.x_domain = Some(domain.into());
        self
    }
    /// Use a fixed vertical domain or follow a domain source.
    pub fn y_domain(
        mut self,
        domain: impl Into<Input<M, Domain>>,
    ) -> Self {
        self.y_domain = Some(domain.into());
        self
    }
    /// Initially draw observations up to this x coordinate, fixed or reactive.
    pub fn reveal(
        mut self,
        cutoff: impl Into<Input<M, f64>>,
    ) -> Self {
        self.reveal = Some(cutoff.into());
        self
    }
    /// Fit positive data above `baseline` along each contextual zoom.
    ///
    /// `headroom` is proportional data-height allowance, not canvas padding.
    /// Direct domain animations remain independent of this optional zoom policy.
    ///
    /// # Panics
    /// If baseline is nonfinite, headroom is negative/nonfinite, or observations
    /// are not above baseline. Explicit y domains and fitting are alternatives.
    #[track_caller]
    pub fn fit_y_from(
        mut self,
        baseline: f64,
        headroom: f64,
    ) -> Self {
        assert!(
            baseline.is_finite()
                && headroom.is_finite()
                && headroom >= 0.0,
            "fitting needs a finite baseline and nonnegative headroom"
        );
        self.fit = Some((baseline, headroom));
        self
    }
    /// Configure the horizontal guide from its inherited defaults.
    pub fn x_axis(
        mut self,
        configure: impl FnOnce(ChartAxis<X>) -> ChartAxis<X>,
    ) -> Self {
        self.x_axis = configure(self.x_axis);
        self
    }
    /// Configure the vertical guide from its inherited defaults.
    pub fn y_axis(
        mut self,
        configure: impl FnOnce(ChartAxis<Y>) -> ChartAxis<Y>,
    ) -> Self {
        self.y_axis = configure(self.y_axis);
        self
    }
    /// Shared colour of grid lines at the guides' selected ticks.
    pub fn grid(mut self, color: Color) -> Self {
        self.grid = color;
        self
    }
    /// Fixed shared label styling; axis placement controls alignment.
    ///
    /// # Panics
    /// If the style contains reactive inputs, since tick labels are planned.
    #[track_caller]
    pub fn labels(mut self, style: &TextStyle<M>) -> Self {
        assert!(
            style.is_fixed(),
            "planned axis labels require a fixed text style"
        );
        self.labels = style.clone();
        self
    }
    /// Generate a legend from the series names and appearance.
    pub fn legend(mut self, legend: super::Legend<M>) -> Self {
        self.legend = Some(legend);
        self
    }
}

impl<X: PlotScale, Y: PlotScale, M: Model2d> Component<M>
    for LineChart<X, Y, M>
{
    fn position(mut self, v: impl Into<Input<M, Point>>) -> Self {
        self.root = self.root.position(v);
        self
    }
    fn scale(mut self, v: impl Into<Input<M, f64>>) -> Self {
        self.root = self.root.scale(v);
        self
    }
    fn rotation(mut self, v: impl Into<Input<M, f64>>) -> Self {
        self.root = self.root.rotation(v);
        self
    }
    fn opacity(mut self, v: impl Into<Input<M, f64>>) -> Self {
        self.root = self.root.opacity(v);
        self
    }
}

/// The ordinary scene objects representing one series; identity is its handles.
#[derive(Clone, Debug)]
pub struct LineSeriesHandle {
    /// The data line, available for independent styling and animation.
    pub line: Handle<Path>,
    /// The filled area, only allocated when configured.
    pub area: Option<Handle<Path>>,
    /// Metadata for generated or custom legends.
    pub legend: super::LegendEntry,
}

/// A chart's scene objects, public view controls and reusable plot description.
#[derive(Debug)]
pub struct LineChartHandle<
    X: PlotScale = Linear,
    Y: PlotScale = Linear,
    M: Model2d = scenery_2d::World,
> {
    /// Common parent for placement, opacity and ordinary group animation.
    pub root: Handle<Group>,
    /// Series in construction order, with independent line/area handles.
    pub series: Vec<LineSeriesHandle>,
    /// The generated legend, when requested.
    pub legend: Option<super::LegendHandle>,
    view: ChartViewHandle,
    reveal: Property<SignalId, f64, f64>,
    full: Domain,
    fit: Option<FitData>,
    plot: crate::Computed<crate::World<M>, Plot<X, Y>>,
}
impl<X: PlotScale, Y: PlotScale, M: Model2d>
    LineChartHandle<X, Y, M>
{
    /// The combined horizontal data extent, with named start/end coordinates.
    pub fn full_range(&self) -> Domain {
        self.full
    }
    /// The visible domains, independently animatable through the normal timeline.
    pub fn view(&self) -> ChartViewHandle {
        self.view
    }
    /// The last revealed data x coordinate; full data is visible by default.
    pub fn reveal(&self) -> Property<SignalId, f64, f64> {
        self.reveal
    }
    /// The shared plot source for custom parts, annotations and components.
    pub fn plot(
        &self,
    ) -> &crate::Computed<crate::World<M>, Plot<X, Y>> {
        &self.plot
    }
    /// Plot paths built from the same scales, without joining the chart's reveal.
    pub fn marks(&self) -> AnimatedPlot<X, Y, M> {
        Plot::follow(&self.plot)
    }
    /// A contextual zoom from the view at this action's timeline start.
    ///
    /// Fits y only if `fit_y_from` was configured. The camera and text stay fixed.
    /// Fitting is prepared during baking; sampling only evaluates the curve.
    ///
    /// # Panics
    /// If target bounds are invalid, or during compilation if fitted data
    /// does not cover the transition.
    #[track_caller]
    pub fn zoom_to(
        &self,
        domain: impl Into<Domain>,
    ) -> crate::Animation<M> {
        crate::Animation::from_step(Zoom {
            view: self.view,
            target: domain.into(),
            fit: self.fit.clone(),
        })
    }
}

impl<X: PlotScale, Y: PlotScale, M: Model2d> Insert<crate::Scene<M>>
    for LineChart<X, Y, M>
{
    type Output = LineChartHandle<X, Y, M>;
    #[track_caller]
    fn insert(
        self,
        scene: &mut crate::Scene<M>,
        parent: Option<NodeId>,
    ) -> Self::Output {
        assert!(
            matches!(self.x_axis.side, Side::Bottom | Side::Top),
            "x axis must be top or bottom"
        );
        assert!(
            matches!(self.y_axis.side, Side::Left | Side::Right),
            "y axis must be left or right"
        );
        assert!(
            self.fit.is_none() || self.y_domain.is_none(),
            "choose fitted y or an explicit y domain"
        );
        let min_x = self
            .series
            .iter()
            .map(|s| s.points[0].x)
            .fold(f64::INFINITY, f64::min);
        let max_x = self
            .series
            .iter()
            .map(|s| s.points[s.points.len() - 1].x)
            .fold(f64::NEG_INFINITY, f64::max);
        let full = expanded(min_x, max_x);
        let data_min_y = self
            .series
            .iter()
            .flat_map(|s| s.points.iter().map(|p| p.y))
            .fold(f64::INFINITY, f64::min);
        let max_y = self
            .series
            .iter()
            .flat_map(|s| s.points.iter().map(|p| p.y))
            .fold(f64::NEG_INFINITY, f64::max);
        let fit = self.fit.map(|(baseline, headroom)| {
            assert!(
                data_min_y > baseline,
                "fitted observations must be above the fixed baseline"
            );
            FitData {
                baseline,
                headroom,
                points: upper_envelope(&self.series, baseline),
            }
        });
        let min_y = self
            .series
            .iter()
            .filter(|s| s.fill.is_some() || s.gradient.is_some())
            .map(|s| s.baseline)
            .fold(data_min_y, f64::min);
        let max_y = self
            .series
            .iter()
            .filter(|s| s.fill.is_some() || s.gradient.is_some())
            .map(|s| s.baseline)
            .fold(max_y, f64::max);
        let initial_x = self
            .x_domain
            .as_ref()
            .and_then(Input::as_fixed)
            .copied()
            .unwrap_or(full);
        let y = fit.as_ref().map_or_else(
            || expanded(min_y, max_y),
            |f| {
                let high = Series::new(&f.points)
                    .extent(initial_x.bounds())
                    .expect(
                        "initial fitted view must overlap the data",
                    )
                    .1;
                Domain::new(
                    f.baseline,
                    f.baseline + high * (1.0 + f.headroom),
                )
            },
        );
        let initial = ChartView::new(
            initial_x,
            self.y_domain
                .as_ref()
                .and_then(Input::as_fixed)
                .copied()
                .unwrap_or(y),
        );
        let view = initial.clone().register(scene);
        for (property, input) in [
            (view.x_domain(), self.x_domain),
            (view.y_domain(), self.y_domain),
        ] {
            if let Some(input) = input
                && input.as_fixed().is_none()
            {
                scene.bind(property, input, std::convert::identity);
            }
        }
        let cutoff = signal(
            self.reveal
                .as_ref()
                .and_then(Input::as_fixed)
                .copied()
                .unwrap_or(full.end),
        );
        let reveal = scene.register_signal(&cutoff);
        if let Some(input) = self.reveal
            && input.as_fixed().is_none()
        {
            scene.bind(reveal, input, std::convert::identity);
        }
        let width = self.size.width;
        let height = self.size.height;
        let xr = (-width / 2.0, width / 2.0);
        let yr = (-height / 2.0, height / 2.0);
        let x = self.x;
        let y = self.y;
        let initial_x = x.configure(initial.x, xr);
        let initial_y = y.configure(initial.y, yr);
        let plot = computed(view.domains(), move |v| {
            Plot::new(x.configure(v.x, xr), y.configure(v.y, yr))
        });
        let marks = Plot::follow(&plot);
        let root = self.root.insert(scene, parent);
        let bounds = Rect::new(xr.0, yr.0, xr.1, yr.1);
        // Axis sources depend on the same retained view as the data marks.
        let xs = plot.map(|p| p.x().clone());
        let ys = plot.map(|p| p.y().clone());
        let context = AxisContext {
            root,
            bounds,
            labels: &self.labels,
            grid: self.grid,
        };
        self.x_axis.insert(scene, initial_x, xs, &context);
        self.y_axis.insert(scene, initial_y, ys, &context);
        let clip = scene.add_to(root, Group::new().clip(bounds));
        let reveal_clip = scene.add_to(
            clip,
            Group::new().clip(computed(
                (&plot, reveal),
                move |(p, end)| {
                    Rect::new(
                        xr.0,
                        yr.0,
                        p.x().map(end).clamp(xr.0, xr.1),
                        yr.1,
                    )
                },
            )),
        );
        let mut handles = Vec::with_capacity(self.series.len());
        for series in self.series {
            let area = if series.fill.is_some()
                || series.gradient.is_some()
            {
                let mut area = marks
                    .area(
                        series.points.clone(),
                        series.baseline,
                        series.curve,
                    )
                    .stroke(Color::TRANSPARENT, 0.0);
                if let Some(color) = series.fill {
                    area = area.fill(color);
                }
                if let Some(gradient) = series.gradient {
                    area = area.gradient(gradient);
                }
                Some(scene.add_to(reveal_clip, area))
            } else {
                None
            };
            let line = scene.add_to(
                reveal_clip,
                marks
                    .line(series.points, series.curve)
                    .stroke(series.stroke, series.width),
            );
            handles.push(LineSeriesHandle {
                line,
                area,
                legend: super::LegendEntry::line(
                    series.name,
                    series.stroke,
                    series.width,
                ),
            });
        }
        let legend = self.legend.map(|mut legend| {
            let generated = legend.entries.is_empty();
            if generated {
                legend = legend.entries(
                    handles.iter().map(|s| s.legend.clone()),
                );
            }
            let legend = scene.add_to(root, legend);
            if generated {
                for (row, series) in legend.entries.iter().zip(
                    handles
                        .iter()
                        .filter(|s| !s.legend.name.is_empty()),
                ) {
                    scene.bind(
                        row.sample.stroke(),
                        series.line.stroke(),
                        std::convert::identity,
                    );
                    scene.bind(
                        row.sample.stroke_width(),
                        series.line.stroke_width(),
                        std::convert::identity,
                    );
                }
            }
            legend
        });
        LineChartHandle {
            root,
            series: handles,
            legend,
            view,
            reveal,
            full,
            fit,
            plot,
        }
    }
}

fn expanded(start: f64, end: f64) -> Domain {
    if start < end {
        Domain::new(start, end)
    } else {
        let pad = (start.abs() * 0.01).max(0.5);
        Domain::new(start - pad, end + pad)
    }
}

fn upper_envelope(
    series: &[LineSeries],
    baseline: f64,
) -> Arc<[Point]> {
    if series.len() == 1 && baseline == 0.0 {
        return series[0].points.clone();
    }
    let data: Vec<_> =
        series.iter().map(|s| Series::new(&s.points)).collect();
    let mut knots = scenery_chart::upper_envelope(&data);
    for point in &mut knots {
        point.y -= baseline;
    }
    knots.into()
}

struct AxisContext<'a, M: Model2d> {
    root: Handle<Group>,
    bounds: Rect,
    labels: &'a TextStyle<M>,
    grid: Color,
}
impl<S: PlotScale> ChartAxis<S> {
    fn insert<M: Model2d>(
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

impl<M: 'static> From<std::ops::Range<f64>> for Input<M, Domain> {
    fn from(range: std::ops::Range<f64>) -> Self {
        Self::Fixed(range.into())
    }
}

impl<M: 'static>
    From<crate::Computed<crate::World<M>, std::ops::Range<f64>>>
    for Input<M, Domain>
{
    fn from(
        source: crate::Computed<
            crate::World<M>,
            std::ops::Range<f64>,
        >,
    ) -> Self {
        Self::mapped(source, Domain::from)
    }
}
impl<M: 'static>
    From<&crate::Computed<crate::World<M>, std::ops::Range<f64>>>
    for Input<M, Domain>
{
    fn from(
        source: &crate::Computed<
            crate::World<M>,
            std::ops::Range<f64>,
        >,
    ) -> Self {
        Self::mapped(source, Domain::from)
    }
}
impl<M: 'static> From<&Signal<std::ops::Range<f64>>>
    for Input<M, Domain>
{
    fn from(source: &Signal<std::ops::Range<f64>>) -> Self {
        Self::mapped(source, Domain::from)
    }
}
impl<M: 'static> From<Signal<std::ops::Range<f64>>>
    for Input<M, Domain>
{
    fn from(source: Signal<std::ops::Range<f64>>) -> Self {
        Self::mapped(source, Domain::from)
    }
}
