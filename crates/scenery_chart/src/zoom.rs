//! Smooth zoom paths and ceilings fitted over their whole visible range.

use std::sync::Arc;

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
/// target, by an amount its [`curvature`](Self::curvature) sets. Progress
/// determines the view without playback history. For charts,
/// [`new`](Self::new) takes increasing x domains and [`at`](Self::at)
/// returns the moving domain. Cameras use [`view`](Self::view) and
/// [`view_at`](Self::view_at) with a centre and the width visible at that
/// centre.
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
    /// The x domains at the two ends, kept exactly: worked out again from
    /// a centre and width, an edge can land a rounding error outside the
    /// domain it came from, which moves a tick or a label across it.
    domains: [(f64, f64); 2],
    curvature: f64,
    travel: Travel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Travel {
    /// A zoom about the point both views show at the same place, which
    /// stays still while the scale changes at a steady rate: a path
    /// without curvature, or one without a pan. An edge the views share
    /// stays put, and every edge moves monotonically between its ends.
    Direct { log_ratio: f64 },
    /// An arc that widens while it pans. `log_scale` is the logarithm of
    /// the factor relating the arc to the fraction of the pan travelled.
    Arc { log_scale: f64, r0: f64, dr: f64 },
}

impl ZoomPath {
    /// The curvature D3 uses by default, √2: how far a pan pulls back.
    pub const DEFAULT_CURVATURE: f64 = std::f64::consts::SQRT_2;

    /// Zooms from one increasing x domain to another, with the
    /// [default curvature](Self::DEFAULT_CURVATURE).
    ///
    /// # Panics
    ///
    /// If an endpoint or width is not finite, a width is not positive, or
    /// the magnitudes are too far apart to represent the zoom's parameters.
    #[must_use]
    #[track_caller]
    pub fn new(from: (f64, f64), to: (f64, f64)) -> Self {
        Self {
            domains: [from, to],
            ..Self::view(domain_view(from), domain_view(to))
        }
    }

    /// Zooms between views with a centre and visible width in scene units,
    /// with the [default curvature](Self::DEFAULT_CURVATURE).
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
        check(from, to);
        let domain = |view: ZoomView| {
            (
                view.center.x - view.width / 2.0,
                view.center.x + view.width / 2.0,
            )
        };
        Self::solve(
            from,
            to,
            Self::DEFAULT_CURVATURE,
            [domain(from), domain(to)],
        )
    }

    /// Zooms from one increasing x domain to another without curvature:
    /// about the point both domains show at the same place, with the
    /// scale changing at a steady rate. The same path as
    /// [`new`](Self::new) with [`curvature`](Self::curvature) zero,
    /// without solving the curved one first.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_chart::ZoomPath;
    /// // Zooming into the start keeps the left edge still.
    /// let path = ZoomPath::direct((0.0, 100.0), (0.0, 20.0));
    /// assert_eq!(path.at(0.5).0, 0.0);
    /// ```
    ///
    /// # Panics
    ///
    /// As [`new`](Self::new).
    #[must_use]
    #[track_caller]
    pub fn direct(from: (f64, f64), to: (f64, f64)) -> Self {
        let views = (domain_view(from), domain_view(to));
        check(views.0, views.1);
        Self::solve(views.0, views.1, 0.0, [from, to])
    }

    /// The same zoom with curvature `rho`, D3's `interpolateZoom.rho`:
    /// how far a pan pulls back to show more context. Zero zooms about the
    /// point both views show at the same place, so zooming into the start
    /// of a domain keeps its left edge still; between views of one width
    /// it pans at a steady speed.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_chart::ZoomPath;
    /// let pan = ZoomPath::new((0.0, 10.0), (90.0, 100.0));
    /// let wide = pan.at(0.5);
    /// let direct = pan.curvature(0.0).at(0.5);
    /// assert_eq!(direct, (45.0, 55.0));
    /// assert!(wide.1 - wide.0 > 10.0);
    /// ```
    ///
    /// # Panics
    ///
    /// If `rho` is negative or not finite, or the zoom's parameters
    /// cannot be represented finitely with it.
    #[must_use]
    #[track_caller]
    pub fn curvature(self, rho: f64) -> Self {
        assert!(
            rho.is_finite() && rho >= 0.0,
            "zoom curvature must be finite and nonnegative, got {rho}"
        );
        Self::solve(self.from, self.to, rho, self.domains)
    }

    /// The same zoom with its curvature lowered, if needed, so its x
    /// domain stays within `bounds` and its two ends: a zoom out of a
    /// detail near the edge of the data then stays over the data instead
    /// of pulling back past it. The curvature is the largest found by
    /// bisection that fits, within a millionth of the requested one; a
    /// path without curvature always fits.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_chart::ZoomPath;
    /// let pan = ZoomPath::new((0.0, 10.0), (90.0, 100.0)).within((0.0, 100.0));
    /// for t in [0.25, 0.5, 0.75] {
    ///     let (left, right) = pan.at(t);
    ///     assert!(left >= -1e-9 && right <= 100.0 + 1e-9);
    /// }
    /// ```
    #[must_use]
    pub fn within(self, bounds: (f64, f64)) -> Self {
        let (from, to) = (self.at(0.0), self.at(1.0));
        let lower = bounds.0.min(from.0).min(to.0);
        let upper = bounds.1.max(from.1).max(to.1);
        let slack = (upper - lower) * 1e-9;
        let fits = |path: &Self| {
            let (left, right) = path.extent();
            left >= lower - slack && right <= upper + slack
        };
        if matches!(self.travel, Travel::Direct { .. }) || fits(&self)
        {
            return self;
        }
        let (mut fitting, mut overshooting) = (0.0, self.curvature);
        for _ in 0..20 {
            let rho = (fitting + overshooting) / 2.0;
            if fits(&Self::solve(
                self.from,
                self.to,
                rho,
                self.domains,
            )) {
                fitting = rho;
            } else {
                overshooting = rho;
            }
        }
        Self::solve(self.from, self.to, fitting, self.domains)
    }

    /// The path between checked views with curvature `rho`, whose x
    /// domains are `domains`.
    #[track_caller]
    fn solve(
        from: ZoomView,
        to: ZoomView,
        rho: f64,
        domains: [(f64, f64); 2],
    ) -> Self {
        let delta = to.center - from.center;
        let distance = delta.x.hypot(delta.y);
        // D3 treats displacements below 1e-6 as a centred zoom.
        let travel = if distance < 1e-6 || rho == 0.0 {
            Travel::Direct {
                log_ratio: to.width.ln() - from.width.ln(),
            }
        } else {
            // Normalising keeps the squared terms within range. asinh avoids
            // the cancellation in log(sqrt(b*b + 1) - b) for a long pan.
            let unit = from.width.max(to.width).max(distance);
            let (w0, w1, d) =
                (from.width / unit, to.width / unit, distance / unit);
            let (rho2, rho4) = (rho * rho, rho.powi(4));
            let difference = (w1 - w0) * (w1 + w0);
            let r0 = -((difference + rho4 * d * d)
                / (2.0 * w0 * rho2 * d))
                .asinh();
            let r1 = -((difference - rho4 * d * d)
                / (2.0 * w1 * rho2 * d))
                .asinh();
            let log_scale =
                from.width.ln() - distance.ln() - rho2.ln();
            assert!(
                distance.is_finite()
                    && r0.is_finite()
                    && r1.is_finite()
                    && log_scale.is_finite(),
                "zoom views are too far apart in magnitude for curvature {rho}: {from:?} to {to:?}"
            );
            Travel::Arc {
                log_scale,
                r0,
                dr: r1 - r0,
            }
        };
        Self {
            from,
            to,
            domains,
            curvature: rho,
            travel,
        }
    }

    /// The x domain at `progress`, 0 at the start and 1 at the end.
    ///
    /// Progress outside that range extrapolates the path, as D3 does.
    #[must_use]
    pub fn at(&self, progress: f64) -> (f64, f64) {
        let [(left0, right0), (left1, right1)] = self.domains;
        if progress == 0.0 {
            return (left0, right0);
        }
        if progress == 1.0 {
            return (left1, right1);
        }
        if let Travel::Direct { log_ratio } = self.travel {
            // Each edge moves straight between its ends, so an edge the
            // domains share stays exactly where it is.
            let along = direct_progress(progress, log_ratio);
            return (
                left0 + (left1 - left0) * along,
                right0 + (right1 - right0) * along,
            );
        }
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
            Travel::Direct { log_ratio } => (
                direct_progress(progress, log_ratio),
                (self.from.width.ln() + progress * log_ratio).exp(),
            ),
            Travel::Arc { log_scale, r0, dr } => {
                let r = r0 + progress * dr;
                // Logarithms avoid overflowing sinh/cosh during a long pan,
                // even when the resulting centre and width are representable.
                let shift = progress * dr;
                let along = (log_scale + log_sinh(shift.abs())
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

    /// The smallest left and largest right edge of the x domain over the
    /// whole path, from samples refined around each extreme.
    fn extent(&self) -> (f64, f64) {
        const SAMPLES: u32 = 64;
        let step = 1.0 / f64::from(SAMPLES);
        let (mut leftmost, mut rightmost) = (0.0, 0.0);
        let (mut left, mut right) = self.at(0.0);
        for index in 1..=SAMPLES {
            let progress = f64::from(index) * step;
            let (l, r) = self.at(progress);
            if l < left {
                (left, leftmost) = (l, progress);
            }
            if r > right {
                (right, rightmost) = (r, progress);
            }
        }
        let left = refine(leftmost, step, |p| self.at(p).0).min(left);
        let right =
            -refine(rightmost, step, |p| -self.at(p).1).min(-right);
        (left, right)
    }

    /// Contains every x window between these progress values, including a pullback.
    fn coverage(&self, start: f64, stop: f64) -> (f64, f64) {
        let a = self.view_at(start);
        let b = self.view_at(stop);
        let mut width = a.width.max(b.width);
        if let Travel::Arc { r0, dr, .. } = self.travel {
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

/// Checks two views a zoom can travel between.
///
/// # Panics
///
/// If a centre, displacement or width is not finite, or a width is not
/// positive.
#[track_caller]
fn check(from: ZoomView, to: ZoomView) {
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
}

/// How far along its distance a direct zoom's centre is at `progress`:
/// the fraction of its change in width it has made, so both edges, and
/// the point the views share, move together. expm1 keeps the ratio
/// accurate for nearly equal widths.
fn direct_progress(progress: f64, log_ratio: f64) -> f64 {
    if log_ratio == 0.0 {
        progress
    } else {
        (progress * log_ratio).exp_m1() / log_ratio.exp_m1()
    }
}

/// The view of an x domain: its centre on the x axis and its width.
fn domain_view((start, end): (f64, f64)) -> ZoomView {
    ZoomView::new((start / 2.0 + end / 2.0, 0.0), end - start)
}

/// The smallest value of `f` within `step` of `around`, inside 0–1, by
/// golden-section search: the sampled minimum, refined.
fn refine(around: f64, step: f64, f: impl Fn(f64) -> f64) -> f64 {
    const INVERSE_PHI: f64 = 0.618_033_988_749_895;
    let (mut a, mut b) =
        ((around - step).max(0.0), (around + step).min(1.0));
    let mut c = b - (b - a) * INVERSE_PHI;
    let mut d = a + (b - a) * INVERSE_PHI;
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..32 {
        if fc < fd {
            (b, d, fd) = (d, c, fc);
            c = b - (b - a) * INVERSE_PHI;
            fc = f(c);
        } else {
            (a, c, fc) = (c, d, fd);
            d = a + (b - a) * INVERSE_PHI;
            fd = f(d);
        }
    }
    fc.min(fd)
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
    /// Fits a ceiling from `start` to `end`, positive heights above the
    /// baseline, that stays at least 2.5% above `needed(progress)`, the
    /// height the data needs at each progress, sampled 999 times. `needed`
    /// returns `None` if the fit should fail; 0 or less constrains
    /// nothing. [`fit_price_ceiling`] fits one to the data visible along
    /// a zoom; another caller can leave data out.
    ///
    /// Returns `None` if an end isn't positive and finite, or the fit
    /// isn't finite.
    ///
    /// # Examples
    ///
    /// ```
    /// use scenery_chart::PriceCeiling;
    /// // A peak of 30 halfway between ends of 20 and 10.
    /// let ceiling = PriceCeiling::between(20.0, 10.0, |p| {
    ///     Some(if (p - 0.5).abs() < 0.1 { 30.0 } else { 0.0 })
    /// })
    /// .unwrap();
    /// assert!(ceiling.at(0.5) >= 30.0);
    /// assert_eq!((ceiling.at(0.0), ceiling.at(1.0)), (20.0, 10.0));
    /// ```
    pub fn between(
        start: f64,
        end: f64,
        needed: impl Fn(f64) -> Option<f64>,
    ) -> Option<Self> {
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
            let needed = needed(progress)? * 1.025;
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
        (fit.exponent.is_finite() && fit.extra.is_finite())
            .then_some(fit)
    }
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
    let high =
        |progress| series.extent(path.at(progress)).map(|e| e.1);
    let start = high(0.0)? * (1.0 + headroom);
    let end = high(1.0)? * (1.0 + headroom);
    PriceCeiling::between(start, end, high)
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
