//! One eased traversal, lowered to the existing reveal and view actions.
use super::{LineChartHandle, Model2d, PlotScale};
use crate::canvas::chart_view::{
    ChartView, ViewTransition, validate_fit,
};
use crate::source::SourceId;
use crate::{
    Animation, CompileContext, Property, ReturnKey, SignalId, Step,
    Timing,
};
use motiongfx::prelude::TrackFragment;
use scenery_chart::PrefixMaximum;
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
};

/// Configure one traversal of a chart's reveal and view, then animate it with `to`.
///
/// The current x domain supplies the window. Fitting is opt-in and separate
/// from the chart's contextual-zoom fitting configuration.
#[derive(Debug)]
#[must_use]
pub struct Follow<'chart, X: PlotScale, Y: PlotScale, M: Model2d> {
    chart: &'chart LineChartHandle<X, Y, M>,
    anchor: Option<f64>,
    fit: Option<(f64, f64)>,
}

impl<'chart, X: PlotScale, Y: PlotScale, M: Model2d>
    Follow<'chart, X, Y, M>
{
    pub(super) fn new(
        chart: &'chart LineChartHandle<X, Y, M>,
    ) -> Self {
        Self {
            chart,
            anchor: None,
            fit: None,
        }
    }

    /// Keep the endpoint at this fraction of the plot width, in either direction.
    ///
    /// Zero is the left edge, one half the centre, and one the right edge.
    /// Align the starting x domain with the anchor before this action;
    /// mismatches are reported during compilation rather than jumping.
    /// Without an anchor, the view follows only after an edge is reached.
    ///
    /// # Panics
    /// If `position` is nonfinite or outside `0.0..=1.0`.
    #[track_caller]
    pub fn anchor(mut self, position: f64) -> Self {
        assert!(
            (0.0..=1.0).contains(&position),
            "follow anchor must be between zero and one"
        );
        self.anchor = Some(position);
        self
    }

    /// Fit y above `baseline` to the highest revealed value, with proportional headroom.
    ///
    /// All series contribute. The ceiling holds through dips and can shrink
    /// when retracting the reveal. Any difference from the initial y domain
    /// blends away over this traversal so it starts without a jump.
    ///
    /// # Panics
    /// If the baseline or headroom is nonfinite, headroom is negative, or
    /// any observation is at or below the baseline.
    #[track_caller]
    pub fn fit_y(mut self, baseline: f64, headroom: f64) -> Self {
        validate_fit(baseline, headroom);
        assert!(
            self.chart.series.iter().all(|s| s
                .samples
                .points()
                .iter()
                .all(|p| p.y > baseline)),
            "fitted observations must be above the fixed baseline"
        );
        self.fit = Some((baseline, headroom));
        self
    }

    /// Traverse from the reveal at this action's start to `x`.
    ///
    /// Increasing and decreasing destinations use the same animation API.
    /// Apply duration, easing, interruption or a return to the result. This
    /// action owns reveal and view domains; permanent bindings on those
    /// properties are rejected by the normal binding-conflict checks.
    ///
    /// # Panics
    /// If `x` is nonfinite. Invalid scale coordinates, initial anchors or
    /// unavailable fit coverage become [`ChartFollowError`] compile errors.
    #[track_caller]
    pub fn to(self, x: f64) -> Animation<M> {
        assert!(x.is_finite(), "follow destination must be finite");
        let fit = self.fit.map(|(baseline, headroom)| {
            Arc::new(FollowFit {
                baseline,
                headroom,
                highs: self
                    .chart
                    .series
                    .iter()
                    .map(|s| s.samples.prefix_maximum())
                    .collect(),
            })
        });
        let key = SourceId::new();
        crate::all([
            Animation::from_step(FollowStep::<X>::Reveal {
                key,
                property: self.chart.reveal,
                end: x,
            }),
            Animation::from_step(FollowStep::View {
                key,
                property: self.chart.view.property,
                end: x,
                scale: self.chart.x.clone(),
                anchor: self.anchor,
                fit,
            }),
        ])
    }
}

/// Following could not start continuously or fit within the scale's valid data.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartFollowError {
    target: f64,
    reason: &'static str,
}
impl ChartFollowError {
    /// The requested reveal destination.
    pub fn target(&self) -> f64 {
        self.target
    }
}
impl fmt::Display for ChartFollowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "follow to {}: {}", self.target, self.reason)
    }
}
impl std::error::Error for ChartFollowError {}

// Each compilation owns its captures, even if the same animation is cloned
// into multiple scenes. Reveal is authored first, so its target bakes before
// the view at the same instant. This cell is never read during playback.
#[derive(Default)]
struct FollowStarts(HashMap<SourceId, Arc<Mutex<f64>>>);

enum FollowStep<X> {
    Reveal {
        key: SourceId,
        property: Property<SignalId, f64, f64>,
        end: f64,
    },
    View {
        key: SourceId,
        property: Property<SignalId, ChartView, ChartView>,
        end: f64,
        scale: X,
        anchor: Option<f64>,
        fit: Option<Arc<FollowFit>>,
    },
}

impl<X: PlotScale, M: Model2d> Step<M> for FollowStep<X> {
    fn lower(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        let key = match self {
            Self::Reveal { key, .. } | Self::View { key, .. } => *key,
        };
        let capture = context
            .cache::<FollowStarts>()
            .0
            .entry(key)
            .or_default()
            .clone();
        match self {
            Self::Reveal { property, end, .. } => {
                let mut property = *property;
                property.interp = crate::Interp::Smooth(reveal_at);
                let end = *end;
                crate::lower_change(
                    context,
                    property,
                    move |start: &f64| {
                        *capture.lock().expect(
                            "follow capture mutex is not poisoned",
                        ) = *start;
                        end
                    },
                    timing,
                )
            }
            Self::View {
                property,
                end,
                scale,
                anchor,
                fit,
                ..
            } => {
                let (end, scale, anchor, fit) =
                    (*end, scale.clone(), *anchor, fit.clone());
                crate::lower_fallible_change(
                    context,
                    *property,
                    move |start: &ChartView| {
                        let from = *capture.lock().expect(
                            "follow capture mutex is not poisoned",
                        );
                        let plan = FollowTransition::new(
                            start,
                            from,
                            end,
                            &scale,
                            anchor,
                            fit.clone(),
                        )?;
                        let mut target = plan.at(1.0);
                        target.transition = Some(Arc::new(plan));
                        Ok::<_, ChartFollowError>(target)
                    },
                    timing,
                )
            }
        }
    }

    fn back_key(
        &self,
        _: &mut CompileContext<'_, M>,
    ) -> Option<ReturnKey> {
        Some(match self {
            Self::Reveal { property, .. } => ReturnKey::of(*property),
            Self::View { property, .. } => ReturnKey::of(*property),
        })
    }

    fn lower_back(
        &self,
        context: &mut CompileContext<'_, M>,
        timing: &Timing,
    ) -> TrackFragment {
        match self {
            Self::Reveal { property, .. } => {
                let mut property = *property;
                property.interp = crate::Interp::Smooth(reveal_at);
                crate::lower_return(context, property, timing)
            }
            Self::View { property, .. } => {
                crate::lower_return(context, *property, timing)
            }
        }
    }
}

fn reveal_at(a: &f64, b: &f64, progress: f32) -> f64 {
    let p = f64::from(progress.clamp(0.0, 1.0));
    a * (1.0 - p) + b * p
}

#[derive(Debug)]
struct FollowFit {
    baseline: f64,
    headroom: f64,
    highs: Vec<PrefixMaximum>,
}
impl FollowFit {
    fn height(&self, x: f64) -> Option<f64> {
        let high = self
            .highs
            .iter()
            .filter_map(|high| high.at(x))
            .reduce(f64::max)?;
        let height = (high - self.baseline) * (1.0 + self.headroom);
        (height.is_finite() && height > 0.0).then_some(height)
    }
}

struct FollowTransition<X> {
    start: ChartView,
    from: f64,
    to: f64,
    scale: X,
    anchor: Option<f64>,
    fit: Option<Arc<FollowFit>>,
    height_correction: f64,
}
impl<X> fmt::Debug for FollowTransition<X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FollowTransition")
            .field("start", &self.start)
            .field("from", &self.from)
            .field("to", &self.to)
            .field("anchor", &self.anchor)
            .finish_non_exhaustive()
    }
}
impl<X: PlotScale> FollowTransition<X> {
    fn new(
        start: &ChartView,
        from: f64,
        to: f64,
        scale: &X,
        anchor: Option<f64>,
        fit: Option<Arc<FollowFit>>,
    ) -> Result<Self, ChartFollowError> {
        let error = |reason| ChartFollowError { target: to, reason };
        let scale = scale.configure(start.x.clone(), (0.0, 1.0));
        let position = scale.map(from);
        if !from.is_finite()
            || !position.is_finite()
            || !scale.map(to).is_finite()
        {
            return Err(error(
                "reveal coordinates must be valid on the x scale",
            ));
        }
        if let Some(anchor) = anchor {
            if (position - anchor).abs() > 1e-9 {
                return Err(error(
                    "align the starting x domain with the follow anchor",
                ));
            }
        } else if !(-1e-9..=1.0 + 1e-9).contains(&position) {
            return Err(error(
                "the starting reveal must be inside the x domain",
            ));
        }
        let height_correction = if let Some(fit) = &fit {
            let first = fit.height(from).ok_or_else(|| error("fitting needs positive revealed data at the start"))?;
            fit.height(to).ok_or_else(|| error("fitting needs positive revealed data at the destination"))?;
            (start.y.end - start.y.start) / first
        } else {
            1.0
        };
        if !height_correction.is_finite() || height_correction <= 0.0
        {
            return Err(error(
                "the initial y height cannot be fitted finitely",
            ));
        }
        let plan = Self {
            start: ChartView::new(start.x.clone(), start.y.clone()),
            from,
            to,
            scale,
            anchor,
            fit,
            height_correction,
        };
        let end = plan.x_at(to);
        if !end.start.is_finite()
            || !end.end.is_finite()
            || end.start >= end.end
        {
            return Err(error(
                "following exceeds the finite x scale domain",
            ));
        }
        Ok(plan)
    }

    fn x_at(&self, x: f64) -> std::ops::Range<f64> {
        let position = self.scale.map(x);
        let offset = position
            - self.anchor.unwrap_or_else(|| position.clamp(0.0, 1.0));
        if offset.abs() < 1e-14 {
            return self.start.x.clone();
        }
        self.scale.invert(offset)..self.scale.invert(1.0 + offset)
    }
}
impl<X: PlotScale> ViewTransition for FollowTransition<X> {
    fn start(&self) -> &ChartView {
        &self.start
    }
    fn at(&self, p: f64) -> ChartView {
        if p == 0.0 {
            return self.start.clone();
        }
        let x = self.from * (1.0 - p) + self.to * p;
        let y = if let Some(fit) = &self.fit {
            let bottom =
                self.start.y.start * (1.0 - p) + fit.baseline * p;
            let correction = if self.height_correction == 1.0 {
                1.0
            } else {
                self.height_correction.powf(1.0 - p)
            };
            let height = fit
                .height(x)
                .expect("fit coverage checked during baking")
                * correction;
            bottom..(bottom + height)
        } else {
            self.start.y.clone()
        };
        ChartView::new(self.x_at(x), y)
    }
}
