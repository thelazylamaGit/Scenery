//! View domains and contextual transitions driven by the existing timeline.

use super::{Model2d, Point};
use crate::{
    Animation, CompileContext, Property, SignalId, Step, Timing,
    lower_change,
};
use motiongfx::prelude::{Interpolation, TrackFragment};
use scenery_chart::{
    Domain, PriceCeiling, Series, ZoomPath, fit_price_ceiling,
};
use std::sync::Arc;

/// Interpolation marker for named chart domains.
#[doc(hidden)]
#[derive(Debug)]
pub enum DomainInterp {}
impl Interpolation<DomainInterp> for Domain {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let t = f64::from(t);
        Self::new(
            a.start * (1.0 - t) + b.start * t,
            a.end * (1.0 - t) + b.end * t,
        )
    }
}

/// Interpolation marker for numeric domain-range sources.
#[doc(hidden)]
#[derive(Debug)]
pub enum RangeInterp {}
impl Interpolation<RangeInterp> for std::ops::Range<f64> {
    fn interp(a: &Self, b: &Self, t: f32) -> Self {
        let domain = Domain::interp(
            &Domain::from(a.clone()),
            &Domain::from(b.clone()),
            t,
        );
        domain.start..domain.end
    }
}

/// The visible data bounds of a plot, independent of its scene transform.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartView {
    pub(crate) x: Domain,
    pub(crate) y: Domain,
    transition: Option<Arc<Transition>>,
}

impl ChartView {
    /// A view over the supplied horizontal and vertical domains.
    ///
    /// # Panics
    /// If numeric ranges are not finite and strictly increasing.
    pub fn new(x: impl Into<Domain>, y: impl Into<Domain>) -> Self {
        Self {
            x: x.into(),
            y: y.into(),
            transition: None,
        }
    }
    /// The visible horizontal domain.
    pub fn x_domain(&self) -> Domain {
        self.x
    }
    /// The visible vertical domain.
    pub fn y_domain(&self) -> Domain {
        self.y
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
        && plan.start_x == a.x
        && plan.start_y == a.y
    {
        let x: Domain = plan.path.at(p).into();
        let mut y = Domain::interp(&a.y, &b.y, p as f32);
        if let Some(fit) = &plan.fit {
            let fitted = fit.at(p);
            let correction =
                ((a.y.end - a.y.start) / fit.at(0.0)).powf(1.0 - p);
            y = Domain::new(y.start, y.start + fitted * correction);
        }
        return ChartView::new(x, y);
    }
    if let Some(plan) = &a.transition
        && plan.start_x == b.x
        && plan.start_y == b.y
    {
        return interpolate_view(b, a, 1.0 - t);
    }
    ChartView::new(
        Domain::interp(&a.x, &b.x, t),
        Domain::interp(&a.y, &b.y, t),
    )
}

#[derive(Clone, Debug, PartialEq)]
struct Transition {
    start_x: Domain,
    start_y: Domain,
    path: ZoomPath,
    fit: Option<PriceCeiling>,
}

/// Animatable domains of one chart; changing these does not scale its labels.
#[derive(Clone, Copy, Debug)]
pub struct ChartViewHandle {
    pub(crate) property: Property<SignalId, ChartView, ChartView>,
}
impl ChartViewHandle {
    /// The horizontal domain, accepting named bounds or a numeric range.
    pub fn x_domain(self) -> Property<SignalId, ChartView, Domain> {
        Property::new(self.property.id, motiongfx::path!(ChartView.x))
    }
    /// The vertical domain, accepting named bounds or a numeric range.
    pub fn y_domain(self) -> Property<SignalId, ChartView, Domain> {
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
        domain: impl Into<Domain>,
    ) -> Animation<M> {
        Animation::from_step(Zoom {
            view: self,
            target: domain.into(),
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
    pub(crate) target: Domain,
    pub(crate) fit: Option<FitData>,
}
impl<M: Model2d> Step<M> for Zoom {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let target = self.target;
        if self.fit.is_none() {
            let mut property = self.view.x_domain();
            property.interp =
                crate::Interp::Smooth(interpolate_zoom_domain);
            return lower_change(
                context,
                property,
                move |_: &Domain| target,
                timing,
            );
        }
        let fitting = self.fit.clone();
        lower_change(
            context,
            self.view.property,
            move |start: &ChartView| {
                let path =
                    ZoomPath::new(start.x.bounds(), target.bounds());
                let mut y = start.y;
                let fit = fitting.as_ref().map(|f| {
                let fitted = fit_price_ceiling(&Series::new(&f.points), &path, f.headroom)
                    .expect("fitted zoom needs positive data coverage throughout its path");
                y = Domain::new(f.baseline, f.baseline + fitted.at(1.0));
                fitted
            });
                ChartView {
                    x: target,
                    y,
                    transition: Some(Arc::new(Transition {
                        start_x: start.x,
                        start_y: start.y,
                        path,
                        fit,
                    })),
                }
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

fn interpolate_zoom_domain(a: &Domain, b: &Domain, t: f32) -> Domain {
    ZoomPath::new(a.bounds(), b.bounds())
        .at(f64::from(t).clamp(0.0, 1.0))
        .into()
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
pub fn dates(start: &str, end: &str) -> Domain {
    Domain::new(date(start), date(end))
}
