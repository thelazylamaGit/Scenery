//! View domains and the zooms that change them along the timeline.

use super::{Model2d, Point};
use crate::animate::sealed::Build;
use crate::animation::Change;
use crate::{
    Animation, CompileContext, Property, ReturnKey, SignalId, Step,
    Timing, lower_prepared_return,
};
use motiongfx::prelude::{Interpolation, ThreadSafe, TrackFragment};
use scenery_chart::{PriceCeiling, Series, SeriesSampler, ZoomPath};
use std::sync::{Arc, OnceLock};
use std::{error::Error, fmt, ops::Range};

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

/// A domain moving as a direct zoom: about the point both ends show at
/// the same place, with the scale changing at a steady rate, so a shared
/// edge stays still. Between domains of one width it is a straight pan.
/// Ends that aren't domains move in straight lines.
fn zoom_range(a: &Range<f64>, b: &Range<f64>, t: f32) -> Range<f64> {
    if !is_valid(a) || !is_valid(b) {
        return Range::interp(a, b, t);
    }
    let (start, end) =
        ZoomPath::direct(bounds(a), bounds(b)).at(f64::from(t));
    start..end
}

/// The visible data bounds of a plot, independent of its scene transform,
/// and how far along x its data is revealed.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartView {
    pub(crate) domains: Domains,
    /// The last revealed data x: a line chart draws its data up to here.
    /// Kept with the domains so a follow changes both as one value.
    pub(crate) reveal: f64,
}

/// A view's x and y domains, which a fitted zoom changes together.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Domains {
    pub(crate) x: Range<f64>,
    pub(crate) y: Range<f64>,
}

/// Each domain moves as a direct zoom.
impl Interpolation<RangeInterp> for Domains {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            x: zoom_range(&a.x, &b.x, t),
            y: zoom_range(&a.y, &b.y, t),
        }
    }
}

impl ChartView {
    /// A view over the supplied horizontal and vertical domains, with its
    /// data revealed to the end of `x`.
    ///
    /// # Panics
    /// If numeric ranges are not finite and strictly increasing.
    pub fn new(x: Range<f64>, y: Range<f64>) -> Self {
        validate_range(&x);
        validate_range(&y);
        Self {
            reveal: x.end,
            domains: Domains { x, y },
        }
    }
    /// The visible horizontal domain.
    pub fn x_domain(&self) -> Range<f64> {
        self.domains.x.clone()
    }
    /// The visible vertical domain.
    pub fn y_domain(&self) -> Range<f64> {
        self.domains.y.clone()
    }

    /// Register view domains for a custom chart component, without creating nodes.
    ///
    /// Build marks from the returned properties using ordinary sources and scales.
    ///
    /// ```
    /// use scenery_motiongfx::canvas::{ChartView, prelude::*};
    /// let mut scene = Scene::new();
    /// let view = ChartView::new(0.0..100.0, 0.0..10.0).register(&mut scene);
    /// scene.compile([view.x_domain().to(20.0..40.0)]);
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

/// Domains move as direct zooms and the reveal linearly; zooms and
/// follows give their own paths.
fn interpolate_view(
    a: &ChartView,
    b: &ChartView,
    t: f32,
) -> ChartView {
    ChartView {
        domains: Domains::interp(&a.domains, &b.domains, t),
        reveal: f64::interp(&a.reveal, &b.reveal, t),
    }
}

/// A chart's view: its x and y domains, which act as its camera, and how
/// far its data is revealed. Changing them doesn't scale labels or
/// strokes.
#[derive(Clone, Copy, Debug)]
pub struct ChartViewHandle {
    pub(crate) property: Property<SignalId, ChartView, ChartView>,
}
impl ChartViewHandle {
    /// The horizontal domain: read it, bind it, or animate it. An
    /// animation moves it as a direct zoom: about the point both domains
    /// show at the same place, with the scale changing at a steady rate,
    /// so an edge they share stays still; between domains of one width it
    /// pans at a steady speed. For a path that pulls back to show context,
    /// use [`smooth`](Property::smooth).
    pub fn x_domain(
        self,
    ) -> Property<SignalId, ChartView, Range<f64>> {
        Property::with_interp(
            self.property.id(),
            motiongfx::path!(ChartView.domains.x),
            zoom_range,
        )
    }
    /// The vertical domain, animated as [`x_domain`](Self::x_domain) is.
    pub fn y_domain(
        self,
    ) -> Property<SignalId, ChartView, Range<f64>> {
        Property::with_interp(
            self.property.id(),
            motiongfx::path!(ChartView.domains.y),
            zoom_range,
        )
    }
    /// A source of both domains, for custom plot parts or linked views.
    pub fn domains(self) -> Property<SignalId, ChartView, ChartView> {
        self.property
    }
    /// Both domains, without the reveal: what fitted zooms change.
    pub(crate) fn xy(self) -> Property<SignalId, ChartView, Domains> {
        Property::new(
            self.property.id(),
            motiongfx::path!(ChartView.domains),
        )
    }
    /// The last revealed data x.
    pub(crate) fn reveal(self) -> Property<SignalId, ChartView, f64> {
        Property::new(
            self.property.id(),
            motiongfx::path!(ChartView.reveal),
        )
    }
}

/// A chart view's domain, from [`ChartViewHandle::x_domain`] or
/// [`ChartViewHandle::y_domain`].
impl Property<SignalId, ChartView, Range<f64>> {
    /// This domain, to animate along a smooth zoom: a van Wijk–Nuij path,
    /// as D3's `interpolateZoom`, which pulls back mid-way to show where
    /// it's going. Suits a jump to a distant part of the data; for a zoom
    /// within the current view, animate the domain directly.
    ///
    /// # Examples
    ///
    /// ```
    /// use motiongfx::prelude::ms;
    /// use scenery_motiongfx::canvas::{ChartView, prelude::*};
    /// let mut scene = Scene::new();
    /// let view = ChartView::new(0.0..10.0, 0.0..1.0).register(&mut scene);
    /// scene.compile([view.x_domain().smooth().to(90.0..100.0).over(ms(800))]);
    /// ```
    pub fn smooth(self) -> SmoothZoom {
        SmoothZoom {
            domain: self,
            curvature: ZoomPath::DEFAULT_CURVATURE,
            within: None,
        }
    }
}

/// One domain of a chart view, animated along a smooth zoom; see
/// [`smooth`](Property::smooth). Animate it like any value: `.to(..)`,
/// `.to_with(..)`, `.from(..)` or `.set(..)`, timed with `.over(..)`,
/// `.ease(..)` or a spring. Its path is worked out once while compiling,
/// from the domain at its start in the timeline.
///
/// It pulls back freely unless kept [`within`](Self::within) the data, as
/// a [`LineChart`](super::LineChart)'s zoom keeps itself.
#[derive(Clone, Copy, Debug)]
#[must_use = "a zoom does nothing until it is animated"]
pub struct SmoothZoom {
    domain: Property<SignalId, ChartView, Range<f64>>,
    curvature: f64,
    /// The range the path stays over, if any.
    within: Option<(f64, f64)>,
}

impl SmoothZoom {
    /// How far the path pulls back: D3's `rho`, √2 by default. Zero is a
    /// direct zoom.
    ///
    /// # Panics
    ///
    /// If `rho` is negative or not finite.
    #[track_caller]
    pub fn curvature(mut self, rho: f64) -> Self {
        self.curvature = validate_curvature(rho);
        self
    }

    /// Keep the path over `range`, such as the data's x range, with less
    /// curvature where pulling back would show past it, as a
    /// [`LineChart`](super::LineChart)'s zoom does over its data.
    ///
    /// # Panics
    ///
    /// If `range` is not finite and increasing.
    #[track_caller]
    pub fn within(mut self, range: Range<f64>) -> Self {
        validate_range(&range);
        self.within = Some(bounds(&range));
        self
    }
}

impl<M: Model2d> Build<M> for SmoothZoom {
    type Value = Range<f64>;

    #[track_caller]
    fn build<A>(self, change: Change<Range<f64>, A>) -> Animation<M>
    where
        A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
    {
        DomainStep {
            domain: self.domain,
            curvature: Some(self.curvature),
            bounds: self.within,
            change,
        }
        .build()
    }
}

/// One domain's zoom, along its [`domain_path`].
struct DomainStep<A> {
    domain: Property<SignalId, ChartView, Range<f64>>,
    curvature: Option<f64>,
    bounds: Option<(f64, f64)>,
    change: Change<Range<f64>, A>,
}

impl<A> DomainStep<A>
where
    A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
{
    #[track_caller]
    fn build<M: Model2d>(self) -> Animation<M> {
        if let Change::To(domain) | Change::From(domain) =
            &self.change
        {
            validate_range(domain);
        }
        Animation::from_step(self)
    }
}

/// The domain along a zoom from `start` to `end`: direct without a
/// curvature, otherwise smooth, kept over `bounds` if given.
fn domain_path(
    start: &Range<f64>,
    end: &Range<f64>,
    curvature: Option<f64>,
    bounds: Option<(f64, f64)>,
) -> Result<impl Fn(f32) -> Range<f64> + use<>, InvalidZoom> {
    let path = zoom_path(start, end, curvature, bounds)?;
    Ok(move |progress: f32| {
        let (start, end) = path.at(f64::from(progress));
        start..end
    })
}

impl<M, A> Step<M> for DomainStep<A>
where
    M: Model2d,
    A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let (curvature, bounds) = (self.curvature, self.bounds);
        self.change.lower_prepared(
            context,
            self.domain,
            move |start: &Range<f64>, end: &Range<f64>| {
                domain_path(start, end, curvature, bounds)
            },
            timing,
        )
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        Some(ReturnKey::of(self.domain))
    }

    /// A return zooms back along its own path.
    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let (curvature, bounds) = (self.curvature, self.bounds);
        lower_prepared_return(
            context,
            self.domain,
            move |start: &Range<f64>, end: &Range<f64>| {
                domain_path(start, end, curvature, bounds)
            },
            timing,
        )
    }
}

/// Both domains of a view zooming together, each along its own
/// [`domain_path`]: a grid's zoom.
pub(super) struct ViewStep<A> {
    pub(super) view: ChartViewHandle,
    pub(super) curvature: Option<f64>,
    /// The ranges each path stays over, x then y, if any.
    pub(super) bounds: [Option<(f64, f64)>; 2],
    pub(super) change: Change<Domains, A>,
}

impl<A> ViewStep<A>
where
    A: Fn(&Domains) -> Domains + Clone + ThreadSafe,
{
    #[track_caller]
    pub(super) fn build<M: Model2d>(self) -> Animation<M> {
        if let Change::To(view) | Change::From(view) = &self.change {
            validate_range(&view.x);
            validate_range(&view.y);
        }
        Animation::from_step(self)
    }

    /// The domains along the zoom from `start` to `end`.
    fn path(
        curvature: Option<f64>,
        [x, y]: [Option<(f64, f64)>; 2],
    ) -> impl Fn(
        &Domains,
        &Domains,
    ) -> Result<DomainsPath, InvalidZoom>
    + Clone
    + ThreadSafe {
        move |start: &Domains, end: &Domains| {
            let xs = domain_path(&start.x, &end.x, curvature, x)?;
            let ys = domain_path(&start.y, &end.y, curvature, y)?;
            Ok(Box::new(move |progress: f32| Domains {
                x: xs(progress),
                y: ys(progress),
            }) as DomainsPath)
        }
    }
}

impl<M, A> Step<M> for ViewStep<A>
where
    M: Model2d,
    A: Fn(&Domains) -> Domains + Clone + ThreadSafe,
{
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        self.change.lower_prepared(
            context,
            self.view.xy(),
            Self::path(self.curvature, self.bounds),
            timing,
        )
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        Some(ReturnKey::of(self.view.xy()))
    }

    /// A return zooms back along its own path.
    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        lower_prepared_return(
            context,
            self.view.xy(),
            Self::path(self.curvature, self.bounds),
            timing,
        )
    }
}

#[track_caller]
pub(super) fn validate_curvature(rho: f64) -> f64 {
    assert!(
        rho.is_finite() && rho >= 0.0,
        "zoom curvature must be finite and nonnegative, got {rho}"
    );
    rho
}

/// The zoom from `start` to `end`: direct without a curvature, otherwise
/// smooth with it, kept within `data` if given.
fn zoom_path(
    start: &Range<f64>,
    end: &Range<f64>,
    curvature: Option<f64>,
    data: Option<(f64, f64)>,
) -> Result<ZoomPath, InvalidZoom> {
    if !is_valid(start) || !is_valid(end) {
        return Err(InvalidZoom {
            start: start.clone(),
            end: end.clone(),
        });
    }
    let (start, end) = (bounds(start), bounds(end));
    Ok(match (curvature, data) {
        (None, _) => ZoomPath::direct(start, end),
        (Some(rho), None) => ZoomPath::new(start, end).curvature(rho),
        (Some(rho), Some(data)) => {
            ZoomPath::new(start, end).curvature(rho).within(data)
        }
    })
}

/// How a chart fits y to its data: the rule its y axis's `include` and
/// `padding` set, and the data, shared by the chart's zooms and follows.
#[derive(Clone, Debug)]
pub(crate) struct FitData {
    /// The bottom of a fitted y domain: the y axis's automatic range over
    /// all the data starts here. Fitting moves only the top.
    pub(crate) baseline: f64,
    /// Room above the highest value, as a fraction of its height above
    /// the baseline.
    pub(crate) headroom: f64,
    /// Widens a fitted domain to end on ticks, if the y axis asks.
    pub(crate) round: Option<TickRounding>,
    envelope: Arc<Envelope>,
}

impl FitData {
    pub(crate) fn new(
        baseline: f64,
        headroom: f64,
        round: Option<TickRounding>,
        series: Vec<SeriesSampler>,
    ) -> Self {
        Self {
            baseline,
            headroom,
            round,
            envelope: Arc::new(Envelope {
                series,
                points: OnceLock::new(),
            }),
        }
    }

    /// The highest value at each x over all series, as heights above the
    /// baseline: worked out the first time anything fits.
    pub(crate) fn points(&self) -> &[Point] {
        self.envelope.points.get_or_init(|| {
            let series = &self.envelope.series;
            if series.len() == 1 && self.baseline == 0.0 {
                return series[0].clone().into();
            }
            let data: Vec<_> =
                series.iter().map(SeriesSampler::as_series).collect();
            let mut points = scenery_chart::upper_envelope(&data);
            for point in &mut points {
                point.y -= self.baseline;
            }
            points.into()
        })
    }

    /// The y domain fitted to the data visible over `x`, ending on ticks
    /// if the y axis asks; `None` if no data there is above the baseline.
    pub(crate) fn y(&self, x: &Range<f64>) -> Option<Range<f64>> {
        let (_, high) =
            Series::new(self.points()).extent(bounds(x))?;
        let height = high * (1.0 + self.headroom);
        if !height.is_finite() || height <= 0.0 {
            return None;
        }
        let fitted = self.baseline..(self.baseline + height);
        Some(match &self.round {
            Some(round) => (round.0)(fitted),
            None => fitted,
        })
    }
}

/// Each series' samples, and their upper envelope once fitted.
#[derive(Debug)]
struct Envelope {
    series: Vec<SeriesSampler>,
    points: OnceLock<Arc<[Point]>>,
}

/// Widens a domain to end on its axis's ticks.
#[derive(Clone)]
pub(crate) struct TickRounding(
    pub(crate) Arc<dyn Fn(Range<f64>) -> Range<f64> + Send + Sync>,
);
impl fmt::Debug for TickRounding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TickRounding")
    }
}

/// A line chart's x domain, animated as a zoom.
///
/// Get one from [`LineChartHandle::zoom`](super::LineChartHandle::zoom),
/// choose its path and whether y refits, then animate it like any value:
/// `.to(..)`, `.to_with(..)`, `.from(..)` or `.set(..)`, timed with
/// `.over(..)`, `.ease(..)` or a spring. Each zoom starts from the view at
/// its start in the timeline; its path is worked out once while
/// compiling.
///
/// By default the zoom is direct and y stays where it is:
///
/// - [`smooth`](Self::smooth) pulls back mid-way to show context, as
///   D3's zoom does, staying over the data unless
///   [`unbounded`](Self::unbounded);
/// - [`fit_y`](Self::fit_y) refits y to the data as x moves, keeping
///   everything in view in the plot, or [`fit_y_to`](Self::fit_y_to)
///   another [`FitY`].
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::ms;
/// use scenery_motiongfx::canvas::{FitY, prelude::*};
/// let data = [(0.0, 2.0), (50.0, 9.0), (100.0, 5.0)].map(Point::from);
/// let mut scene = Scene::new();
/// let chart = scene.add(LineChart::new(data));
/// scene.compile([
///     chart.zoom().fit_y().to(40.0..60.0).over(ms(800)),
///     chart.zoom().fit_y_to(FitY::Arriving).to(0.0..20.0).over(ms(800)),
///     chart.zoom().smooth().to(0.0..100.0).over(ms(800)),
/// ]);
/// ```
#[derive(Clone, Debug)]
#[must_use = "a zoom does nothing until it is animated"]
pub struct Zoom {
    view: ChartViewHandle,
    /// `None` for a direct zoom.
    curvature: Option<f64>,
    /// The data's x range, which a smooth path stays over.
    bounds: Option<(f64, f64)>,
    fit: FitData,
    /// `None` to keep y.
    fit_y: Option<FitY>,
}

/// How a [`Zoom`] refits y as x moves, given to
/// [`fit_y_to`](Zoom::fit_y_to).
///
/// Each ends on the range fitted to the data at the zoom's end, with the
/// chart's y axis settings, and blends in where the start's y differs
/// from a fit (y set by hand) rather than jumping. They differ in which
/// data they keep in the plot on the way. Zooming in, the higher data
/// usually leaves the view; zooming out, it arrives.
///
/// | Variant | Never cuts off | Zooming in, y comes down |
/// |---|---|---|
/// | [`InView`](Self::InView) | any data | as the higher data leaves |
/// | [`Arriving`](Self::Arriving) | data staying or arriving | with x |
/// | [`Target`](Self::Target) | nothing on the way | with x |
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FitY {
    /// Keep all the data in view in the plot, as
    /// [`fit_y`](Zoom::fit_y) does: the line never leaves it. Zooming
    /// in, y waits for the higher data to leave, so it trails x; zooming
    /// out, it rises as higher data arrives, and retraces the zoom in.
    /// Suits data whose peaks should stay whole, such as prices.
    #[default]
    InView,
    /// Keep the data staying in view or arriving in the plot, and let go
    /// of what's leaving: shown at the start but not at the end. Zooming
    /// in, y comes down with x instead of trailing it, cutting off the
    /// top of the leaving data for a moment; zooming out, it's the same
    /// as [`InView`](Self::InView), so the two no longer mirror each
    /// other. Suits zooming into a quieter part of the data.
    Arriving,
    /// Zoom y with x, like a camera zooming into a box: y's height
    /// changes in proportion to x's width, pulling back with a
    /// [smooth](Zoom::smooth) path, without regard to the data on the way.
    /// Data leaving or arriving can be cut off for a moment, peaks most.
    /// Suits a zoom that should read as one move rather than a refit.
    Target,
}

impl Zoom {
    pub(crate) fn new(
        view: ChartViewHandle,
        bounds: &Range<f64>,
        fit: FitData,
    ) -> Self {
        Self {
            view,
            curvature: None,
            bounds: Some(self::bounds(bounds)),
            fit,
            fit_y: None,
        }
    }

    /// Zoom along a smooth path that pulls back mid-way to show where it's
    /// going, as D3's `interpolateZoom` does, with curvature √2. Suits a
    /// jump to a distant part of the data. The path stays over the data,
    /// with less curvature if a pan would pull back past it; see
    /// [`unbounded`](Self::unbounded).
    pub fn smooth(self) -> Self {
        self.curvature(ZoomPath::DEFAULT_CURVATURE)
    }

    /// Zoom along a smooth path with curvature `rho`, D3's `rho`: how far
    /// it pulls back. Zero is the direct zoom.
    ///
    /// # Panics
    ///
    /// If `rho` is negative or not finite.
    #[track_caller]
    pub fn curvature(mut self, rho: f64) -> Self {
        self.curvature = Some(validate_curvature(rho));
        self
    }

    /// Let a smooth path pull back past the chart's data, keeping its
    /// full curvature.
    pub fn unbounded(mut self) -> Self {
        self.bounds = None;
        self
    }

    /// Refit y to the data as x moves, keeping all the data in view in
    /// the plot: [`FitY::InView`]. Y heads for the range fitted to the
    /// data at the zoom's end, with the chart's y axis settings.
    pub fn fit_y(self) -> Self {
        self.fit_y_to(FitY::default())
    }

    /// Refit y to the data as x moves, as `fit` describes.
    pub fn fit_y_to(mut self, fit: FitY) -> Self {
        self.fit_y = Some(fit);
        self
    }

    fn path(
        &self,
        start: &Range<f64>,
        end: &Range<f64>,
    ) -> Result<ZoomPath, InvalidZoom> {
        zoom_path(start, end, self.curvature, self.bounds)
    }

    /// The domains along the zoom from `start` to `end`, with y refitted
    /// as its [`FitY`] describes: the top follows a ceiling from the
    /// start's to the end's that stays above the data it keeps, or zooms
    /// with x; the bottom moves straight between them.
    fn fitted_path(
        &self,
        start: &Domains,
        end: &Domains,
    ) -> Result<DomainsPath, Box<dyn Error + Send + Sync>> {
        let path = self.path(&start.x, &end.x)?;
        let fit = &self.fit;
        let error = || ChartFitError {
            range: end.x.clone(),
        };
        // A target without data to fit has no y to head for.
        fit.y(&end.x).ok_or_else(error)?;
        let (baseline, bottoms) =
            (fit.baseline, (start.y.start, end.y.start));
        let (start_height, end_height) =
            (start.y.end - baseline, end.y.end - baseline);
        let domains =
            move |p: f64, (left, right): (f64, f64), height| {
                let bottom = bottoms.0 + (bottoms.1 - bottoms.0) * p;
                Domains {
                    x: left..right,
                    y: bottom..(baseline + height),
                }
            };
        if self.fit_y == Some(FitY::Target) {
            let heights = (start_height, end_height);
            let widths = (
                start.x.end - start.x.start,
                end.x.end - end.x.start,
            );
            if ![heights.0, heights.1]
                .iter()
                .all(|h| h.is_finite() && *h > 0.0)
            {
                return Err(error().into());
            }
            return Ok(Box::new(move |progress: f32| {
                let p = f64::from(progress);
                let (left, right) = path.at(p);
                // Y's height blends as x's width would on a direct zoom,
                // and pulls back as far as x's does on a smooth one.
                let geometric =
                    |(a, b): (f64, f64)| a.powf(1.0 - p) * b.powf(p);
                let pull_back = (right - left) / geometric(widths);
                domains(
                    p,
                    (left, right),
                    geometric(heights) * pull_back,
                )
            }) as DomainsPath);
        }
        let series = Series::new(fit.points());
        let leaving = (self.fit_y == Some(FitY::Arriving))
            .then(|| leaving(&start.x, &end.x));
        // The highest data in view at `progress` that it keeps, as a
        // height above the baseline; 0 if there's none.
        let high = |progress: f64| {
            let (left, right) = path.at(progress);
            let highest = |window| series.extent(window).map(|e| e.1);
            match &leaving {
                Some(leaving) => staying(left, right, leaving)
                    .filter_map(highest)
                    .fold(0.0, f64::max),
                None => highest((left, right)).unwrap_or(0.0),
            }
        };
        // The ceiling fits the data at both ends; where the views' own
        // heights differ (y set by hand, or covering more data), the
        // difference blends away along the zoom rather than jumping.
        let fitted = |progress: f64, actual: f64| {
            let height = high(progress) * (1.0 + fit.headroom);
            if height > 0.0 { height } else { actual }
        };
        let (from, to) =
            (fitted(0.0, start_height), fitted(1.0, end_height));
        let ceiling = PriceCeiling::between(from, to, |progress| {
            Some(high(progress))
        })
        .ok_or_else(error)?;
        let corrections = (start_height / from, end_height / to);
        if ![corrections.0, corrections.1]
            .iter()
            .all(|c| c.is_finite() && *c > 0.0)
        {
            return Err(error().into());
        }
        let height = move |p: f64| {
            ceiling.at(p)
                * corrections.0.powf(1.0 - p)
                * corrections.1.powf(p)
        };
        Ok(Box::new(move |progress: f32| {
            let p = f64::from(progress);
            domains(p, path.at(p), height(p))
        }))
    }
}

/// The domains along a fitted zoom, by progress.
type DomainsPath = Box<dyn Fn(f32) -> Domains + Send + Sync>;

/// The parts of `start` that `end` doesn't show: what a zoom from one to
/// the other moves out of view.
fn leaving(start: &Range<f64>, end: &Range<f64>) -> [(f64, f64); 2] {
    [
        (start.start, start.end.min(end.start)),
        (start.start.max(end.end), start.end),
    ]
}

/// The window from `left` to `right` without the `leaving` parts. They
/// sit at the two ends of the start domain, in order; an empty part
/// (whose end is before its start) leaves out nothing, since the pieces
/// around it then overlap.
fn staying(
    left: f64,
    right: f64,
    leaving: &[(f64, f64); 2],
) -> impl Iterator<Item = (f64, f64)> {
    let [(before_start, before_end), (after_start, after_end)] =
        *leaving;
    [
        (left, right.min(before_start)),
        (left.max(before_end), right.min(after_start)),
        (left.max(after_end), right),
    ]
    .into_iter()
    .filter(|(low, high)| low < high)
}

impl<M: Model2d> Build<M> for Zoom {
    type Value = Range<f64>;

    #[track_caller]
    fn build<A>(self, change: Change<Range<f64>, A>) -> Animation<M>
    where
        A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
    {
        if self.fit_y.is_none() {
            return DomainStep {
                domain: self.view.x_domain(),
                curvature: self.curvature,
                bounds: self.bounds,
                change,
            }
            .build();
        }
        if let Change::To(domain) | Change::From(domain) = &change {
            validate_range(domain);
        }
        Animation::from_step(ZoomStep { zoom: self, change })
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

/// One zoom refitting y: a change of both domains.
struct ZoomStep<A> {
    zoom: Zoom,
    change: Change<Range<f64>, A>,
}

impl<A> ZoomStep<A>
where
    A: Fn(&Range<f64>) -> Range<f64> + Clone + ThreadSafe,
{
    /// The change of both domains a refitting zoom makes: to the target
    /// x, with y fitted to the data there.
    fn fitted_change(
        &self,
    ) -> Change<
        Domains,
        impl Fn(&Domains) -> Domains + Clone + ThreadSafe + use<A>,
    > {
        // A target with no data to fit keeps y; preparing the path
        // reports it.
        let domains =
            |fit: &FitData, x: Range<f64>, y: &Range<f64>| Domains {
                y: fit.y(&x).unwrap_or_else(|| y.clone()),
                x,
            };
        let fit = &self.zoom.fit;
        let target = {
            let (fit, change) = (fit.clone(), self.change.clone());
            move |start: &Domains| {
                let x = match &change {
                    Change::With(calculate) => calculate(&start.x),
                    Change::To(x) | Change::From(x) => x.clone(),
                };
                domains(&fit, x, &start.y)
            }
        };
        match &self.change {
            Change::From(x) => Change::From(domains(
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
        self.fitted_change().lower_prepared(
            context,
            self.zoom.view.xy(),
            move |start: &Domains, end: &Domains| {
                zoom.fitted_path(start, end)
            },
            timing,
        )
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        Some(ReturnKey::of(self.zoom.view.xy()))
    }

    /// A return zooms back along its own path.
    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let zoom = self.zoom.clone();
        lower_prepared_return(
            context,
            self.zoom.view.xy(),
            move |start: &Domains, end: &Domains| {
                zoom.fitted_path(start, end)
            },
            timing,
        )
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
