//! View domains and contextual transitions driven by the existing timeline.

use super::{Model2d, Point};
use crate::{
    Animation, CompileContext, Property, SignalId, Step, Timing,
    lower_change, lower_fallible_change,
};
use motiongfx::prelude::{Interpolation, TrackFragment};
use scenery_chart::{
    PriceCeiling, Series, ZoomPath, fit_price_ceiling,
};
use std::{ops::Range, sync::Arc};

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
    /// scene.compile([view.zoom_to(20.0..40.0)]);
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

#[derive(Debug)]
struct ZoomTransition {
    start: ChartView,
    end_y: Range<f64>,
    path: ZoomPath,
    fit: PriceCeiling,
}
impl ViewTransition for ZoomTransition {
    fn start(&self) -> &ChartView {
        &self.start
    }
    fn at(&self, p: f64) -> ChartView {
        let (start, end) = self.path.at(p);
        let y = Range::interp(&self.start.y, &self.end_y, p as f32);
        let correction = ((self.start.y.end - self.start.y.start)
            / self.fit.at(0.0))
        .powf(1.0 - p);
        ChartView::new(
            start..end,
            y.start..(y.start + self.fit.at(p) * correction),
        )
    }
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

    /// Build a contextual horizontal zoom, retaining the current y domain.
    ///
    /// This is an ordinary animation. Its starting view is resolved by the
    /// timeline at the action's start, including after other view animations.
    ///
    /// # Panics
    /// If numeric target bounds are not finite and strictly increasing.
    #[track_caller]
    pub fn zoom_to<M: Model2d>(
        self,
        domain: Range<f64>,
    ) -> Animation<M> {
        validate_range(&domain);
        Animation::from_step(Zoom {
            view: self,
            target: domain,
            fit: None,
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FitData {
    pub(crate) baseline: f64,
    pub(crate) headroom: f64,
    // Shift once at construction, not during baking or sampling.
    pub(crate) points: Arc<[Point]>,
}

pub(crate) struct Zoom {
    pub(crate) view: ChartViewHandle,
    pub(crate) target: Range<f64>,
    pub(crate) fit: Option<FitData>,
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
impl<M: Model2d> Step<M> for Zoom {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let target = self.target.clone();
        let Some(fitting) = self.fit.clone() else {
            let mut property = self.view.x_domain();
            property.interp =
                crate::Interp::Smooth(interpolate_zoom_domain);
            return lower_change(
                context,
                property,
                move |_: &Range<f64>| target.clone(),
                timing,
            );
        };
        lower_fallible_change(
            context,
            self.view.property,
            move |start: &ChartView| {
                let path =
                    ZoomPath::new(bounds(&start.x), bounds(&target));
                let fit = fit_price_ceiling(
                    &Series::new(&fitting.points),
                    &path,
                    fitting.headroom,
                )
                .ok_or_else(|| ChartFitError {
                    range: target.clone(),
                })?;
                let y = fitting.baseline
                    ..(fitting.baseline + fit.at(1.0));
                Ok::<_, ChartFitError>(ChartView {
                    x: target.clone(),
                    y: y.clone(),
                    transition: Some(Arc::new(ZoomTransition {
                        start: ChartView::new(
                            start.x.clone(),
                            start.y.clone(),
                        ),
                        end_y: y,
                        path,
                        fit,
                    })),
                })
            },
            timing,
        )
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<crate::ReturnKey> {
        Some(if self.fit.is_none() {
            crate::ReturnKey::of(self.view.x_domain())
        } else {
            crate::ReturnKey::of(self.view.property)
        })
    }

    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        if self.fit.is_none() {
            let mut property = self.view.x_domain();
            property.interp =
                crate::Interp::Smooth(interpolate_zoom_domain);
            crate::lower_return(context, property, timing)
        } else {
            crate::lower_return(context, self.view.property, timing)
        }
    }
}

fn interpolate_zoom_domain(
    a: &Range<f64>,
    b: &Range<f64>,
    t: f32,
) -> Range<f64> {
    let (start, end) = ZoomPath::new(bounds(a), bounds(b))
        .at(f64::from(t).clamp(0.0, 1.0));
    start..end
}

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
