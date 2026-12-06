//! Smooth zoom paths and ceilings fitted over their whole visible range.

use std::{sync::Arc, time::Duration};

use kurbo::Point;

use crate::Series;

/// A view's centre and visible width, in scene coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomView {
    /// The point at the centre of the view.
    pub center: Point,
    /// The visible width in scene units; camera scale is this divided by canvas width.
    pub width: f64,
}

impl ZoomView {
    /// A view at `center` showing `width` scene units across.
    #[must_use]
    pub fn new(center: impl Into<Point>, width: f64) -> Self {
        Self {
            center: center.into(),
            width,
        }
    }
}

impl Default for ZoomView {
    /// A view at the origin showing one scene unit across.
    fn default() -> Self {
        Self::new(Point::ORIGIN, 1.0)
    }
}

/// A van Wijk–Nuij zoom between domains or two-dimensional views.
///
/// Like D3's `interpolateZoom`, a pan can pull back before approaching its
/// target. Progress determines the view without playback history. For charts,
/// [`new`](Self::new) takes increasing x domains and [`at`](Self::at) returns
/// the moving domain. Cameras use [`view`](Self::view) and [`view_at`](Self::view_at)
/// with a centre and the width visible at that centre.
///
/// # Examples
///
/// ```
/// use scenery_chart::ZoomPath;
/// let path = ZoomPath::new((0.0, 100.0), (40.0, 60.0));
/// assert_eq!(path.at(0.0), (0.0, 100.0));
/// assert_eq!(path.at(1.0), (40.0, 60.0));
/// let (left, right) = path.at(0.5);
/// assert!(left < 40.0 && right > 60.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomPath {
    from: ZoomView,
    to: ZoomView,
    travel: Travel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Travel {
    Centred { log_ratio: f64 },
    Pan { distance: f64, r0: f64, dr: f64 },
}

impl ZoomPath {
    /// Zooms from one increasing x domain to another.
    ///
    /// # Panics
    ///
    /// If an endpoint or width is not finite, a width is not positive, or
    /// the magnitudes are too far apart to represent the zoom's parameters.
    #[must_use]
    #[track_caller]
    pub fn new(from: (f64, f64), to: (f64, f64)) -> Self {
        let view = |(a, b): (f64, f64)| {
            ZoomView::new((a / 2.0 + b / 2.0, 0.0), b - a)
        };
        Self::view(view(from), view(to))
    }

    /// Zooms between views with a centre and visible width in scene units.
    ///
    /// # Examples
    ///
    /// ```
    /// use kurbo::Point;
    /// use scenery_chart::{ZoomPath, ZoomView};
    /// let path = ZoomPath::view(
    ///     ZoomView { center: Point::ORIGIN, width: 800.0 },
    ///     ZoomView { center: Point::new(0.0, 300.0), width: 200.0 },
    /// );
    /// let view = path.view_at(1.0);
    /// assert_eq!(view.center, Point::new(0.0, 300.0));
    /// assert_eq!(view.width, 200.0);
    /// ```
    ///
    /// # Panics
    ///
    /// If a centre, displacement or width is not finite, a width is not
    /// positive, or the zoom's parameters cannot be represented finitely.
    #[must_use]
    #[track_caller]
    pub fn view(from: ZoomView, to: ZoomView) -> Self {
        let delta = to.center - from.center;
        assert!(
            [
                from.center.x,
                from.center.y,
                to.center.x,
                to.center.y,
                from.width,
                to.width,
                delta.x,
                delta.y
            ]
            .into_iter()
            .all(f64::is_finite)
                && from.width > 0.0
                && to.width > 0.0,
            "zoom views need finite centres, displacement and positive widths, got {from:?} to {to:?}"
        );
        let distance = delta.x.hypot(delta.y);
        // D3 treats displacements below 1e-6 as a centred zoom.
        let travel = if distance < 1e-6 {
            Travel::Centred {
                log_ratio: to.width.ln() - from.width.ln(),
            }
        } else {
            // Normalising keeps the squared terms within range. asinh avoids
            // the cancellation in log(sqrt(b*b + 1) - b) for a long pan.
            let unit = from.width.max(to.width).max(distance);
            let (w0, w1, d) =
                (from.width / unit, to.width / unit, distance / unit);
            let difference = (w1 - w0) * (w1 + w0);
            let r0 = -((difference + 4.0 * d * d) / (4.0 * w0 * d))
                .asinh();
            let r1 = -((difference - 4.0 * d * d) / (4.0 * w1 * d))
                .asinh();
            assert!(
                distance.is_finite()
                    && r0.is_finite()
                    && r1.is_finite(),
                "zoom views are too far apart in magnitude: {from:?} to {to:?}"
            );
            Travel::Pan {
                distance,
                r0,
                dr: r1 - r0,
            }
        };
        Self { from, to, travel }
    }

    /// The x domain at `progress`, 0 at the start and 1 at the end.
    ///
    /// Progress outside that range extrapolates the path, as D3 does.
    #[must_use]
    pub fn at(&self, progress: f64) -> (f64, f64) {
        let view = self.view_at(progress);
        (
            view.center.x - view.width / 2.0,
            view.center.x + view.width / 2.0,
        )
    }

    /// The view at `progress`, extrapolating outside 0–1.
    #[must_use]
    pub fn view_at(&self, progress: f64) -> ZoomView {
        if progress == 0.0 {
            return self.from;
        }
        if progress == 1.0 {
            return self.to;
        }
        let delta = self.to.center - self.from.center;
        let (along, width) = match self.travel {
            Travel::Centred { log_ratio } => (
                progress,
                (self.from.width.ln() + progress * log_ratio).exp(),
            ),
            Travel::Pan { distance, r0, dr } => {
                let r = r0 + progress * dr;
                // Logarithms avoid overflowing sinh/cosh during a long pan,
                // even when the resulting centre and width are representable.
                let shift = progress * dr;
                let along = (self.from.width.ln()
                    - distance.ln()
                    - std::f64::consts::LN_2
                    + log_sinh(shift.abs())
                    - log_cosh(r))
                .exp()
                .copysign(shift);
                let width = (self.from.width.ln() + log_cosh(r0)
                    - log_cosh(r))
                .exp();
                (along, width)
            }
        };
        ZoomView::new(self.from.center + delta * along, width)
    }

    /// D3's suggested duration at its default zoom speed; the scene chooses its timing.
    #[must_use]
    pub fn duration(&self) -> Duration {
        let distance = match self.travel {
            Travel::Centred { log_ratio } => log_ratio,
            Travel::Pan { dr, .. } => dr,
        };
        Duration::from_secs_f64(
            distance.abs() / std::f64::consts::SQRT_2,
        )
    }

    /// Contains every x window between these progress values, including a pullback.
    fn coverage(&self, start: f64, stop: f64) -> (f64, f64) {
        let a = self.view_at(start);
        let b = self.view_at(stop);
        let mut width = a.width.max(b.width);
        if let Travel::Pan { r0, dr, .. } = self.travel {
            let widest = -r0 / dr;
            if (start..=stop).contains(&widest) {
                width = width.max(self.view_at(widest).width);
            }
        }
        // The centre moves monotonically; the width has at most one maximum.
        (
            a.center.x.min(b.center.x) - width / 2.0,
            a.center.x.max(b.center.x) + width / 2.0,
        )
    }
}

fn log_cosh(value: f64) -> f64 {
    let value = value.abs();
    value + (-2.0 * value).exp().ln_1p() - std::f64::consts::LN_2
}

fn log_sinh(value: f64) -> f64 {
    value + (-(-2.0 * value).exp_m1()).ln() - std::f64::consts::LN_2
}

// A fixed table bounds setup storage and makes sampling independent of series length.
const CEILING_STEPS: usize = 128;

/// An inverse-height trajectory for positive prices above a fixed zero baseline.
///
/// Created by [`fit_price_ceiling`]. Endpoints are exact; magnification is
/// fitted before playback, so sampling never refits a visible data window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PriceCeiling {
    start: f64,
    end: f64,
    exponent: f64,
    extra: f64,
    envelope: bool,
}

impl PriceCeiling {
    /// The positive upper price bound at `progress`, holding endpoints outside 0–1.
    #[must_use]
    pub fn at(&self, progress: f64) -> f64 {
        if progress <= 0.0 {
            return self.start;
        }
        if progress >= 1.0 {
            return self.end;
        }
        if self.envelope || self.start == self.end {
            return self.geometric(progress)
                * (self.extra * 4.0 * progress * (1.0 - progress))
                    .exp();
        }
        let (coarse, fine) =
            (self.start.max(self.end), self.start.min(self.end));
        let progress = if self.end > self.start {
            1.0 - progress
        } else {
            progress
        };
        1.0 / (1.0 / coarse
            + (1.0 / fine - 1.0 / coarse)
                * progress.powf(self.exponent))
    }

    fn geometric(&self, progress: f64) -> f64 {
        (self.start.ln() * (1.0 - progress)
            + self.end.ln() * progress)
            .exp()
    }
}

/// Fits a zero-based price ceiling with exact endpoints and smooth screen-space magnification.
///
/// Endpoint maxima receive `headroom`; 999 interior samples constrain an
/// inverse-height trajectory to leave at least 2.5% above visible maxima,
/// with a small reserve between samples. A pan across a taller intervening
/// peak uses a temporary multiplicative envelope. Interpolating inverse height
/// distributes vertical screen-space motion across progress.
///
/// Returns `None` for empty coverage, nonpositive endpoint maxima or nonfinite
/// heights. This is a sampled fit for positive prices, rather than the
/// conservative interval bound [`fit_ceiling`] provides for arbitrary data.
///
/// # Examples
/// ```
/// use kurbo::Point;
/// use scenery_chart::{Series, ZoomPath, fit_price_ceiling};
/// let points = [(0.0, 10.0), (10.0, 30.0), (20.0, 20.0)].map(Point::from);
/// let path = ZoomPath::new((0.0, 20.0), (4.0, 8.0));
/// let ceiling = fit_price_ceiling(&Series::new(&points), &path, 0.13)
///     .expect("the path stays over positive prices");
/// assert!(ceiling.at(0.5) > 30.0);
/// ```
///
/// # Panics
/// If `headroom` is negative or not finite.
#[must_use]
#[track_caller]
pub fn fit_price_ceiling(
    series: &Series<'_>,
    path: &ZoomPath,
    headroom: f64,
) -> Option<PriceCeiling> {
    assert!(
        headroom.is_finite() && headroom >= 0.0,
        "headroom must be finite and nonnegative, got {headroom}"
    );
    let start = series.extent(path.at(0.0))?.1 * (1.0 + headroom);
    let end = series.extent(path.at(1.0))?.1 * (1.0 + headroom);
    if !start.is_finite()
        || !end.is_finite()
        || start <= 0.0
        || end <= 0.0
    {
        return None;
    }
    let (coarse, fine) = (start.max(end), start.min(end));
    let reverse = end > start;
    let mut fit = PriceCeiling {
        start,
        end,
        exponent: 1.0,
        extra: 0.0,
        envelope: false,
    };
    for index in 1..1000 {
        let progress = f64::from(index) / 1000.0;
        let needed = series.extent(path.at(progress))?.1 * 1.025;
        if !needed.is_finite() {
            return None;
        }
        if needed <= 0.0 {
            continue;
        }
        fit.extra = fit.extra.max(
            (needed / fit.geometric(progress)).ln()
                / (4.0 * progress * (1.0 - progress)),
        );
        let cap = (1.0 / needed - 1.0 / coarse)
            / (1.0 / fine - 1.0 / coarse);
        fit.envelope |= needed > coarse;
        if cap > 0.0 && cap < 1.0 {
            fit.exponent = fit.exponent.max(
                cap.ln()
                    / if reverse {
                        (1.0 - progress).ln()
                    } else {
                        progress.ln()
                    },
            );
        }
    }
    if fit.extra > 0.0 {
        fit.extra += 0.015;
    }
    fit.exponent *= 1.015;
    (fit.exponent.is_finite() && fit.extra.is_finite()).then_some(fit)
}

/// A ceiling fitted over an entire zoom, sampled solely by progress.
///
/// Created by [`fit_ceiling`]. Clones share one table of 129 heights; sampling
/// interpolates between them without reading the series or allocating.
#[derive(Clone, Debug, PartialEq)]
pub struct Ceiling {
    heights: Arc<[f64; CEILING_STEPS + 1]>,
}

impl Ceiling {
    /// The fitted height at `progress`; outside 0–1 it holds the nearest endpoint.
    #[must_use]
    pub fn at(&self, progress: f64) -> f64 {
        if progress.is_nan() {
            return f64::NAN;
        }
        let position =
            progress.clamp(0.0, 1.0) * CEILING_STEPS as f64;
        let index = (position as usize).min(CEILING_STEPS - 1);
        let t = position - index as f64;
        self.heights[index] * (1.0 - t) + self.heights[index + 1] * t
    }
}

/// Fits a smooth, conservative upper bound for the data visible throughout `path`.
///
/// At setup, 128 progress intervals bound every window the path visits. Each
/// knot averages maxima over four successively wider neighbourhoods, so it
/// anticipates peaks and cannot fall below the adjacent intervals' maxima.
/// Linear interpolation between these knots preserves that bound. `headroom`
/// adds that fraction of each maximum's absolute value, including for negative data.
///
/// Returns `None` if an interval's coverage has no data, or a fitted height
/// is not finite. The guarantee applies to progress 0–1 and to the series'
/// linear interpolation; a curve that overshoots its data needs extra room.
///
/// # Examples
///
/// ```
/// use kurbo::Point;
/// use scenery_chart::{Series, ZoomPath, fit_ceiling};
/// let samples = [(0.0, 10.0), (5.0, 30.0), (10.0, 15.0)].map(Point::from);
/// let path = ZoomPath::new((0.0, 10.0), (4.0, 6.0));
/// let ceiling = fit_ceiling(&Series::new(&samples), &path, 0.13)
///     .expect("the zoom stays over the data");
/// assert!(ceiling.at(0.5) >= 30.0);
/// ```
///
/// # Panics
///
/// If `headroom` is negative or not finite.
#[must_use]
#[track_caller]
pub fn fit_ceiling(
    series: &Series<'_>,
    path: &ZoomPath,
    headroom: f64,
) -> Option<Ceiling> {
    assert!(
        headroom.is_finite() && headroom >= 0.0,
        "headroom must be finite and nonnegative, got {headroom}"
    );
    let mut caps = [0.0; CEILING_STEPS];
    for (index, cap) in caps.iter_mut().enumerate() {
        let range = path.coverage(
            index as f64 / CEILING_STEPS as f64,
            (index + 1) as f64 / CEILING_STEPS as f64,
        );
        let (_, high) = series.extent(range)?;
        *cap = high + high.abs() * headroom;
        if !cap.is_finite() {
            return None;
        }
    }
    let heights = Arc::new(std::array::from_fn(|index: usize| {
        [0, 1, 2, 4]
            .into_iter()
            .map(|radius| {
                let first = index.saturating_sub(radius + 1);
                let last = (index + radius).min(CEILING_STEPS - 1);
                caps[first..=last]
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max)
                    / 4.0
            })
            .sum()
    }));
    Some(Ceiling { heights })
}
