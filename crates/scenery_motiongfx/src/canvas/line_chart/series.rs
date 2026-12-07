//! Series data and appearance, materialised as ordinary paths.
use crate::canvas::{
    AnimatedPlot, Color, Gradient, Group, Handle, LegendEntry,
    Model2d, Path, Point, scale::PlotScale,
};
use scenery_chart::{Curve, Series};
use std::sync::Arc;
/// One ordered line and its optional filled area, sharing immutable point data.
#[derive(Clone, Debug)]
#[must_use]
pub struct LineSeries {
    pub(super) points: Arc<[Point]>,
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

/// The ordinary scene objects representing one series; identity is its handles.
#[derive(Clone, Debug)]
pub struct LineSeriesHandle {
    /// The data line, available for independent styling and animation.
    pub line: Handle<Path>,
    /// The filled area, only allocated when configured.
    pub area: Option<Handle<Path>>,
    /// Metadata for generated or custom legends.
    pub legend: LegendEntry,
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
                .area(self.points.clone(), self.baseline, self.curve)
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
        let line = scene.add_to(
            layer,
            marks
                .line(self.points, self.curve)
                .stroke(self.stroke, self.width),
        );
        LineSeriesHandle {
            line,
            area,
            legend: LegendEntry::line(
                self.name,
                self.stroke,
                self.width,
            ),
        }
    }
}
