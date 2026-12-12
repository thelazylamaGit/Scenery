//! Series data and appearance, materialised as ordinary paths.
use crate::canvas::{
    AnimatedPlot, Chevron, Circle, Color, Gradient, Group, Handle,
    LegendEntry, Model2d, NodeId, Path, Point, Rect, Spawn, Tip,
    Triangle, animated_chart::SeriesTips, scale::PlotScale,
};
use crate::canvas::{Transform, node::fields};
use crate::{Computed, Target, World};
use kurbo::BezPath;
use scenery_2d::TipShape;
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
    tips: [Option<Tip>; 2],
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
            tips: [None, None],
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
    /// Draw `tip` at the data's start, in the line's colour, pointing back
    /// along it.
    ///
    /// Tips stay joined to the line as the view moves. A tip is whole
    /// while its point is inside the plot, even on the edge, and shrinks
    /// out with the line as it leaves. It is drawn over its own line.
    pub fn start_tip(mut self, tip: Tip) -> Self {
        self.tips[0] = Some(tip);
        self
    }
    /// Draw `tip` at the line's revealed end, which it follows as the
    /// chart reveals; see [`start_tip`](Self::start_tip).
    pub fn end_tip(mut self, tip: Tip) -> Self {
        self.tips[1] = Some(tip);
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
    /// The tips at the line's start and end, only allocated when
    /// configured.
    pub tips: [Option<SeriesTip>; 2],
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

/// A series' tip: a circle, triangle or chevron that the chart keeps on
/// the line's end, turned along it. Animate how it looks; where it is and
/// which way it faces are the chart's.
///
/// Objects added under it, such as a ring for a ripple, move and turn
/// with it.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::prelude::*;
///
/// let data = [(0.0, 2.0), (10.0, 5.0)].map(Point::from);
/// let mut scene = Scene::new();
/// let chart = scene.add(LineChart::new(
///     LineSeries::new(data).end_tip(Tip::circle(4.0)),
/// ));
/// let tip = chart.series[0].tips[1].expect("the series has an end tip");
/// // A ring on the tip that grows and fades: a ripple.
/// let ring = scene.add_to(
///     tip,
///     Circle::new(4.0).fill(Color::TRANSPARENT).stroke(Color::WHITE, 1.5),
/// );
/// scene.compile([all([
///     tip.scale().to(1.5).over(ms(200)),
///     ring.scale().to(3.0).over(ms(600)),
///     ring.opacity().to(0.0).over(ms(600)),
/// ])]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SeriesTip {
    id: NodeId,
}

impl SeriesTip {
    /// The tip's ID in the world.
    #[must_use]
    pub fn id(self) -> NodeId {
        self.id
    }
    /// Its uniform scale; 1 is the size it was built with.
    pub fn scale(
        self,
    ) -> Target<NodeId, Transform, f64, fields::scale::Marker> {
        Target::new(self.id)
    }
    /// 0 (invisible) to 1 (opaque); objects under it are multiplied by it.
    pub fn opacity(
        self,
    ) -> Target<NodeId, f64, f64, fields::opacity::Marker> {
        Target::new(self.id)
    }
    /// Whether the tip, and everything under it, is in the scene.
    pub fn active(
        self,
    ) -> Target<NodeId, bool, bool, fields::active::Marker> {
        Target::new(self.id)
    }
}

impl From<SeriesTip> for NodeId {
    fn from(tip: SeriesTip) -> Self {
        tip.id
    }
}

/// Where a tipped series goes: under `parent`, clipped around the plot
/// `bounds`, its line drawn up to `reveal`.
pub(super) struct TipLayer<'a, M: Model2d> {
    pub parent: Handle<Group>,
    pub bounds: Rect,
    pub reveal: &'a Computed<World<M>, f64>,
}

impl LineSeries {
    pub(super) fn has_area(&self) -> bool {
        self.fill.is_some() || self.gradient.is_some()
    }

    pub(super) fn has_tips(&self) -> bool {
        self.tips.iter().any(Option::is_some)
    }

    /// `tip`'s object, in `color` (a chevron `width` wide), added to
    /// `layer`.
    fn add_tip<M: Model2d>(
        scene: &mut crate::Scene<M>,
        layer: Handle<Group>,
        tip: Tip,
        color: Color,
        width: f64,
    ) -> NodeId {
        match tip.shape {
            TipShape::Circle => scene
                .add_to(
                    layer,
                    Spawn::<Circle>::object(
                        scenery_2d::Circle::new(tip.size).fill(color),
                    ),
                )
                .id()
                .into(),
            TipShape::Triangle { angle, radius } => scene
                .add_to(
                    layer,
                    Spawn::<Triangle>::object(
                        scenery_2d::Triangle::new(tip.size, angle)
                            .radius(radius)
                            .fill(color),
                    ),
                )
                .id()
                .into(),
            TipShape::Chevron { angle } => scene
                .add_to(
                    layer,
                    Spawn::<Chevron>::object(
                        scenery_2d::Chevron::new(tip.size, angle)
                            .stroke(color, width),
                    ),
                )
                .id()
                .into(),
        }
    }

    #[track_caller]
    pub(super) fn insert<X: PlotScale, Y: PlotScale, M: Model2d>(
        self,
        scene: &mut crate::Scene<M>,
        layer: Handle<Group>,
        tips: Option<TipLayer<'_, M>>,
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
        let mut ends = [None, None];
        let line = match tips {
            // The line and its tips share one clip, so they leave the plot
            // together; the tips draw over the line.
            Some(TipLayer {
                parent,
                bounds,
                reveal,
            }) if self.tips.iter().any(Option::is_some) => {
                let group =
                    scene.add_to(parent, Group::new().clip(bounds));
                let line = scene.add_to(
                    group,
                    Path::from_bez_path(BezPath::new())
                        .stroke(self.stroke, self.width),
                );
                ends = self.tips.map(|tip| {
                    tip.map(|tip| {
                        Self::add_tip(
                            scene,
                            group,
                            tip,
                            self.stroke,
                            self.width,
                        )
                    })
                });
                let reaches = self.tips.map(|tip| {
                    tip.map(|tip| tip.reach() + self.width / 2.0)
                });
                marks.bind_tipped_line(
                    scene,
                    line,
                    self.samples.clone().into(),
                    self.curve,
                    reveal.clone(),
                    SeriesTips {
                        group: group.id().into(),
                        bounds,
                        ends: [0, 1].map(|i| ends[i].zip(reaches[i])),
                        half_width: self.width / 2.0,
                    },
                );
                line
            }
            _ => scene.add_to(
                layer,
                marks
                    .line(self.samples.clone(), self.curve)
                    .stroke(self.stroke, self.width),
            ),
        };
        LineSeriesHandle {
            line,
            area,
            tips: ends.map(|end| end.map(|id| SeriesTip { id })),
            samples,
            legend: LegendEntry::line(
                self.name,
                self.stroke,
                self.width,
            ),
        }
    }
}
