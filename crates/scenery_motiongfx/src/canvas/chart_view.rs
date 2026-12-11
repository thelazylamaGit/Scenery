//! View domains and contextual transitions driven by the existing timeline.

use super::{Model2d, Point};
use crate::animate::sealed::Build;
use crate::animation::Change;
use crate::{
    Animation, BindingPlan, CompileContext, Property, ReturnKey,
    SignalId, Source, Step, Timing, lower_prepared_return,
};
use motiongfx::prelude::{
    Interpolation, SubjectSource, ThreadSafe, TrackFragment,
};
use scenery_chart::{Series, ZoomPath, fit_price_ceiling};
use std::{error::Error, fmt, ops::Range, sync::Arc};

/// Interpolation marker for numeric domain-range sources.
#[doc(hidden)]
#[derive(Debug)]
pub enum RangeInterp {}
impl Interpolation<RangeInterp> for Range<f64> {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t.clamp(0.0, 1.0));
        (a.start * (1.0 - t) + b.start * t)
            ..(a.end * (1.0 - t) + b.end * t)
    }
}

#[track_caller]
pub(super) fn validate_range(range: &Range<f64>) {
    assert!(
        range.start.is_finite()
            && range.end.is_finite()
            && range.start < range.end,
        "domain bounds must be finite and increasing, got {range:?}"
    );
}
fn bounds(range: &Range<f64>) -> (f64, f64) {
    (range.start, range.end)
}
fn is_valid(range: &Range<f64>) -> bool {
    range.start.is_finite()
        && range.end.is_finite()
        && range.start < range.end
}

/// The visible data bounds of a plot, independent of its scene transform.
#[derive(Clone, Debug)]
pub struct ChartView {
    pub(crate) x: Range<f64>,
    pub(crate) y: Range<f64>,
    pub(super) transition: Option<Arc<dyn ViewTransition>>,
}

impl PartialEq for ChartView {
    fn eq(&self, other: &Self) -> bool {
        self.x == other.x
            && self.y == other.y
            && match (&self.transition, &other.transition) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl ChartView {
    /// A view over the supplied horizontal and vertical domains.
    ///
    /// # Panics
    /// If numeric ranges are not finite and strictly increasing.
    pub fn new(x: Range<f64>, y: Range<f64>) -> Self {
        validate_range(&x);
        validate_range(&y);
        Self {
            x,
            y,
            transition: None,
        }
    }
    /// The visible horizontal domain.
    pub fn x_domain(&self) -> Range<f64> {
        self.x.clone()
    }
    /// The visible vertical domain.
    pub fn y_domain(&self) -> Range<f64> {
        self.y.clone()
    }

    /// Register view domains for a custom chart component, without creating nodes.
    ///
    /// Build marks from the returned properties using ordinary sources and scales.
    ///
    /// ```
    /// use scenery_motiongfx::canvas::{ChartView, prelude::*};
    /// let mut scene = Scene::new();
    /// let view = ChartView::new(0.0..100.0, 0.0..10.0).register(&mut scene);
    /// scene.compile([view.zoom().to(20.0..40.0)]);
    /// ```
    pub fn register<M: Model2d>(
        self,
        scene: &mut crate::Scene<M>,
    ) -> ChartViewHandle {
        let state = crate::Signal::with_interp(
            self,
            crate::Interp::Smooth(interpolate_view),
        );
        ChartViewHandle {
            property: scene.register_signal(&state),
        }
    }
}

pub(crate) fn interpolate_view(
    a: &ChartView,
    b: &ChartView,
    t: f32,
) -> ChartView {
    let p = f64::from(t).clamp(0.0, 1.0);
    if let Some(plan) = &b.transition
        && plan.start().x == a.x
        && plan.start().y == a.y
    {
        return plan.at(p);
    }
    if let Some(plan) = &a.transition
        && plan.start().x == b.x
        && plan.start().y == b.y
    {
        return plan.at(1.0 - p);
    }
    ChartView::new(
        Range::interp(&a.x, &b.x, t),
        Range::interp(&a.y, &b.y, t),
    )
}

/// One prepared transition; its immutable plan also reproduces backward samples.
pub(super) trait ViewTransition:
    std::fmt::Debug + Send + Sync
{
    fn start(&self) -> &ChartView;
    fn at(&self, progress: f64) -> ChartView;
}

#[track_caller]
pub(super) fn validate_fit(baseline: f64, headroom: f64) {
    assert!(
        baseline.is_finite()
            && headroom.is_finite()
            && headroom >= 0.0,
        "fitting needs a finite baseline and nonnegative headroom"
    );
}

/// Animatable domains of one chart; changing these does not scale its labels.
#[derive(Clone, Copy, Debug)]
pub struct ChartViewHandle {
    pub(crate) property: Property<SignalId, ChartView, ChartView>,
}
impl ChartViewHandle {
    /// The horizontal domain as an ordinary numeric range.
    pub fn x_domain(
        self,
    ) -> Property<SignalId, ChartView, Range<f64>> {
        Property::new(self.property.id, motiongfx::path!(ChartView.x))
    }
    /// The vertical domain as an ordinary numeric range.
    pub fn y_domain(
        self,
    ) -> Property<SignalId, ChartView, Range<f64>> {
        Property::new(self.property.id, motiongfx::path!(ChartView.y))
    }
    /// A source of both domains, for custom plot parts or linked views.
    pub fn domains(self) -> Property<SignalId, ChartView, ChartView> {
        self.property
    }

    /// The x domain, to animate along a contextual zoom that keeps the y
    /// domain; see [`Zoom`]. Not bounded to any data: a pan can pull
    /// back as far as its curvature takes it.
    pub fn zoom(self) -> Zoom {
        Zoom::new(self, None, None)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FitData {
    pub(crate) baseline: f64,
    pub(crate) headroom: f64,
    // Shift once at construction, not during baking or sampling.
    pub(crate) points: Arc<[Point]>,
}

impl FitData {
    /// The y domain fitted to the data visible over `x`, if any.
    fn y(&self, x: &Range<f64>) -> Option<Range<f64>> {
        let (_, high) =
            Series::new(&self.points).extent(bounds(x))?;
        let height = (high - self.baseline) * (1.0 + self.headroom);
        (height.is_finite() && height > 0.0)
            .then_some(self.baseline..(self.baseline + height))
    }
}

/// A chart's x domain, animated along a contextual zoom: a pan pulls back
/// to show context, then closes in on its target, like D3's `zoom`.
///
/// Get one from [`LineChartHandle::zoom`](super::LineChartHandle::zoom)
/// or [`ChartViewHandle::zoom`], adjust its path with
/// [`curvature`](Self::curvature) or [`unbounded`](Self::unbounded), then
/// animate it like any value: `.to(..)`, `.to_with(..)`, `.from(..)` or
/// `.set(..)`, timed with `.over(..)`, `.ease(..)` or a spring. Each zoom
/// starts from the view at its start in the timeline; its path is worked
/// out once while compiling. It is also a source of the x domain, and
/// `scene.bind(..)` takes it as the x domain.
///
/// A chart's zoom stays over its data and fits y if the chart was built
/// with `fit_y`; a view's zoom keeps y and has no bounds.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::prelude::*;
/// let data = [(0.0, 2.0), (50.0, 9.0), (100.0, 5.0)].map(Point::from);
/// let mut scene = Scene::new();
/// let chart = scene.add(LineChart::new(data));
/// scene.compile([
///     chart.zoom().to(40.0..60.0).over(ms(800)),
///     chart.zoom().curvature(0.0).to(0.0..100.0).over(ms(800)),
/// ]);
/// ```
#[derive(Clone, Debug)]
#[must_use = "a zoom does nothing until it is animated"]
pub struct Zoom {
    view: ChartViewHandle,
    curvature: f64,
    /// The data's x range, which the path stays over.
    bounds: Option<(f64, f64)>,
    fit: Option<FitData>,
}

impl Zoom {
    pub(crate) fn new(
        view: ChartViewHandle,
        bounds: Option<Range<f64>>,
        fit: Option<FitData>,
    ) -> Self {
        Self {
            view,
            curvature: ZoomPath::DEFAULT_CURVATURE,
            bounds: bounds.as_ref().map(self::bounds),
            fit,
        }
    }

    /// How far a pan pulls back to show context: D3's `rho`, √2 by
    /// default. Zero pans directly, changing the width geometrically.
    /// A bounded zoom uses less if that keeps it over the data.
    ///
    /// # Panics
    ///
    /// If `rho` is negative or not finite.
    #[track_caller]
    pub fn curvature(mut self, rho: f64) -> Self {
        assert!(
            rho.is_finite() && rho >= 0.0,
            "zoom curvature must be finite and nonnegative, got {rho}"
        );
        self.curvature = rho;
        self
    }

    /// Let the path pull back past the chart's data, keeping its full
    /// curvature.
    pub fn unbounded(mut self) -> Self {
        self.bounds = None;
        self
    }

    /// The zoom from `start` to `end`.
    fn path(
        &self,
        start: &Range<f64>,
        end: &Range<f64>,
    ) -> Result<ZoomPath, InvalidZoom> {
        if !is_valid(start) || !is_valid(end) {
            return Err(InvalidZoom {
                start: start.clone(),
                end: end.clone(),
            });
        }
        let path = ZoomPath::new(bounds(start), bounds(end))
            .curvature(self.curvature);
        Ok(match self.bounds {
            Some(data) => path.within(data),
            None => path,
        })
    }

    /// The x domain along the zoom from `start` to `end`.
    fn domain_path(
        &self,
        start: &Range<f64>,
        end: &Range<f64>,
    ) -> Result<impl Fn(f32) -> Range<f64> + use<>, InvalidZoom> {
        let path = self.path(start, end)?;
        Ok(move |progress: f32| {
            let (start, end) = path.at(f64::from(progress));
            start..end
        })
    }

    /// The view along the zoom from `start` to `end`, with y fitted to
    /// the data visible along the way. The fit's ends scale smoothly to
    /// the views' own y domains, so neither end jumps.
    fn fitted_path(
        &self,
        fit: &FitData,
        start: &ChartView,
        end: &ChartView,
    ) -> Result<
        impl Fn(f32) -> ChartView + use<>,
        Box<dyn Error + Send + Sync>,
    > {
        let path = self.path(&start.x, &end.x)?;
        let ceiling = fit_price_ceiling(
            &Series::new(&fit.points),
            &path,
            fit.headroom,
        )
        .ok_or_else(|| ChartFitError {
            range: end.x.clone(),
        })?;
        let height = |y: &Range<f64>| y.end - y.start;
        let from = height(&start.y) / ceiling.at(0.0);
        let to = height(&end.y) / ceiling.at(1.0);
        let bottoms = (start.y.start, end.y.start);
        Ok(move |progress: f32| {
            let p = f64::from(progress);
            let (left, right) = path.at(p);
            let bottom = bottoms.0 + (bottoms.1 - bottoms.0) * p;
            let height =
                ceiling.at(p) * from.powf(1.0 - p) * to.powf(p);
            ChartView {
                x: left..right,
                y: bottom..(bottom + height),
                transition: None,
            }
        })
    }
}

impl<M: Model2d> Build<M> for Zoom {
    type Value = Range<f64>;

    #[track_caller]
    fn build<A>(self, change: Change<Range<f64>, A>) -> Animation<M>
    where
        A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
    {
        if let Change::To(domain) | Change::From(domain) = &change {
            validate_range(domain);
        }
        Animation::from_step(ZoomStep { zoom: self, change })
    }
}

/// Reads the x domain.
impl<W> Source<W> for Zoom
where
    W: SubjectSource<SignalId, ChartView>,
{
    type Value = Range<f64>;
    type Prepared = Property<SignalId, ChartView, Range<f64>>;
    type Owned = Property<SignalId, ChartView, Range<f64>>;
    fn owned(&self) -> Self::Owned {
        self.view.x_domain()
    }
    fn register(
        &self,
        _: &mut W,
        _: &mut BindingPlan<W>,
    ) -> Self::Prepared {
        self.view.x_domain()
    }
}

/// The x domain, so `scene.bind(..)` can drive it.
impl From<Zoom> for Property<SignalId, ChartView, Range<f64>> {
    fn from(zoom: Zoom) -> Self {
        zoom.view.x_domain()
    }
}

/// A zoom's domains were not finite and increasing.
#[derive(Debug)]
struct InvalidZoom {
    start: Range<f64>,
    end: Range<f64>,
}
impl fmt::Display for InvalidZoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "zoom from {:?} to {:?} needs finite, increasing domains",
            self.start, self.end
        )
    }
}
impl Error for InvalidZoom {}

/// One zoom: a change of the x domain, or of the whole view when y is
/// fitted.
struct ZoomStep<A> {
    zoom: Zoom,
    change: Change<Range<f64>, A>,
}

impl<A> ZoomStep<A>
where
    A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
{
    /// The change of the whole view this zoom makes when y is fitted:
    /// to the target x, with y fitted to the data there.
    fn fitted_change(
        &self,
        fit: &FitData,
    ) -> Change<
        ChartView,
        impl Fn(&ChartView) -> ChartView + Clone + ThreadSafe + use<A>,
    > {
        // A target with no data to fit keeps y; preparing the path
        // reports it.
        let view = |fit: &FitData, x: Range<f64>, y: &Range<f64>| {
            ChartView {
                y: fit.y(&x).unwrap_or_else(|| y.clone()),
                x,
                transition: None,
            }
        };
        let target = {
            let (fit, change) = (fit.clone(), self.change.clone());
            move |start: &ChartView| {
                let x = match &change {
                    Change::With(calculate) => calculate(&start.x),
                    Change::To(x) | Change::From(x) => x.clone(),
                };
                view(&fit, x, &start.y)
            }
        };
        match &self.change {
            Change::From(x) => Change::From(view(
                fit,
                x.clone(),
                &(fit.baseline..fit.baseline + 1.0),
            )),
            _ => Change::With(target),
        }
    }
}

impl<M, A> Step<M> for ZoomStep<A>
where
    M: Model2d,
    A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let zoom = self.zoom.clone();
        match &self.zoom.fit {
            None => self.change.lower_prepared(
                context,
                self.zoom.view.x_domain(),
                move |start: &Range<f64>, end: &Range<f64>| {
                    zoom.domain_path(start, end)
                },
                timing,
            ),
            Some(fit) => self.fitted_change(fit).lower_prepared(
                context,
                self.zoom.view.property,
                move |start: &ChartView, end: &ChartView| {
                    let fit =
                        zoom.fit.as_ref().expect("a fitted zoom");
                    zoom.fitted_path(fit, start, end)
                },
                timing,
            ),
        }
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        Some(match self.zoom.fit {
            None => ReturnKey::of(self.zoom.view.x_domain()),
            Some(_) => ReturnKey::of(self.zoom.view.property),
        })
    }

    /// A return zooms back along its own path.
    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let zoom = self.zoom.clone();
        match &self.zoom.fit {
            None => lower_prepared_return(
                context,
                self.zoom.view.x_domain(),
                move |start: &Range<f64>, end: &Range<f64>| {
                    zoom.domain_path(start, end)
                },
                timing,
            ),
            Some(_) => lower_prepared_return(
                context,
                self.zoom.view.property,
                move |start: &ChartView, end: &ChartView| {
                    let fit =
                        zoom.fit.as_ref().expect("a fitted zoom");
                    zoom.fitted_path(fit, start, end)
                },
                timing,
            ),
        }
    }
}

/// A contextual vertical fit could not cover the requested path with finite data.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartFitError {
    range: Range<f64>,
}
impl ChartFitError {
    /// The destination range for which preparation failed.
    pub fn range(&self) -> Range<f64> {
        self.range.clone()
    }
}
impl std::fmt::Display for ChartFitError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(
            f,
            "zoom to {:?} needs finite positive data coverage throughout its path",
            self.range
        )
    }
}
impl std::error::Error for ChartFitError {}
/// A UTC date at midnight, represented in the chart's Unix milliseconds.
///
/// # Panics
/// If `value` is not a valid ISO calendar date or cannot be represented in UTC.
#[cfg(feature = "time")]
#[track_caller]
pub fn date(value: &str) -> f64 {
    use scenery_chart::jiff::{civil::Date, tz::Offset};
    let date: Date = value
        .parse()
        .expect("chart date must be an ISO calendar date");
    Offset::UTC
        .to_timestamp(date.at(0, 0, 0, 0))
        .expect("chart date must be representable in UTC")
        .as_millisecond() as f64
}

/// An increasing UTC date domain, with midnight at each endpoint.
///
/// # Panics
/// If either date is invalid or the endpoints are not strictly increasing.
#[cfg(feature = "time")]
#[track_caller]
pub fn dates(start: &str, end: &str) -> Range<f64> {
    let range = date(start)..date(end);
    validate_range(&range);
    range
}
