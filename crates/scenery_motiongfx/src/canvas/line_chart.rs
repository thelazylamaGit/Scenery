//! Multi-series charts composed from existing plot parts and animation properties.
mod axis;
mod follow;
pub use follow::{ChartFollowError, Follow};
mod series;
use super::chart_view::{
    ChartView, ChartViewHandle, Domains, FitData, Zoom, validate_fit,
    validate_range,
};
use super::{
    AnimatedPlot, Color, Component, Group, Handle, Legend,
    LegendHandle, Model2d, NodeId, Object, Plot, Point, Rect, Side,
    Size, TextStyle,
    scale::{self, PlotScale},
};
use crate::{Input, Property, SignalId, computed};
use axis::AxisContext;
pub use axis::ChartAxis;
use scenery_2d::Insert;
use scenery_chart::{Linear, Series};
pub use series::{IntoLineSeries, LineSeries, LineSeriesHandle};
use std::{ops::Range, sync::Arc};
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
///     chart.zoom().to(2.0..6.0).over(ms(500)),
/// ]);
/// ```
#[derive(Debug)]
#[must_use = "a chart is drawn after it is added to a scene"]
pub struct LineChart<
    X: PlotScale = Linear,
    Y: PlotScale = Linear,
    M: Model2d = scenery_2d::World,
> {
    config: Config<M>,
    x: X,
    y: Y,
    x_axis: ChartAxis<X>,
    y_axis: ChartAxis<Y>,
}

#[derive(Debug)]
struct Config<M: Model2d> {
    root: Object<Group, M>,
    series: Vec<LineSeries>,
    size: Size,
    x_domain: Option<Input<M, Range<f64>>>,
    y_domain: Option<Input<M, Range<f64>>>,
    reveal: Option<Input<M, f64>>,
    fit: Option<(f64, f64)>,
    labels: TextStyle<M>,
    grid: Color,
    legend: Option<Legend<M>>,
}
impl<M: Model2d> LineChart<Linear, Linear, M> {
    /// Create a chart with linear scales from one series or several.
    ///
    /// All series share the view, reveal and guides, regardless of sample
    /// dates, and are drawn and listed in the legend in the given order.
    ///
    /// # Panics
    /// If there are no series, or raw data violates [`LineSeries::new`]'s
    /// requirements.
    #[track_caller]
    pub fn new(series: impl IntoLineSeries) -> Self {
        let series = series.into_line_series();
        assert!(!series.is_empty(), "a line chart needs a series");
        Self {
            config: Config {
                root: Group::new(),
                series,
                size: Size::new(800.0, 400.0),
                x_domain: None,
                y_domain: None,
                reveal: None,
                fit: None,
                labels: TextStyle::new().font_size(16.0),
                grid: Color::TRANSPARENT,
                legend: None,
            },
            x: scale::linear(),
            y: scale::linear(),
            x_axis: ChartAxis::new(Side::Bottom),
            y_axis: ChartAxis::new(Side::Left),
        }
    }
}
impl<X: PlotScale, Y: PlotScale, M: Model2d> LineChart<X, Y, M> {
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
        self.config.size = size;
        self
    }
    /// Select the horizontal scale; configure its axis format afterwards.
    pub fn x_scale<T: PlotScale>(self, x: T) -> LineChart<T, Y, M> {
        LineChart {
            config: self.config,
            x,
            y: self.y,
            x_axis: self.x_axis.rescale(),
            y_axis: self.y_axis,
        }
    }
    /// Select the vertical scale; configure its axis format afterwards.
    pub fn y_scale<T: PlotScale>(self, y: T) -> LineChart<X, T, M> {
        LineChart {
            config: self.config,
            x: self.x,
            y,
            x_axis: self.x_axis,
            y_axis: self.y_axis.rescale(),
        }
    }
    /// Use a fixed domain or follow a domain source instead of the data extent.
    ///
    /// # Panics
    /// If fixed bounds are not finite and strictly increasing.
    #[track_caller]
    pub fn x_domain(
        mut self,
        domain: impl Into<Input<M, Range<f64>>>,
    ) -> Self {
        let domain = domain.into();
        if let Some(range) = domain.as_fixed() {
            validate_range(range);
        }
        self.config.x_domain = Some(domain);
        self
    }
    /// Use a fixed vertical domain or follow a domain source.
    ///
    /// # Panics
    /// If fixed bounds are not finite and strictly increasing.
    #[track_caller]
    pub fn y_domain(
        mut self,
        domain: impl Into<Input<M, Range<f64>>>,
    ) -> Self {
        let domain = domain.into();
        if let Some(range) = domain.as_fixed() {
            validate_range(range);
        }
        self.config.y_domain = Some(domain);
        self
    }
    /// Initially draw observations up to this x coordinate, fixed or reactive.
    pub fn reveal(
        mut self,
        cutoff: impl Into<Input<M, f64>>,
    ) -> Self {
        self.config.reveal = Some(cutoff.into());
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
    pub fn fit_y(mut self, baseline: f64, headroom: f64) -> Self {
        validate_fit(baseline, headroom);
        self.config.fit = Some((baseline, headroom));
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
        self.config.grid = color;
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
        self.config.labels = style.clone();
        self
    }
    /// Generate a legend from the series names and appearance.
    pub fn legend(mut self, legend: super::Legend<M>) -> Self {
        self.config.legend = Some(legend);
        self
    }
}

impl<X: PlotScale, Y: PlotScale, M: Model2d> Component<M>
    for LineChart<X, Y, M>
{
    type Root = Group;

    fn map_root(
        mut self,
        update: impl FnOnce(Object<Group, M>) -> Object<Group, M>,
    ) -> Self {
        self.config.root = update(self.config.root);
        self
    }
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
    full: Range<f64>,
    fit: Option<FitData>,
    x: X,
    plot: crate::Computed<crate::World<M>, Plot<X, Y>>,
}
impl<X: PlotScale, Y: PlotScale, M: Model2d>
    LineChartHandle<X, Y, M>
{
    /// The combined horizontal data extent, with named start/end coordinates.
    pub fn full_range(&self) -> Range<f64> {
        self.full.clone()
    }
    /// The visible domains, independently animatable through the normal timeline.
    pub fn view(&self) -> ChartViewHandle {
        self.view
    }
    /// The last revealed data x coordinate; full data is visible by default.
    pub fn reveal(&self) -> Property<SignalId, ChartView, f64> {
        self.view.reveal()
    }
    /// The shared plot source for custom parts, annotations and components.
    pub fn plot(
        &self,
    ) -> &crate::Computed<crate::World<M>, Plot<X, Y>> {
        &self.plot
    }
    /// Plot paths built from the same scales, without joining the chart's reveal.
    ///
    /// They reach a little past the plot's edges; add them under a group
    /// clipped to the plot.
    pub fn marks(&self) -> AnimatedPlot<X, Y, M> {
        Plot::follow(&self.plot)
    }
    /// Follow the advancing reveal through the current view, with optional anchoring and y fitting.
    ///
    /// The initial view and reveal are read at the action's start. Without
    /// an anchor, the view stays still until the endpoint reaches an edge.
    /// Y stays fixed unless the returned control opts into fitting.
    ///
    /// # Examples
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    /// use motiongfx::prelude::{ms, ease};
    /// let mut scene = Scene::new();
    /// let chart = scene.add(LineChart::new([(0.0, 2.0), (100.0, 8.0)].map(Point::from))
    ///     .x_domain(0.0..25.0).reveal(0.0));
    /// scene.compile([chart.follow().fit_y(0.0, 0.13).to(100.0)
    ///     .over(ms(1200)).ease(ease::cubic::ease_in_out)]);
    /// ```
    pub fn follow(&self) -> Follow<'_, X, Y, M> {
        Follow::new(self)
    }

    /// The x domain, to animate along a contextual zoom; see [`Zoom`].
    ///
    /// The zoom stays over the chart's data, using less curvature where
    /// a pan would otherwise pull back past it, and fits y if the chart
    /// was built with [`fit_y`](LineChart::fit_y). The camera and text
    /// stay fixed.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    /// let data = [(0.0, 2.0), (50.0, 9.0), (100.0, 5.0)].map(Point::from);
    /// let mut scene = Scene::new();
    /// let chart = scene.add(LineChart::new(data).fit_y(0.0, 0.1));
    /// scene.compile([chart.zoom().to(40.0..60.0).over(ms(800))]);
    /// ```
    pub fn zoom(&self) -> Zoom {
        Zoom::new(
            self.view,
            Some(self.full.clone()),
            self.fit.clone(),
        )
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
        let Self {
            mut config,
            x,
            y,
            x_axis,
            y_axis,
        } = self;
        x_axis.validate_side(true);
        y_axis.validate_side(false);
        let (initial, full, fit) = config.prepare_view();
        let view = initial.clone().register(scene);
        config.register_controls(scene, view);
        let reveal = view.reveal();
        let xr = (-config.size.width / 2.0, config.size.width / 2.0);
        let yr =
            (-config.size.height / 2.0, config.size.height / 2.0);
        let initial_x = x.configure(initial.x_domain(), xr);
        let initial_y = y.configure(initial.y_domain(), yr);
        let follow_x = x.clone();
        // The domains alone: a frame that only moves the reveal keeps
        // the plot.
        let plot = computed(view.xy(), move |domains: Domains| {
            Plot::new(
                x.configure(domains.x, xr),
                y.configure(domains.y, yr),
            )
        });
        let marks = Plot::follow(&plot);
        let root = config.root.insert(scene, parent);
        let bounds = Rect::new(xr.0, yr.0, xr.1, yr.1);
        let guides = AxisContext {
            root,
            bounds,
            labels: &config.labels,
            grid: config.grid,
        };
        x_axis.insert(
            scene,
            initial_x,
            plot.map(|p| p.x().clone()),
            &guides,
        );
        y_axis.insert(
            scene,
            initial_y.clone(),
            plot.map(|p| p.y().clone()),
            &guides,
        );
        let layer = scene.add_to(
            root,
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
        let mut series = Vec::with_capacity(config.series.len());
        for description in config.series {
            series.push(
                description.insert(scene, layer, &marks, &initial_y),
            );
        }
        let legend = config.legend.map(|legend| {
            insert_legend(scene, root, legend, &series)
        });
        LineChartHandle {
            root,
            series,
            legend,
            view,
            full,
            fit,
            x: follow_x,
            plot,
        }
    }
}

impl<M: Model2d> Config<M> {
    #[track_caller]
    fn prepare_view(
        &self,
    ) -> (ChartView, Range<f64>, Option<FitData>) {
        assert!(
            self.fit.is_none() || self.y_domain.is_none(),
            "choose fitted y or an explicit y domain"
        );
        let first = self.series[0].samples.points()[0];
        let data = self
            .series
            .iter()
            .flat_map(|s| s.samples.points().iter())
            .fold(Rect::from_points(first, first), |bounds, p| {
                bounds.union_pt(*p)
            });
        let full = expanded(data.x0, data.x1);
        let x = self
            .x_domain
            .as_ref()
            .and_then(Input::as_fixed)
            .cloned()
            .unwrap_or_else(|| full.clone());
        let fit = self.fit.map(|(baseline, headroom)| {
            assert!(
                data.y0 > baseline,
                "fitted observations must be above the fixed baseline"
            );
            FitData {
                baseline,
                headroom,
                points: upper_envelope(&self.series, baseline),
            }
        });
        let y = match self.y_domain.as_ref().and_then(Input::as_fixed)
        {
            Some(domain) => domain.clone(),
            None => {
                if let Some(fit) = &fit {
                    let high = Series::new(&fit.points)
                        .extent((x.start, x.end))
                        .expect("initial fitted view must overlap the data")
                        .1;
                    fit.baseline
                        ..(fit.baseline + high * (1.0 + fit.headroom))
                } else {
                    let bounds = self
                        .series
                        .iter()
                        .filter(|s| s.has_area())
                        .fold(data, |bounds, s| {
                            bounds.union_pt(Point::new(
                                data.x0, s.baseline,
                            ))
                        });
                    expanded(bounds.y0, bounds.y1)
                }
            }
        };
        let mut view = ChartView::new(x, y);
        view.reveal = self
            .reveal
            .as_ref()
            .and_then(Input::as_fixed)
            .copied()
            .unwrap_or(full.end);
        (view, full, fit)
    }

    /// Bind the domains and reveal that follow sources rather than
    /// starting at a fixed value.
    fn register_controls(
        &mut self,
        scene: &mut crate::Scene<M>,
        view: ChartViewHandle,
    ) {
        for (property, input) in [
            (view.x_domain(), self.x_domain.take()),
            (view.y_domain(), self.y_domain.take()),
        ] {
            if let Some(input) = input
                && input.as_fixed().is_none()
            {
                scene.bind(property, input, std::convert::identity);
            }
        }
        if let Some(input) = self.reveal.take()
            && input.as_fixed().is_none()
        {
            scene.bind(view.reveal(), input, std::convert::identity);
        }
    }
}

fn expanded(start: f64, end: f64) -> Range<f64> {
    if start < end {
        start..end
    } else {
        let pad = (start.abs() * 0.01).max(0.5);
        (start - pad)..(end + pad)
    }
}

fn upper_envelope(
    series: &[LineSeries],
    baseline: f64,
) -> Arc<[Point]> {
    if series.len() == 1 && baseline == 0.0 {
        return series[0].samples.clone().into();
    }
    let data: Vec<_> =
        series.iter().map(|s| s.samples.as_series()).collect();
    let mut points = scenery_chart::upper_envelope(&data);
    for point in &mut points {
        point.y -= baseline;
    }
    points.into()
}

fn insert_legend<M: Model2d>(
    scene: &mut crate::Scene<M>,
    root: Handle<Group>,
    mut legend: Legend<M>,
    series: &[LineSeriesHandle],
) -> LegendHandle {
    let generated = legend.entries.is_empty();
    if generated {
        legend =
            legend.entries(series.iter().map(|s| s.legend.clone()));
    }
    let legend = scene.add_to(root, legend);
    if generated {
        for (row, series) in legend
            .entries
            .iter()
            .zip(series.iter().filter(|s| !s.legend.name.is_empty()))
        {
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
}
