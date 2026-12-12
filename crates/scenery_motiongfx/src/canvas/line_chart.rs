//! Multi-series charts composed from existing plot parts and animation properties.
mod axis;
mod follow;
pub use follow::{ChartFollowError, Follow};
mod series;
use super::chart_view::{
    ChartView, ChartViewHandle, Domains, FitData, TickRounding, Zoom,
};
use super::{
    AnimatedPlot, Color, Component, Group, Handle, Legend,
    LegendHandle, Model2d, NodeId, Object, Plot, PlotEdge, Point,
    Rect, Side, Size, TextStyle, scale::PlotScale,
};
use crate::{Input, Property, SignalId, computed};
use axis::AxisContext;
pub use axis::ChartAxis;
use scenery_2d::Insert;
use scenery_chart::Linear;
pub use series::{IntoLineSeries, LineSeries, LineSeriesHandle};
use std::{ops::Range, sync::Arc};
/// A multi-series Cartesian line chart, assembled from public plot and axis tools.
///
/// Each axis is a [`ChartAxis`]: its scale, its range (set, or automatic
/// over the data) and its ticks, labels and grid. Styling set on the
/// chart, [`grid`](Self::grid) and [`labels`](Self::labels), applies to
/// both axes unless an axis sets its own.
///
/// # Examples
/// ```
/// use scenery_motiongfx::canvas::{ChartAxis, LineChart, Point, prelude::*};
/// use motiongfx::prelude::ms;
/// let data = [Point::new(0.0, 2.0), Point::new(10.0, 5.0)];
/// let mut scene = Scene::new();
/// let chart = scene.add(
///     LineChart::new(data)
///         .size((600.0, 300.0))
///         .y(ChartAxis::linear().include(0.0).end_on_ticks()),
/// );
/// let full = chart.full_range();
/// scene.compile([
///     chart.reveal().set(full.start),
///     chart.reveal().to(full.end).over(ms(500)),
///     chart.zoom().fit_y().to(2.0..6.0).over(ms(500)),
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
    x: ChartAxis<X, M>,
    y: ChartAxis<Y, M>,
}

#[derive(Debug)]
struct Config<M: Model2d> {
    root: Object<Group, M>,
    series: Vec<LineSeries>,
    size: Size,
    reveal: Option<Input<M, f64>>,
    fit_y: bool,
    labels: TextStyle<M>,
    grid: Option<Color>,
    plot_edge: PlotEdge,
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
                reveal: None,
                fit_y: false,
                labels: TextStyle::new().font_size(16.0),
                grid: None,
                plot_edge: PlotEdge::default(),
                legend: None,
            },
            x: ChartAxis::linear(),
            y: ChartAxis::linear(),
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
    /// The horizontal axis; a linear one over all the data by default.
    pub fn x<T: PlotScale>(
        self,
        x: ChartAxis<T, M>,
    ) -> LineChart<T, Y, M> {
        LineChart {
            config: self.config,
            x,
            y: self.y,
        }
    }
    /// The vertical axis; a linear one over all the data by default.
    pub fn y<T: PlotScale>(
        self,
        y: ChartAxis<T, M>,
    ) -> LineChart<X, T, M> {
        LineChart {
            config: self.config,
            x: self.x,
            y,
        }
    }
    /// Initially draw observations up to this x coordinate, fixed or reactive.
    pub fn reveal(
        mut self,
        cutoff: impl Into<Input<M, f64>>,
    ) -> Self {
        self.config.reveal = Some(cutoff.into());
        self
    }
    /// Fit y to the data in the first view, with the y axis's settings,
    /// instead of covering all the data.
    ///
    /// Zooms and follows refit y only if they ask, with their own
    /// [`Zoom::fit_y`] and [`Follow::fit_y`].
    pub fn fit_y(mut self) -> Self {
        self.config.fit_y = true;
        self
    }
    /// Grid lines at both axes' ticks in `color`, or none with `None`,
    /// the default. An axis's own [`grid`](ChartAxis::grid) overrides it.
    pub fn grid(mut self, color: impl Into<Option<Color>>) -> Self {
        self.config.grid = color.into();
        self
    }
    /// How both axes' tick labels and marks leave as the view moves them
    /// past the plot's edge: [`PlotEdge::Fade`] over 16 canvas units by
    /// default, or [`PlotEdge::Window`]. An axis's own
    /// [`plot_edge`](ChartAxis::plot_edge) overrides it.
    ///
    /// # Panics
    ///
    /// If its width is negative or not finite.
    #[track_caller]
    pub fn plot_edge(mut self, edge: PlotEdge) -> Self {
        self.config.plot_edge = edge.validated();
        self
    }
    /// Both axes' tick label style; an axis's own
    /// [`labels`](ChartAxis::labels) overrides it.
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
    fit: FitData,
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
    /// Y stays where it is unless the follow asks to
    /// [`fit_y`](Follow::fit_y).
    ///
    /// # Examples
    /// ```
    /// use scenery_motiongfx::canvas::prelude::*;
    /// use motiongfx::prelude::{ms, ease};
    /// let mut scene = Scene::new();
    /// let chart = scene.add(LineChart::new([(0.0, 2.0), (100.0, 8.0)].map(Point::from))
    ///     .x(ChartAxis::linear().domain(0.0..25.0))
    ///     .y(ChartAxis::linear().include(0.0).padding(0.13))
    ///     .reveal(0.0));
    /// scene.compile([chart.follow().fit_y().to(100.0)
    ///     .over(ms(1200)).ease(ease::cubic::ease_in_out)]);
    /// ```
    pub fn follow(&self) -> Follow<'_, X, Y, M> {
        Follow::new(self)
    }

    /// The x domain, to animate as a zoom: direct by default, or
    /// [`smooth`](Zoom::smooth), with y kept or [refitted](Zoom::fit_y).
    /// The camera and text stay fixed.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::prelude::*;
    /// let data = [(0.0, 2.0), (50.0, 9.0), (100.0, 5.0)].map(Point::from);
    /// let mut scene = Scene::new();
    /// let chart = scene.add(LineChart::new(data));
    /// scene.compile([chart.zoom().fit_y().to(40.0..60.0).over(ms(800))]);
    /// ```
    pub fn zoom(&self) -> Zoom {
        Zoom::new(self.view, &self.full, self.fit.clone())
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
            x: mut x_axis,
            y: mut y_axis,
        } = self;
        x_axis.resolve_side(Side::Bottom);
        y_axis.resolve_side(Side::Left);
        let (initial, full, fit) =
            config.prepare_view(&x_axis, &y_axis);
        let view = initial.clone().register(scene);
        config.register_controls(
            scene,
            view,
            [x_axis.domain.take(), y_axis.domain.take()],
        );
        let (x, y) = (x_axis.scale.clone(), y_axis.scale.clone());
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
            plot_edge: config.plot_edge,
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
        // Tips sit above every line, clipped to the same rectangle grown
        // by how far they reach: whole while their point is inside it,
        // gone once it is that far outside.
        let reach = config
            .series
            .iter()
            .map(LineSeries::tip_reach)
            .fold(0.0, f64::max);
        let tips = (reach > 0.0).then(|| {
            let layer = scene.add_to(
                root,
                Group::new().clip(computed(
                    (&plot, view.reveal()),
                    move |(p, end)| {
                        Rect::new(
                            xr.0 - reach,
                            yr.0 - reach,
                            p.x().map(end).clamp(xr.0, xr.1) + reach,
                            yr.1 + reach,
                        )
                    },
                )),
            );
            (layer, computed(view.reveal(), std::convert::identity))
        });
        let mut series = Vec::with_capacity(config.series.len());
        for description in config.series {
            series.push(description.insert(
                scene,
                layer,
                tips.as_ref().map(|(layer, reveal)| {
                    series::TipLayer {
                        layer: *layer,
                        reveal,
                    }
                }),
                &marks,
                &initial_y,
            ));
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
    /// The first view, the data's x range, and how y fits.
    ///
    /// # Panics
    ///
    /// If the chart fits y and its y axis has a set domain, or the first
    /// view shows no data above the y axis's automatic start.
    #[track_caller]
    fn prepare_view<X: PlotScale, Y: PlotScale>(
        &self,
        x_axis: &ChartAxis<X, M>,
        y_axis: &ChartAxis<Y, M>,
    ) -> (ChartView, Range<f64>, FitData) {
        let fixed_y =
            y_axis.domain.as_ref().and_then(Input::as_fixed);
        assert!(
            !self.fit_y || y_axis.domain.is_none(),
            "choose fitted y or a set y domain"
        );
        let first = self.series[0].samples.points()[0];
        let data = self
            .series
            .iter()
            .flat_map(|s| s.samples.points().iter())
            .fold(Rect::from_points(first, first), |bounds, p| {
                bounds.union_pt(*p)
            });
        // Filled areas reach their baselines.
        let data = self.series.iter().filter(|s| s.has_area()).fold(
            data,
            |bounds, s| {
                bounds.union_pt(Point::new(data.x0, s.baseline))
            },
        );
        let full = expanded(data.x0, data.x1);
        let (width, height) = (self.size.width, self.size.height);
        let x = x_axis
            .domain
            .as_ref()
            .and_then(Input::as_fixed)
            .cloned()
            .unwrap_or_else(|| {
                x_axis.automatic(data.x0, data.x1, width)
            });
        let round = y_axis.end_on_ticks.then(|| {
            let (scale, count) =
                (y_axis.scale.clone(), y_axis.tick_count(height));
            TickRounding(Arc::new(move |range| {
                scale.end_on_ticks(range, count)
            }))
        });
        let fit = FitData::new(
            y_axis.unrounded(data.y0, data.y1).start,
            y_axis.padding,
            round,
            self.series.iter().map(|s| s.samples.clone()).collect(),
        );
        let y = match fixed_y {
            Some(domain) => domain.clone(),
            None if self.fit_y => fit.y(&x).expect(
                "the first view must show data above the y axis's start",
            ),
            None => y_axis.automatic(data.y0, data.y1, height),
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
        domains: [Option<Input<M, Range<f64>>>; 2],
    ) {
        let [x, y] = domains;
        for (property, input) in
            [(view.x_domain(), x), (view.y_domain(), y)]
        {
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
