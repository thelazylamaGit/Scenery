//! Series data and appearance, materialised as ordinary paths.
use crate::canvas::{
    AnimatedPlot, Color, Gradient, Group, Handle, LegendEntry,
    Model2d, Path, Point, scale::PlotScale,
};
use scenery_chart::{Curve, SeriesSampler};
use std::sync::Arc;
/// One ordered line and its optional filled area, sharing immutable point data.
#[derive(Clone, Debug)]
#[must_use]
pub struct LineSeries {
    pub(super) samples: SeriesSampler,
    name: Arc<str>,
    stroke: Color,
    width: f64,
    fill: Option<Color>,
    gradient: Option<Gradient>,
    pub(super) baseline: f64,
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
        let samples = SeriesSampler::new(points);
        Self {
            samples,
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
        self.samples.points()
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

/// One series or several, accepted by [`LineChart::new`](super::LineChart::new).
///
/// Implemented for a [`LineSeries`], arrays and vectors of them, and raw
/// point data, which becomes one series with default styling. Collect an
/// iterator of series into a `Vec` to pass it.
pub trait IntoLineSeries {
    /// The series in drawing and legend order.
    fn into_line_series(self) -> Vec<LineSeries>;
}
impl IntoLineSeries for LineSeries {
    fn into_line_series(self) -> Vec<LineSeries> {
        vec![self]
    }
}
impl<const N: usize> IntoLineSeries for [LineSeries; N] {
    fn into_line_series(self) -> Vec<LineSeries> {
        self.into()
    }
}
impl IntoLineSeries for Vec<LineSeries> {
    fn into_line_series(self) -> Vec<LineSeries> {
        self
    }
}
impl IntoLineSeries for Arc<[Point]> {
    #[track_caller]
    fn into_line_series(self) -> Vec<LineSeries> {
        vec![LineSeries::new(self)]
    }
}
impl IntoLineSeries for Vec<Point> {
    #[track_caller]
    fn into_line_series(self) -> Vec<LineSeries> {
        vec![LineSeries::new(self)]
    }
}
impl<const N: usize> IntoLineSeries for [Point; N] {
    #[track_caller]
    fn into_line_series(self) -> Vec<LineSeries> {
        vec![LineSeries::new(Arc::<[Point]>::from(self))]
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
    pub legend: LegendEntry,
    pub(super) samples: SeriesSampler,
}

impl LineSeriesHandle {
    /// A retained source of the piecewise-linear data point at `x`.
    ///
    /// Shares the validated observations and clamps queries to their ends.
    /// This samples the data linearly, independently of decorative spline
    /// interpolation used to draw the series.
    ///
    /// # Panics
    /// When sampled, if `x` produces a nonfinite value.
    pub fn point_at<M: Model2d>(
        &self,
        x: impl Into<crate::Input<M, f64>>,
    ) -> crate::Computed<crate::World<M>, Point> {
        let samples = self.samples.clone();
        crate::computed(x.into(), move |x| {
            samples
                .point_at(x)
                .expect("series point queries must be finite")
        })
    }
}

impl LineSeries {
    pub(super) fn has_area(&self) -> bool {
        self.fill.is_some() || self.gradient.is_some()
    }

    #[track_caller]
    pub(super) fn insert<X: PlotScale, Y: PlotScale, M: Model2d>(
        self,
        scene: &mut crate::Scene<M>,
        layer: Handle<Group>,
        marks: &AnimatedPlot<X, Y, M>,
        y: &Y,
    ) -> LineSeriesHandle {
        let area = if self.has_area() {
            assert!(
                y.map(self.baseline).is_finite(),
                "area baseline is outside the y scale"
            );
            let mut area = marks
                .area(self.samples.clone(), self.baseline, self.curve)
                .stroke(Color::TRANSPARENT, 0.0);
            if let Some(fill) = self.fill {
                area = area.fill(fill);
            }
            if let Some(gradient) = self.gradient {
                area = area.gradient(gradient);
            }
            Some(scene.add_to(layer, area))
        } else {
            None
        };
        let samples = self.samples.clone();
        let line = scene.add_to(
            layer,
            marks
                .line(self.samples, self.curve)
                .stroke(self.stroke, self.width),
        );
        LineSeriesHandle {
            line,
            area,
            samples,
            legend: LegendEntry::line(
                self.name,
                self.stroke,
                self.width,
            ),
        }
    }
}
