//! Charts driven by sources, with retained ticks planned from the baked timeline.

mod active_ticks;
use active_ticks::ActiveTicks;

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use scenery_2d::{Clip, Feather, Insert, Mask, NodeId};
use scenery_chart::{AreaPoint, Curve, Lines, Scale, Series};

use super::{
    Axis, BezPath, Color, FontFamily, Group, Handle, Model2d, Object,
    Path, Plot, Point, Rect, Spawn, Text, TextStyle, Vec2,
};
use crate::{BindingDependency, Computed, Scene, Source, World};

impl<X, Y> Plot<X, Y>
where
    X: Scale + Clone + PartialEq + Send + Sync + 'static,
    Y: Scale + Clone + PartialEq + Send + Sync + 'static,
{
    /// Follows a source of plots, rebuilding paths only when its scales change.
    pub fn follow<M: Model2d>(
        source: impl Source<World<M>, Value = Self>,
    ) -> AnimatedPlot<X, Y, M> {
        AnimatedPlot {
            source: crate::computed(source, std::convert::identity),
        }
    }
}

/// A source of plots whose paths follow its current scales in fixed canvas coordinates.
#[derive(Debug)]
pub struct AnimatedPlot<X, Y, M: Model2d = scenery_2d::World> {
    source: Computed<World<M>, Plot<X, Y>>,
}

impl<X, Y, M> AnimatedPlot<X, Y, M>
where
    X: Scale + Clone + PartialEq + Send + Sync + 'static,
    Y: Scale + Clone + PartialEq + Send + Sync + 'static,
    M: Model2d,
{
    /// A line through the visible part of ordered samples, with fixed stroke width.
    ///
    /// It reaches a sample or two past the visible x domain, so a smooth
    /// curve keeps its shape as the domain moves; clip it to the plot.
    ///
    /// # Panics
    /// If sample x coordinates are not in increasing order.
    #[track_caller]
    pub fn line(
        &self,
        points: impl Into<Arc<[Point]>>,
        curve: Curve,
    ) -> Object<Path, M> {
        self.path(points.into(), curve, None)
    }

    /// An area from ordered samples down to `baseline`, clipped by the caller's group.
    ///
    /// Like [`line`](Self::line), it reaches past the visible x domain.
    ///
    /// # Panics
    /// If sample x coordinates are not in increasing order.
    #[track_caller]
    pub fn area(
        &self,
        points: impl Into<Arc<[Point]>>,
        baseline: f64,
        curve: Curve,
    ) -> Object<Path, M> {
        self.path(points.into(), curve, Some(baseline))
    }

    #[track_caller]
    fn path(
        &self,
        points: Arc<[Point]>,
        curve: Curve,
        baseline: Option<f64>,
    ) -> Object<Path, M> {
        let _ = Series::new(&points);
        let source = self.source.clone();
        let mut object = Path::from_bez_path(BezPath::new());
        object.on_insert(
            // The key `.geometry(..)` uses, so setting it replaces this.
            motiongfx::path!(Spawn::<Path>.kind.geometry)
                .field
                .untyped(),
            move |scene, handle| {
                let points = points.clone();
                let mut lines = Lines::new(curve);
                scene.bind_world(
                    vec![BindingDependency::object::<
                        _,
                        scenery_2d::Path,
                    >(handle.id())],
                    &source,
                    move |world, plot| {
                        draw(
                            world, handle, &points, &mut lines,
                            baseline, &plot,
                        );
                    },
                );
            },
        );
        object
    }

    /// Draws `line`, already in the scene, as a [`line`](Self::line) up
    /// to the `reveal`ed x, with tips that follow its curve: the start tip
    /// at the data's start, the end tip at the reveal. Each faces along
    /// the curve; one past the drawn window sits where the data puts it,
    /// off the plot.
    ///
    /// The line and its tips belong in `tips.group`, whose clip this keeps
    /// as the plot grown by each tip's reach, at its current scale, less
    /// how far its centre is from that edge: a tip on the edge is whole,
    /// and one leaving shrinks out with the line, which only shows past
    /// the edge under it.
    #[track_caller]
    pub(crate) fn bind_tipped_line(
        &self,
        scene: &mut Scene<M>,
        handle: Handle<Path>,
        points: Arc<[Point]>,
        curve: Curve,
        reveal: Computed<World<M>, f64>,
        tips: SeriesTips,
    ) {
        let _ = Series::new(&points);
        let source = self.source.clone();
        let SeriesTips {
            group,
            bounds,
            ends,
            half_width,
        } = tips;
        let mut lines = Lines::new(curve);
        let mut targets = vec![
            BindingDependency::object::<_, scenery_2d::Path>(
                handle.id(),
            ),
            BindingDependency::object::<_, Clip>(group),
        ];
        targets.extend(ends.iter().flatten().map(|&(id, _)| {
            BindingDependency::object::<_, scenery_2d::Transform>(id)
        }));
        // The whole visible curve, rebuilt only when the plot
        // changes; the line is a prefix of it, up to the reveal.
        let mut full = BezPath::new();
        let mut drawn: Option<Plot<X, Y>> = None;
        scene.bind_world(
            targets,
            (&source, &reveal),
            move |world, (plot, reveal)| {
                if drawn.as_ref() != Some(&plot) {
                    let window =
                        visible(&points, &plot, curve).iter();
                    lines.line(
                        window.map(|p| plot.point(p.x, p.y)),
                        &mut full,
                    );
                    drawn = Some(plot.clone());
                }
                let (first, last) =
                    (points[0].x, points[points.len() - 1].x);
                let at = [first, reveal.clamp(first, last)]
                    .map(|x| (x, plot.x().map(x)));
                let canvas = world.model_mut().canvas_mut();
                let line = Arc::make_mut(
                    &mut canvas
                        .get_mut(handle.id())
                        .expect("chart path exists")
                        .geometry,
                );
                prefix(&full, at[1].1, line);
                let mut clip = bounds;
                for ((end, (x, canvas_x)), backwards) in
                    ends.into_iter().zip(at).zip([true, false])
                {
                    let Some((id, reach)) = end else {
                        continue;
                    };
                    let (position, facing) =
                        match on_curve(&full, canvas_x) {
                            Some((_, point, facing)) => {
                                (point, facing)
                            }
                            // Rare, so the data is only checked
                            // here.
                            None => off_window(
                                &Series::new(&points),
                                &plot,
                                x,
                            ),
                        };
                    let facing =
                        if backwards { -facing } else { facing };
                    let transform = canvas
                        .transform_mut(id)
                        .expect("chart tip exists");
                    transform.position = position;
                    transform.rotation = facing.y.atan2(facing.x);
                    // An animated scale resizes the tip, but not the
                    // line's end under it.
                    let reach = (reach * transform.scale.abs())
                        .max(half_width);
                    clip = grown(clip, bounds, position, reach);
                }
                canvas
                    .clip_mut(group)
                    .expect("tipped series group is clipped")
                    .rect = clip;
            },
        );
    }
}

/// A tipped series' group, the plot it is clipped to, its tips (each
/// object and how far it reaches from its centre at scale 1), and half
/// its line's width.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SeriesTips {
    pub group: NodeId,
    pub bounds: Rect,
    pub ends: [Option<(NodeId, f64)>; 2],
    pub half_width: f64,
}

/// `clip` grown so a tip centred at `centre`, reaching `reach`, shows
/// whole while its centre is inside `bounds`, and shrinks out as it
/// leaves: past each edge, by its reach less how far its centre is from
/// that edge. The line under the tip is all that shows past the edge.
fn grown(
    clip: Rect,
    bounds: Rect,
    centre: Point,
    reach: f64,
) -> Rect {
    let room = |distance: f64| (reach - distance.abs()).max(0.0);
    Rect::new(
        clip.x0.min(bounds.x0 - room(centre.x - bounds.x0)),
        clip.y0.min(bounds.y0 - room(centre.y - bounds.y0)),
        clip.x1.max(bounds.x1 + room(centre.x - bounds.x1)),
        clip.y1.max(bounds.y1 + room(centre.y - bounds.y1)),
    )
}

/// Sets `out` to `full` up to where it reaches canvas x `x`: all of it
/// if it never gets there, none if it starts past it.
fn prefix(full: &BezPath, x: f64, out: &mut BezPath) {
    use kurbo::{ParamCurve, PathEl};
    out.truncate(0);
    let elements = full.elements();
    match on_curve(full, x) {
        Some(((seg, t), _, _)) => {
            out.extend(elements[..seg].iter().copied());
            if let Some(segment) = full.get_seg(seg)
                && t > 0.0
            {
                out.push(segment.subsegment(0.0..t).as_path_el());
            }
        }
        None => {
            if let (Some(first), Some(last)) = (
                elements.first().and_then(PathEl::end_point),
                elements.last().and_then(PathEl::end_point),
            ) && (last.x >= first.x) == (x >= last.x)
            {
                // Past the far end: everything; before the start: nothing.
                out.extend(elements.iter().copied());
            }
        }
    }
}

/// Rebuilds chart path `handle`'s geometry for `plot`: the samples of
/// `points` its curve needs over the visible domain, as a line, or as an
/// area down to `baseline`.
fn draw<X: Scale, Y: Scale, M: Model2d>(
    world: &mut World<M>,
    handle: Handle<Path>,
    points: &[Point],
    lines: &mut Lines,
    baseline: Option<f64>,
    plot: &Plot<X, Y>,
) {
    let window = visible(points, plot, lines.curve()).iter();
    let path = Arc::make_mut(
        &mut world
            .model_mut()
            .canvas_mut()
            .get_mut(handle.id())
            .expect("chart path exists")
            .geometry,
    );
    if let Some(baseline) = baseline {
        let base = plot.y().map(baseline);
        lines.area(
            window.map(|p| {
                AreaPoint::vertical(
                    plot.x().map(p.x),
                    plot.y().map(p.y),
                    base,
                )
            }),
            path,
        );
    } else {
        lines.line(window.map(|p| plot.point(p.x, p.y)), path);
    }
}

/// The samples of `points` drawing `curve` over `plot`'s visible domain
/// needs.
fn visible<'a, X: Scale, Y: Scale>(
    points: &'a [Point],
    plot: &Plot<X, Y>,
    curve: Curve,
) -> &'a [Point] {
    let (a, b) = plot.x().domain();
    // Checked when the line or area was made.
    Series::from_sorted(points)
        .curve_window((a.min(b), a.max(b)), curve)
}

/// Where `path`, a chart line running one way in x, reaches canvas x
/// `x`, as its segment's element index and how far along it, the point,
/// and the direction it runs there; `None` if it never does.
fn on_curve(
    path: &BezPath,
    x: f64,
) -> Option<((usize, f64), Point, Vec2)> {
    use kurbo::{ParamCurve, PathEl, PathSeg};
    let elements = path.elements();
    let end_x =
        |el: &PathEl| el.end_point().map_or(f64::NAN, |p| p.x);
    let (first, last) = (elements.first()?, elements.last()?);
    let (a, b) = (end_x(first), end_x(last));
    if !(a.min(b) <= x && x <= a.max(b)) {
        return None;
    }
    // A chart line is one subpath with x in order, so the segment holding
    // `x` is found by halving: one per sample would scan the window.
    let rising = b >= a;
    let index = 1 + elements[1..].partition_point(|el| {
        if rising { end_x(el) < x } else { end_x(el) > x }
    });
    let index = index.min(elements.len() - 1);
    let seg = path.get_seg(index)?;
    let (a, b) = (seg.start().x, seg.end().x);
    let t = match seg {
        PathSeg::Line(_) if a != b => (x - a) / (b - a),
        PathSeg::Line(_) => 0.0,
        // Monotone in x between samples, so halving finds the crossing.
        _ => {
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..40 {
                let mid = 0.5 * (lo + hi);
                if (seg.eval(mid).x < x) == rising {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            0.5 * (lo + hi)
        }
    };
    let t = t.clamp(0.0, 1.0);
    let facing = match seg {
        PathSeg::Line(line) => line.p1 - line.p0,
        _ => {
            let step = 1e-4;
            seg.eval((t + step).min(1.0))
                - seg.eval((t - step).max(0.0))
        }
    };
    let facing = if facing.hypot2() > 1e-18 {
        facing
    } else {
        seg.end() - seg.start()
    };
    Some(((index, t), seg.eval(t), facing))
}

/// Where data x `x` is on the canvas, and the direction the data runs
/// there, for a tip beyond the drawn window: off the plot, so the data's
/// straight segments place it closely enough.
fn off_window<X: Scale, Y: Scale>(
    data: &Series<'_>,
    plot: &Plot<X, Y>,
    x: f64,
) -> (Point, Vec2) {
    let at = |x: f64| {
        let y = data.y_at(x).expect("tips are within the data");
        plot.point(x, y)
    };
    let points = data.points();
    let span = points[points.len() - 1].x - points[0].x;
    let step = span.max(f64::MIN_POSITIVE) * 1e-6;
    let (from, to) = (
        x.max(points[0].x + step) - step,
        x.min(points[points.len() - 1].x - step) + step,
    );
    let facing = at(to) - at(from);
    (at(x), facing)
}

/// A planned tick's current position-independent styling inputs.
#[derive(Clone, Copy, Debug)]
pub struct Tick<'a> {
    /// The tick's data value.
    pub value: f64,
    /// Its label, laid out once for this value/label identity.
    pub label: &'a str,
    /// Presence from zero to one, independent of playback history.
    pub presence: f64,
    /// The coarsest data interval at which this tick was selected during planning.
    pub level: f64,
    /// That interval's current spacing in canvas units.
    pub spacing: f64,
}

/// Colours, stroke width and separate grid/label opacity for a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickLook {
    grid: Color,
    label: Color,
    width: f64,
    grid_opacity: f64,
    label_opacity: f64,
}
impl Default for TickLook {
    fn default() -> Self {
        Self {
            grid: Color::WHITE,
            label: Color::WHITE,
            width: 1.0,
            grid_opacity: 1.0,
            label_opacity: 1.0,
        }
    }
}
impl TickLook {
    /// White one-unit lines and white labels at full opacity.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Grid and tick-mark colour.
    #[must_use]
    pub fn grid(self, grid: Color) -> Self {
        Self { grid, ..self }
    }
    /// Label colour.
    #[must_use]
    pub fn label(self, label: Color) -> Self {
        Self { label, ..self }
    }
    /// Grid and tick-mark stroke width in canvas units.
    #[must_use]
    pub fn width(self, width: f64) -> Self {
        Self { width, ..self }
    }
    /// Both line and label opacity.
    #[must_use]
    pub fn opacity(self, opacity: f64) -> Self {
        Self {
            grid_opacity: opacity,
            label_opacity: opacity,
            ..self
        }
    }
    /// Line opacity, independently of the labels.
    #[must_use]
    pub fn grid_opacity(self, grid_opacity: f64) -> Self {
        Self {
            grid_opacity,
            ..self
        }
    }
    /// Label opacity, independently of the lines.
    #[must_use]
    pub fn label_opacity(self, label_opacity: f64) -> Self {
        Self {
            label_opacity,
            ..self
        }
    }
}

type Formatter<S> =
    Arc<dyn Fn(&S, &[f64]) -> <S as Scale>::Format + Send + Sync>;
type Look = Arc<dyn for<'a> Fn(Tick<'a>) -> TickLook + Send + Sync>;

/// How marks anchored to an axis position, such as tick labels, leave
/// the plot as their position moves past its edge, for a
/// [`LineChart`](super::LineChart) or an [`AnimatedAxis`].
///
/// Either way, a mark is fully shown while its position is inside the
/// plot, including on its edge, and how it looks depends only on where it
/// is, not on how the view got there. Grid lines are clipped to the plot
/// itself.
///
/// # Examples
///
/// ```
/// use scenery_motiongfx::canvas::{ChartAxis, LineChart, PlotEdge, Point, Scene};
///
/// let data = [Point::new(0.0, 2.0), Point::new(10.0, 5.0)];
/// // Ticks fade past the edge, except x's labels, which slide under a
/// // soft window like a scrolling price chart's.
/// let mut scene = Scene::new();
/// scene.add(
///     LineChart::new(data)
///         .plot_edge(PlotEdge::Fade(12.0))
///         .x(ChartAxis::linear().plot_edge(PlotEdge::Window(24.0))),
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum PlotEdge {
    /// Fade out over this many canvas units past the edge; 0 hides a
    /// mark as soon as its position leaves the plot. Nothing is cut, and
    /// a view at rest shows only ticks inside the plot.
    Fade(f64),
    /// Show labels and marks through a window, the plot widened by half
    /// a tick spacing along the axis, with edges feathered over this
    /// many canvas units (0 cuts them), so they slide out of view like a
    /// scrolling price chart. A label on the edge is whole; one just
    /// past it can show cut off.
    Window(f64),
}

impl Default for PlotEdge {
    /// [`Fade`](Self::Fade) over 16 canvas units.
    fn default() -> Self {
        Self::Fade(16.0)
    }
}

impl PlotEdge {
    /// The edge, checked.
    ///
    /// # Panics
    ///
    /// If its width is negative or not finite.
    #[track_caller]
    pub(super) fn validated(self) -> Self {
        let (Self::Fade(width) | Self::Window(width)) = self;
        assert!(
            width.is_finite() && width >= 0.0,
            "a plot edge's width must be finite and nonnegative, got {width}"
        );
        self
    }

    /// A mark's presence at `along`, given the plot's `edges` along the
    /// axis: how far it is past them decides.
    fn presence(self, (low, high): (f64, f64), along: f64) -> f64 {
        match self {
            Self::Fade(width) => {
                let past = (low - along).max(along - high);
                if past <= ON_EDGE {
                    1.0
                } else if width <= 0.0 {
                    0.0
                } else {
                    1.0 - smooth(past / width)
                }
            }
            Self::Window(_) => 1.0,
        }
    }

    /// How far past the plot's edge a mark can still show, given the
    /// axis's tick spacing. Through a window, that's its half spacing
    /// and the outer half of its feather, plus a label's half-width,
    /// under half a spacing or neighbouring labels would overlap.
    fn reach(self, spacing: f64) -> f64 {
        match self {
            Self::Fade(width) => width,
            Self::Window(feather) => spacing + feather / 2.0,
        }
    }
}

/// A tick within this many canvas units past an edge counts as on it: a
/// domain animated onto the edge can land a rounding error either side.
const ON_EDGE: f64 = 1e-6;

/// How an axis chooses its ticks as its view moves: re-chosen to stay
/// about a distance apart, or kept at the same values like objects under
/// a camera.
///
/// | Choice | Zooming in or out |
/// |---|---|
/// | [`spacing`](Self::spacing) | Re-chosen to stay about this far apart; finer or coarser steps fade in and out |
/// | [`fixed`](Self::fixed) | The step the starting view takes at this spacing, kept: ticks spread apart zooming in and crowd together zooming out |
/// | [`every`](Self::every) | A tick every given step, kept |
/// | [`at`](Self::at) | Only the given values |
///
/// Kept ticks crowd together on a large zoom out: use
/// [`spacing`](Self::spacing) for an axis that zooms far. Their labels
/// keep the format of the starting view.
///
/// # Examples
///
/// ```
/// use scenery_chart::Interval;
/// use scenery_motiongfx::canvas::{ChartAxis, LineChart, Point, Ticks};
///
/// let data = [(0.0, 2.0), (100.0, 5.0)].map(Point::from);
/// let chart = LineChart::<_, _>::new(data)
///     .x(ChartAxis::linear().ticks(Ticks::every(10.0)))
///     .y(ChartAxis::linear().ticks(Ticks::fixed(80.0)));
/// let quarters: Ticks<scenery_chart::Time> = Ticks::every(Interval::months(3));
/// ```
#[derive(Clone, Debug)]
pub struct Ticks<S: Scale>(Choice<S>);

#[derive(Clone, Debug)]
enum Choice<S: Scale> {
    Spacing(f64),
    Fixed(f64),
    Every(S::Step),
    At(Arc<[f64]>),
}

impl<S: Scale> Ticks<S> {
    /// Ticks about `spacing` canvas units apart, re-chosen as the view
    /// moves, at round values: finer as it zooms in, coarser as it zooms
    /// out.
    ///
    /// # Panics
    ///
    /// If `spacing` is not finite and positive.
    #[must_use]
    #[track_caller]
    pub fn spacing(spacing: f64) -> Self {
        Self(Choice::Spacing(Self::checked(spacing)))
    }

    /// The ticks the starting view takes about `spacing` canvas units
    /// apart, at that step for the whole scene.
    ///
    /// # Panics
    ///
    /// If `spacing` is not finite and positive.
    #[must_use]
    #[track_caller]
    pub fn fixed(spacing: f64) -> Self {
        Self(Choice::Fixed(Self::checked(spacing)))
    }

    /// A tick every `step`: data units on a linear or power axis, a
    /// [`LogStep`](scenery_chart::LogStep) on a log axis, an
    /// `scenery_chart::Interval` on a time axis (the `time` feature).
    #[must_use]
    pub fn every(step: S::Step) -> Self {
        Self(Choice::Every(step))
    }

    /// Ticks at exactly `values`, as D3's `tickValues`.
    ///
    /// # Panics
    ///
    /// If a value is not finite.
    #[must_use]
    #[track_caller]
    pub fn at(values: impl IntoIterator<Item = f64>) -> Self {
        let values: Arc<[f64]> = values.into_iter().collect();
        assert!(
            values.iter().all(|value| value.is_finite()),
            "tick values must be finite, got {values:?}"
        );
        Self(Choice::At(values))
    }

    #[track_caller]
    fn checked(spacing: f64) -> f64 {
        assert!(
            spacing.is_finite() && spacing > 0.0,
            "tick spacing must be finite and positive, got {spacing}"
        );
        spacing
    }

    /// About how many ticks fit along `length` canvas units, for the
    /// choices that space them; `None` for the others.
    pub(super) fn count(&self, length: f64) -> Option<f64> {
        match self.0 {
            Choice::Spacing(spacing) | Choice::Fixed(spacing) => {
                Some((length / spacing).max(2.0))
            }
            Choice::Every(_) | Choice::At(_) => None,
        }
    }

    /// The step or values given to keep, whatever the starting view;
    /// `None` for ticks chosen by spacing.
    pub(super) fn given(&self) -> Option<Kept<S>> {
        match &self.0 {
            Choice::Spacing(_) | Choice::Fixed(_) => None,
            Choice::Every(step) => Some(Kept::Every(step.clone())),
            Choice::At(values) => Some(Kept::At(values.clone())),
        }
    }

    /// The step these ticks keep, or the values; `None` to re-choose
    /// them, given `scale` at the start and its tick count.
    fn kept(&self, scale: &S, count: f64) -> Option<Kept<S>> {
        match &self.0 {
            Choice::Spacing(_) => None,
            Choice::Fixed(_) => {
                scale.tick_step(count).map(Kept::Every)
            }
            Choice::Every(step) => Some(Kept::Every(step.clone())),
            Choice::At(values) => Some(Kept::At(values.clone())),
        }
    }
}

/// Ticks an axis keeps as its view moves: at a step, or at given values.
#[derive(Clone, Debug)]
pub(super) enum Kept<S: Scale> {
    Every(S::Step),
    At(Arc<[f64]>),
}

impl<S: Scale> Kept<S> {
    /// The ticks in `scale`'s domain, into `out`.
    pub(super) fn ticks(&self, scale: &S, out: &mut Vec<f64>) {
        match self {
            Self::Every(step) => scale.ticks_every(step, out),
            Self::At(values) => {
                let (a, b) = scale.domain();
                let (low, high) = (a.min(b), a.max(b));
                out.clear();
                out.extend(
                    values
                        .iter()
                        .filter(|v| (low..=high).contains(*v)),
                );
            }
        }
    }

    /// The canvas distance between neighbouring ticks in `scale`'s view,
    /// or its range's length with fewer than two.
    fn spacing(&self, scale: &S, scratch: &mut Vec<f64>) -> f64 {
        self.ticks(scale, scratch);
        let mut positions: Vec<f64> =
            scratch.iter().map(|&tick| scale.map(tick)).collect();
        positions.sort_by(f64::total_cmp);
        positions
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .filter(|gap| *gap > 0.0)
            .min_by(f64::total_cmp)
            .unwrap_or_else(|| {
                let (a, b) = scale.range();
                (b - a).abs()
            })
    }
}

/// An animated axis whose tick objects are created during scene compilation.
///
/// Add it like an object. It returns a group handle for moving or fading the
/// whole axis; tick fonts and stroke widths remain in canvas units.
pub struct AnimatedAxis<S: Scale, M: Model2d = scenery_2d::World> {
    axis: Axis<S>,
    source: Computed<World<M>, S>,
    margin: f64,
    filter: Option<Arc<dyn Fn(f64) -> bool + Send + Sync>>,
    format: Option<Formatter<S>>,
    look: Look,
    fade: Duration,
    density: Option<(f64, f64)>,
    grid_clip: Option<Rect>,
    /// Ticks kept as the view moves; `None` to re-choose them.
    kept: Option<Kept<S>>,
    edge: PlotEdge,
    family: FontFamily,
    label_style: Option<TextStyle<M>>,
    label_opacity: f64,
}

impl<S: Scale, M: Model2d> std::fmt::Debug for AnimatedAxis<S, M> {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_struct("AnimatedAxis")
            .field("margin", &self.margin)
            .field("fade", &self.fade)
            .finish_non_exhaustive()
    }
}

impl<S> Axis<S>
where
    S: Scale + Clone + PartialEq + Send + Sync + 'static,
    S::Format: Clone + Send + Sync + 'static,
{
    /// Follows `scale`, planning keyed tick lifetimes from its baked animation.
    ///
    /// The axis adds grid lines, tick marks and labels. Add its static
    /// [`line`](Axis::line) separately if a domain edge is wanted.
    ///
    /// # Examples
    /// ```
    /// use scenery_chart::Linear;
    /// use scenery_motiongfx::{Animate, signal};
    /// use scenery_motiongfx::canvas::{Axis, Scene, Side};
    /// let high = signal(100.0);
    /// let scale = high.map(|high| Linear::new((0.0, high), (0.0, 400.0)));
    /// let mut scene = Scene::new();
    /// scene.add(Axis::new(Linear::new((0.0, 100.0), (0.0, 400.0)), Side::Left)
    ///     .ticks(5.0).follow(&scale));
    /// let _compiled = scene.compile([high.to(200.0)]);
    /// ```
    pub fn follow<M: Model2d>(
        self,
        scale: impl Source<World<M>, Value = S>,
    ) -> AnimatedAxis<S, M> {
        AnimatedAxis {
            axis: self,
            source: crate::computed(scale, std::convert::identity),
            margin: 0.0,
            filter: None,
            format: None,
            look: Arc::new(|tick| {
                TickLook::new().opacity(tick.presence)
            }),
            fade: Duration::from_millis(220),
            density: None,
            grid_clip: None,
            kept: None,
            edge: PlotEdge::default(),
            family: FontFamily::default(),
            label_style: None,
            label_opacity: 1.0,
        }
    }
}

impl<S: Scale, M: Model2d> AnimatedAxis<S, M> {
    /// Excludes ticks within `margin` canvas units of either range edge.
    ///
    /// # Panics
    /// If the margin is negative or not finite.
    #[must_use]
    #[track_caller]
    pub fn margin(self, margin: f64) -> Self {
        assert!(
            margin.is_finite() && margin >= 0.0,
            "tick margin must be finite and nonnegative, got {margin}"
        );
        Self { margin, ..self }
    }
    /// Keeps only values accepted by `filter`, such as positive price ticks.
    #[must_use]
    pub fn filter(
        self,
        filter: impl Fn(f64) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            filter: Some(Arc::new(filter)),
            ..self
        }
    }
    /// Chooses a format from the current scale and its selected tick values.
    #[must_use]
    pub fn format_with(
        self,
        format: impl Fn(&S, &[f64]) -> S::Format + Send + Sync + 'static,
    ) -> Self {
        Self {
            format: Some(Arc::new(format)),
            ..self
        }
    }
    /// Styles visible ticks when their scale or planned presence changes.
    ///
    /// Ticks at zero presence skip this callback. Settled holds do not
    /// evaluate tick styles or write tick objects.
    #[must_use]
    pub fn look(
        self,
        look: impl for<'a> Fn(Tick<'a>) -> TickLook
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            look: Arc::new(look),
            ..self
        }
    }
    /// Half-duration of the fade for ticks added or dropped as their
    /// spacing changes, 220 milliseconds by default. Ticks moving past the
    /// plot's edge follow its [`plot_edge`](Self::plot_edge) instead.
    #[must_use]
    pub fn fade(self, fade: Duration) -> Self {
        Self { fade, ..self }
    }
    /// Uses spacing-based presence: zero at `hidden`, full at `visible` canvas units.
    ///
    /// # Panics
    /// If the thresholds are not finite, nonnegative and increasing.
    #[must_use]
    #[track_caller]
    pub fn density(self, hidden: f64, visible: f64) -> Self {
        assert!(
            hidden.is_finite()
                && visible.is_finite()
                && hidden >= 0.0
                && visible > hidden,
            "density thresholds must increase, got {hidden}..{visible}"
        );
        Self {
            density: Some((hidden, visible)),
            ..self
        }
    }
    /// Clips grid lines in the axis group's own coordinates.
    #[must_use]
    pub fn grid_clip(self, grid_clip: Rect) -> Self {
        Self {
            grid_clip: Some(grid_clip),
            ..self
        }
    }
    /// How the axis chooses its ticks as its view moves: about the
    /// axis's tick count, re-chosen, by default. A spacing replaces that
    /// count.
    #[must_use]
    pub fn ticks(mut self, ticks: Ticks<S>) -> Self {
        let (a, b) = self.axis.scale.range();
        if let Some(count) = ticks.count((b - a).abs()) {
            self.axis.count = count;
        }
        self.kept = ticks.kept(&self.axis.scale, self.axis.count);
        self
    }

    /// The canvas distance between ticks in the starting view.
    fn starting_spacing(&self) -> f64 {
        match &self.kept {
            Some(kept) => {
                kept.spacing(&self.axis.scale, &mut Vec::new())
            }
            None => spacing(&self.axis.scale, self.axis.count),
        }
    }

    /// How ticks leave as they move past the edge of the axis's range:
    /// [`PlotEdge::Fade`] over 16 canvas units by default.
    ///
    /// # Panics
    ///
    /// If its width is negative or not finite.
    #[must_use]
    #[track_caller]
    pub fn plot_edge(self, edge: PlotEdge) -> Self {
        Self {
            edge: edge.validated(),
            ..self
        }
    }
    /// The labels' font, or an array of fallbacks: the scene's, unless
    /// told otherwise.
    #[must_use]
    pub fn font_family(self, family: impl Into<FontFamily>) -> Self {
        Self {
            family: family.into(),
            ..self
        }
    }

    /// Apply a fixed text style to planned labels, including their layout metrics.
    ///
    /// # Panics
    /// If the style contains reactive inputs; planned labels require fixed metrics.
    #[track_caller]
    pub fn label_style(mut self, style: &TextStyle<M>) -> Self {
        assert!(
            style.is_fixed(),
            "planned axis labels require a fixed text style"
        );
        let text: Object<Text, M> = Text::new("").style(style);
        self.axis.label_size = text.state().kind.layout.size;
        self.label_opacity = text.state().opacity;
        self.family = text.state().kind.layout.family.clone();
        let color = text.state().kind.fill;
        let look = self.look;
        self.look = Arc::new(move |tick| look(tick).label(color));
        self.label_style = Some(style.clone());
        self
    }
}

/// One stretch of time a tick is planned in.
#[derive(Debug)]
struct Span {
    start: f64,
    end: f64,
    /// Whether it fades in around `start`, as a tick added by a spacing
    /// change does, rather than starting there: a tick reaching the
    /// plot's edge shows by its position instead.
    fade_in: bool,
    /// Whether it fades out around `end`, likewise.
    fade_out: bool,
}

impl Span {
    /// When it shows, fades included, within `0..=duration`.
    fn shown(&self, fade: f64, duration: f64) -> (f64, f64) {
        let start = if self.start.is_infinite() || !self.fade_in {
            self.start
        } else {
            (self.start - fade).max(0.0)
        };
        let end = if self.end.is_infinite() || !self.fade_out {
            self.end
        } else {
            (self.end + fade).min(duration)
        };
        (start, end)
    }

    /// Its presence at `time`: 1 inside it, easing in and out over its
    /// fades.
    fn presence(&self, time: f64, fade: f64, duration: f64) -> f64 {
        let (start, end) = self.shown(fade, duration);
        let enter = if self.start.is_infinite() || !self.fade_in {
            f64::from(time >= start)
        } else {
            smooth(
                (time - start)
                    / ((self.start + fade).min(duration) - start)
                        .max(1e-9),
            )
        };
        let exit = if self.end.is_infinite() || !self.fade_out {
            f64::from(time < end)
        } else {
            let exit_start = (self.end - fade).max(0.0);
            1.0 - smooth(
                (time - exit_start) / (end - exit_start).max(1e-9),
            )
        };
        enter * exit
    }
}

#[derive(Debug)]
struct PlannedTicks {
    tracks: Vec<Track>,
    duration: f64,
    fades: Vec<(f64, f64)>,
}

impl PlannedTicks {
    fn fade_time(&self, time: f64) -> f64 {
        let index =
            self.fades.partition_point(|&(_, end)| end <= time);
        let Some(&(start, _)) = self.fades.get(index) else {
            return self.duration;
        };
        if time < start {
            // Presence is constant between fades, including instantaneous steps.
            let previous =
                index.checked_sub(1).map_or(0.0, |i| self.fades[i].1);
            return previous + (start - previous) / 2.0;
        }
        time
    }
}

fn fade_windows(
    tracks: &[Track],
    duration: f64,
    fade: f64,
) -> Vec<(f64, f64)> {
    let fade = fade.min(duration / 4.0);
    let mut windows = Vec::new();
    for span in tracks.iter().flat_map(|track| &track.spans) {
        for (edge, fades) in
            [(span.start, span.fade_in), (span.end, span.fade_out)]
        {
            if edge.is_finite() {
                // A step is a window of no length, so the clock reads a
                // time on the right side of it.
                let fade = if fades { fade } else { 0.0 };
                let start = (edge - fade).max(0.0);
                let end = (edge + fade).min(duration);
                if start <= end {
                    windows.push((start, end));
                }
            }
        }
    }
    windows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut count = 0;
    for index in 0..windows.len() {
        let (start, end) = windows[index];
        if count > 0 && start <= windows[count - 1].1 {
            windows[count - 1].1 = windows[count - 1].1.max(end);
        } else {
            windows[count] = (start, end);
            count += 1;
        }
    }
    windows.truncate(count);
    windows.shrink_to_fit();
    windows
}

fn timed_presence(
    spans: &[Span],
    time: f64,
    duration: f64,
    fade: f64,
) -> f64 {
    if time <= 0.0 {
        return f64::from(
            spans.iter().any(|span| span.start == f64::NEG_INFINITY),
        );
    }
    if time >= duration {
        return f64::from(
            spans.iter().any(|span| span.end == f64::INFINITY),
        );
    }
    let fade = fade.min(duration / 4.0);
    spans
        .iter()
        .map(|span| span.presence(time, fade, duration))
        .fold(0.0, f64::max)
}
#[derive(Debug)]
struct Track {
    value: f64,
    label: Arc<str>,
    level: f64,
    spans: Vec<Span>,
    grid: Option<scenery_2d::Id<scenery_2d::Path>>,
    mark: Option<scenery_2d::Id<scenery_2d::Path>>,
    text: Option<scenery_2d::Id<scenery_2d::Text>>,
}

impl Track {
    fn hide(&self, world: &mut scenery_2d::World) {
        for id in [
            self.grid.map(NodeId::from),
            self.mark.map(NodeId::from),
            self.text.map(NodeId::from),
        ]
        .into_iter()
        .flatten()
        {
            if world.active(id) == Some(&true) {
                world.set_active(id, false);
            }
        }
    }
}

impl<S, M> Insert<Scene<M>> for AnimatedAxis<S, M>
where
    S: Scale + Clone + PartialEq + Send + Sync + 'static,
    S::Format: Clone + Send + Sync + 'static,
    M: Model2d,
{
    type Output = Handle<Group>;
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> Self::Output {
        let root = Group::new().insert(scene, parent);
        let grid = scene.add_to(root, Group::new());
        let labels = scene
            .add_to(root, Group::new().opacity(self.label_opacity));
        // Through a window, tick marks get a group to show through it as
        // labels do; otherwise they sit in the root.
        let window = match self.edge {
            PlotEdge::Window(feather) => {
                let rect = self.axis.window(
                    edges(&self.axis.scale, self.margin),
                    self.starting_spacing() / 2.0,
                );
                let along = if self.axis.side.horizontal() {
                    Feather::xy(feather, 0.0)
                } else {
                    Feather::xy(0.0, feather)
                };
                Some(Mask::rect(rect).feather(along))
            }
            PlotEdge::Fade(_) => None,
        };
        let marks = if window.is_some() && self.axis.tick_size != 0.0
        {
            scene.add_to(root, Group::new())
        } else {
            root
        };
        let canvas = scene.model_mut().canvas_mut();
        let clip = |rect| Some(scenery_2d::Clip::new(rect));
        if let Some(rect) = self.grid_clip {
            canvas.set_clip(grid, clip(rect));
        }
        if let Some(window) = window {
            canvas.set_mask(labels, Some(window));
        }
        if let Some(window) = window.filter(|_| marks != root) {
            canvas.set_mask(marks, Some(window));
        }
        let planned: Arc<OnceLock<PlannedTicks>> =
            Arc::new(OnceLock::new());
        let clock_plan = planned.clone();
        let clock = crate::computed(scene.time(), move |time| {
            clock_plan.get().map_or(time.as_secs_f64(), |plan| {
                plan.fade_time(time.as_secs_f64())
            })
        });
        let clock_slot = scene.register_computed(&clock);
        let output = planned.clone();
        let source = self.source.clone();
        let axis = self.axis.clone();
        let fade = self.fade.as_secs_f64();
        let density = self.density;
        let look = self.look;
        let (edge, margin) = (self.edge, self.margin);
        let mut visible = Vec::new();
        let mut active = None;
        scene.bind_world(
            vec![BindingDependency::object::<_, scenery_2d::Group>(
                root.id(),
            )],
            (&source, &clock),
            move |world, (scale, time)| {
                let Some(plan) = output.get() else { return };
                let world = world.model_mut().canvas_mut();
                visible.resize(plan.tracks.len(), false);
                let active = active.get_or_insert_with(|| {
                    ActiveTicks::new(
                        &plan.tracks,
                        plan.duration,
                        fade,
                    )
                });
                active.update(time, |index| {
                    if visible[index] {
                        plan.tracks[index].hide(world);
                        visible[index] = false;
                    }
                });
                let plot = edges(&scale, margin);
                for &index in active.indices() {
                    let track = &plan.tracks[index];
                    let was_visible = &mut visible[index];
                    let timed = timed_presence(
                        &track.spans,
                        time,
                        plan.duration,
                        fade,
                    );
                    let along = scale.map(track.value);
                    let spacing = (scale
                        .map(track.value + track.level)
                        - along)
                        .abs();
                    let density_factor =
                        density.map_or(1.0, |(hidden, visible)| {
                            smooth(
                                (spacing - hidden)
                                    / (visible - hidden),
                            )
                        });
                    let presence = timed
                        * edge.presence(plot, along)
                        * density_factor;
                    if presence == 0.0 {
                        if *was_visible {
                            track.hide(world);
                            *was_visible = false;
                        }
                        continue;
                    }
                    *was_visible = true;
                    let style = look(Tick {
                        value: track.value,
                        label: &track.label,
                        presence,
                        level: track.level,
                        spacing,
                    });
                    let on_axis = axis.point(along, 0.0);
                    for (id, opacity, position) in [
                        (
                            track.grid.map(NodeId::from),
                            style.grid_opacity,
                            on_axis,
                        ),
                        (
                            track.mark.map(NodeId::from),
                            style.grid_opacity,
                            on_axis,
                        ),
                        (
                            track.text.map(NodeId::from),
                            style.label_opacity,
                            axis.label_position(along).0,
                        ),
                    ] {
                        if let Some(id) = id {
                            let visible = opacity > 0.0;
                            if world.active(id) != Some(&visible) {
                                world.set_active(id, visible);
                            }
                            if !visible {
                                continue;
                            }
                            *world
                                .opacity_mut(id)
                                .expect("tick exists") = opacity;
                            world
                                .transform_mut(id)
                                .expect("tick exists")
                                .position = position;
                        }
                    }
                    for id in
                        [track.grid, track.mark].into_iter().flatten()
                    {
                        if world.active(id) == Some(&true)
                            && world.get(id).is_some_and(|path| {
                                path.stroke_color != style.grid
                                    || path.stroke_width
                                        != style.width
                            })
                        {
                            let path = world
                                .get_mut(id)
                                .expect("tick exists");
                            path.stroke_color = style.grid;
                            path.stroke_width = style.width;
                        }
                    }
                    if let Some(id) = track.text
                        && world.active(id) == Some(&true)
                        && world.get(id).is_some_and(|text| {
                            text.fill != style.label
                        })
                    {
                        world
                            .get_mut(id)
                            .expect("tick exists")
                            .fill = style.label;
                    }
                }
            },
        );
        let axis = self.axis;
        let formatter = self.format;
        let filter = self.filter;
        let margin = self.margin;
        let family = self.family;
        let label_style = self.label_style;
        let edge = self.edge;
        let kept = self.kept;
        scene.plan_source(source, move |compiled, samples| {
            let duration = samples
                .last()
                .map_or(0.0, |(time, _)| time.as_secs_f64());
            let mut tracks: Vec<Track> = Vec::new();
            // The tracks for each value, and the sample each was last
            // selected in: one lookup a tick rather than a scan.
            let mut by_value: HashMap<u64, Vec<usize>> =
                HashMap::new();
            let mut selected_in: Vec<usize> = Vec::new();
            let mut previous: Vec<usize> = Vec::new();
            let mut current = Vec::new();
            let mut ticks = Vec::new();
            let mut texts = Vec::new();
            let fade = fade.min(duration / 4.0);
            // Kept ticks take one format, from the starting view, so
            // their labels don't change as the view does; given values
            // are labelled once.
            let kept_format = kept.as_ref().map(|kept| {
                kept.ticks(&axis.scale, &mut ticks);
                formatter.as_ref().map_or_else(
                    || axis.format.clone(),
                    |f| f(&axis.scale, &ticks),
                )
            });
            let mut kept_labels = Vec::new();
            if let (Some(Kept::At(values)), Some(format)) =
                (&kept, &kept_format)
            {
                axis.scale.tick_labels(
                    axis.count,
                    format,
                    values,
                    &mut kept_labels,
                );
            }
            // How far past the plot's edges each sample's ticks reach.
            let mut reach_at = Vec::with_capacity(samples.len());
            let mut scratch = Vec::new();
            let reaches = |scale: &S, reach: f64, value: f64| {
                in_reach(scale, value, margin, reach)
            };
            let start_at = |time: &Duration| {
                if time.is_zero() {
                    f64::NEG_INFINITY
                } else {
                    time.as_secs_f64()
                }
            };
            for (sample, (time, scale)) in samples.iter().enumerate()
            {
                // Ticks reaching past the edges, so marks can show there:
                // re-chosen at the step the plot's own span takes, or
                // kept.
                let reach = match &kept {
                    None => {
                        let reach =
                            edge.reach(spacing(scale, axis.count));
                        let (wide, count) =
                            widened(scale, axis.count, reach);
                        wide.ticks(count, &mut ticks);
                        let format = formatter.as_ref().map_or_else(
                            || axis.format.clone(),
                            |f| f(&wide, &ticks),
                        );
                        wide.tick_labels(
                            count, &format, &ticks, &mut texts,
                        );
                        reach
                    }
                    Some(kept) => {
                        let reach = edge
                            .reach(kept.spacing(scale, &mut scratch));
                        let format = kept_format
                            .as_ref()
                            .expect("kept ticks have a format");
                        match kept {
                            Kept::Every(step) => {
                                widened(scale, 1.0, reach)
                                    .0
                                    .ticks_every(step, &mut ticks);
                                axis.scale.step_labels(
                                    step, format, &ticks, &mut texts,
                                );
                            }
                            Kept::At(values) => {
                                ticks.clear();
                                ticks.extend_from_slice(values);
                                texts.clone_from(&kept_labels);
                            }
                        }
                        reach
                    }
                };
                reach_at.push(reach);
                let level = ticks
                    .windows(2)
                    .map(|p| (p[1] - p[0]).abs())
                    .find(|step| *step > 0.0)
                    .unwrap_or_else(|| {
                        let (a, b) = scale.domain();
                        (b - a).abs()
                    });
                current.clear();
                for (&value, text) in ticks.iter().zip(&texts) {
                    if text.is_empty()
                        || !reaches(scale, reach, value)
                        || filter.as_ref().is_some_and(|f| !f(value))
                    {
                        continue;
                    }
                    // `+ 0.0` keys -0 with 0, which compare equal.
                    let same = by_value
                        .entry((value + 0.0).to_bits())
                        .or_default();
                    let index = if let Some(&index) = same
                        .iter()
                        .find(|&&i| tracks[i].label.as_ref() == text)
                    {
                        index
                    } else {
                        tracks.push(Track {
                            value,
                            label: text.as_str().into(),
                            level,
                            spans: Vec::new(),
                            grid: None,
                            mark: None,
                            text: None,
                        });
                        selected_in.push(usize::MAX);
                        same.push(tracks.len() - 1);
                        tracks.len() - 1
                    };
                    let track = &mut tracks[index];
                    track.level = track.level.max(level);
                    if sample == 0 || selected_in[index] != sample - 1
                    {
                        // Reaching the plot shows by position; a tick
                        // added by a spacing change fades in.
                        let entering = sample
                            .checked_sub(1)
                            .is_some_and(|before| {
                                !reaches(
                                    &samples[before].1,
                                    reach_at[before],
                                    value,
                                )
                            });
                        track.spans.push(Span {
                            start: start_at(time),
                            end: f64::INFINITY,
                            fade_in: !entering,
                            fade_out: true,
                        });
                    }
                    selected_in[index] = sample;
                    current.push(index);
                }
                for &index in &previous {
                    if selected_in[index] != sample {
                        let track = &mut tracks[index];
                        // Leaving past the edge has already hidden it by
                        // position; a tick dropped by a spacing change
                        // fades out.
                        let leaving =
                            !reaches(scale, reach, track.value);
                        let span = track
                            .spans
                            .last_mut()
                            .expect("selected tick has a span");
                        span.end = time.as_secs_f64();
                        span.fade_out = !leaving;
                    }
                }
                std::mem::swap(&mut previous, &mut current);
            }
            let world = compiled.model_mut().canvas_mut();
            if density.is_some() {
                // Density is a function of the current scale, with one stable,
                // coarsest label per value when formats change along the path.
                tracks.sort_by(|a, b| {
                    a.value
                        .total_cmp(&b.value)
                        .then(b.level.total_cmp(&a.level))
                });
                tracks.dedup_by(|a, b| a.value == b.value);
                // Density controls which levels are visible; only bounds determine
                // their lifetimes. Reuse the retained span storage for those visits.
                for track in &mut tracks {
                    track.spans.clear();
                    let mut inside = false;
                    for ((time, scale), &reach) in
                        samples.iter().zip(&reach_at)
                    {
                        let visible =
                            reaches(scale, reach, track.value);
                        if visible && !inside {
                            track.spans.push(Span {
                                start: start_at(time),
                                end: f64::INFINITY,
                                fade_in: false,
                                fade_out: false,
                            });
                        } else if inside && !visible {
                            track
                                .spans
                                .last_mut()
                                .expect("visible tick has a span")
                                .end = time.as_secs_f64();
                        }
                        inside = visible;
                    }
                }
            }
            for track in &mut tracks {
                let mut path = BezPath::new();
                path.move_to(axis.point(0.0, axis.across.0));
                path.line_to(axis.point(0.0, axis.across.1));
                track.grid = Some(world.add_to(
                    grid,
                    scenery_2d::Path::new(path).active(false),
                ));
                if axis.tick_size != 0.0 {
                    let mut path = BezPath::new();
                    path.move_to(axis.point(0.0, axis.edge()));
                    path.line_to(axis.point(
                        0.0,
                        axis.edge()
                            + axis.outwards() * axis.tick_size,
                    ));
                    track.mark = Some(world.add_to(
                        marks,
                        scenery_2d::Path::new(path).active(false),
                    ));
                }
                let (_, align) = axis.label_position(0.0);
                let mut text: Object<Text, M> =
                    Text::new(track.label.clone());
                if let Some(style) = &label_style {
                    text = text.style(style);
                }
                let text = text
                    .font_size(axis.label_size)
                    .font_family(family.clone())
                    .align(align);
                track.text = Some(world.add_to(
                    labels,
                    text.state().kind.clone().active(false),
                ));
            }
            world.update();
            let fades = fade_windows(&tracks, duration, fade);
            if fades.is_empty()
                && let Some(clock_slot) = clock_slot
            {
                compiled.stop_clock(clock_slot);
            }
            planned
                .set(PlannedTicks {
                    tracks,
                    duration,
                    fades,
                })
                .expect("axis is planned once");
        });
        root
    }
}

/// The canvas distance between `count` ticks spread over `scale`'s range.
fn spacing(scale: &impl Scale, count: f64) -> f64 {
    let (a, b) = scale.range();
    (b - a).abs() / count
}

/// The plot's edges along the axis of `scale`, `margin` inside its
/// range, low to high.
fn edges(scale: &impl Scale, margin: f64) -> (f64, f64) {
    let (a, b) = scale.range();
    (a.min(b) + margin, a.max(b) - margin)
}

/// Whether a tick at `value` is within `reach` past the edges, so planned.
fn in_reach(
    scale: &impl Scale,
    value: f64,
    margin: f64,
    reach: f64,
) -> bool {
    let (low, high) = edges(scale, margin);
    let position = scale.map(value);
    position >= low - reach - ON_EDGE
        && position <= high + reach + ON_EDGE
}

/// `scale` widened by `reach` canvas units past each end of its range,
/// with the tick count that keeps the step it takes for `count` ticks
/// over the range itself. Its own range stays the same, so it maps
/// differently: it only chooses ticks and their labels.
fn widened<S: Scale + Clone>(
    scale: &S,
    count: f64,
    reach: f64,
) -> (S, f64) {
    let (a, b) = scale.range();
    let length = (b - a).abs();
    if reach <= 0.0 || length <= 0.0 {
        return (scale.clone(), count);
    }
    let outwards = reach * (b - a).signum();
    let domain =
        (scale.invert(a - outwards), scale.invert(b + outwards));
    if !(domain.0.is_finite() && domain.1.is_finite()) {
        return (scale.clone(), count);
    }
    (
        scale.clone().with_domain(domain),
        count * (length + 2.0 * reach) / length,
    )
}

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * t * (10.0 + t * (-15.0 + 6.0 * t))
}

#[cfg(test)]
mod tests {
    use super::super::{Scene as CanvasScene, Side};
    use super::*;
    use crate::{Animate, signal, wait};
    use motiongfx::prelude::{ease, s};
    use scenery_chart::{Linear, NumberFormat};
    use std::sync::Mutex;

    #[test]
    fn timed_ticks_follow_the_reference_and_keep_the_same_nodes_when_seeking()
     {
        let high = signal(100.0);
        let scale =
            high.map(|high| Linear::new((0.0, high), (0.0, 400.0)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Left,
            )
            .ticks(400.0 / 110.0)
            .format(NumberFormat::fixed().currency("$").trim())
            .follow(&scale)
            .margin(18.0)
            .filter(|value| value > 0.0)
            .look(move |tick| {
                output
                    .lock()
                    .expect("test observer is not poisoned")
                    .push((tick.value, tick.presence));
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene
            .compile([high.to(200.0).over(s(2)).ease(ease::linear)]);
        let count = compiled.model().len();
        // Interior tick fades follow nvidia-stock's planTicks(t => [0, 100+100*t],
        // 'price', 400, 2), run in Node. Bounds entry/exit now fade within bounds.
        for (progress, expected) in [
            (
                0.0,
                &[(20.0, 1.0), (40.0, 1.0), (60.0, 1.0), (80.0, 1.0)]
                    [..],
            ),
            (
                0.1,
                &[
                    (20.0, 0.8710781),
                    (40.0, 0.8710781),
                    (60.0, 0.8710781),
                    (80.0, 0.8710781),
                    (50.0, 0.1289219),
                ][..],
            ),
            (0.5, &[(100.0, 1.0), (50.0, 1.0)][..]),
            (1.0, &[(50.0, 1.0), (100.0, 1.0), (150.0, 1.0)][..]),
            (
                0.1,
                &[
                    (20.0, 0.8710781),
                    (40.0, 0.8710781),
                    (60.0, 0.8710781),
                    (80.0, 0.8710781),
                    (50.0, 0.1289219),
                ][..],
            ),
        ] {
            compiled.sample(if progress == 0.0 {
                s(2)
            } else {
                Duration::ZERO
            });
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_secs_f64(progress * 2.0));
            let actual = seen.lock().expect("observer");
            for &(value, presence) in expected {
                let found = actual
                    .iter()
                    .find(|(v, _)| *v == value)
                    .expect("reference tick was planned");
                assert!(
                    (found.1 - presence).abs() < 0.04,
                    "at {progress}, tick {value}: {} vs {presence}",
                    found.1
                );
            }
            assert_eq!(
                compiled.model().len(),
                count,
                "sampling must not create or remove ticks"
            );
        }
    }

    #[test]
    fn ticks_fade_by_position_past_the_edge_and_reappear_when_seeking()
     {
        for density in [false, true] {
            let left = signal(0.0);
            let scale = left.map(|left| {
                Linear::new((left, left + 100.0), (0.0, 400.0))
            });
            let seen = Arc::new(Mutex::new(Vec::new()));
            let output = seen.clone();
            let mut scene = CanvasScene::new();
            let axis = Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .ticks(5.0)
            .follow(&scale);
            let axis = if density {
                axis.density(30.0, 60.0)
            } else {
                axis
            };
            scene.add(axis.look(move |tick| {
                output
                    .lock()
                    .expect("observer")
                    .push((tick.value, tick.presence));
                TickLook::new().opacity(tick.presence)
            }));
            let mut compiled = scene.compile([left
                .to(50.0)
                .over(s(2))
                .ease(ease::linear)]);
            let count = compiled.model().len();
            let mut observe = |time, value| {
                seen.lock().expect("observer").clear();
                compiled.sample(Duration::from_secs_f64(time));
                assert_eq!(compiled.model().len(), count);
                seen.lock()
                    .expect("observer")
                    .iter()
                    .find(|(tick, _)| *tick == value)
                    .map_or(0.0, |(_, presence)| *presence)
            };
            // 4 canvas units a unit, the view moving 100 a second: tick
            // 20 reaches the left edge at 0.8 s, and tick 120 the right.
            assert_eq!(
                observe(0.8, 20.0),
                1.0,
                "density={density}: a tick on the edge is fully shown"
            );
            let leaving = observe(0.9, 20.0);
            assert!(
                leaving > 0.0 && leaving < 1.0,
                "density={density}: 10 units past the edge, it fades, got {leaving}"
            );
            assert_eq!(
                observe(1.1, 20.0),
                0.0,
                "density={density}: past the band it's gone"
            );
            assert_eq!(
                observe(0.5, 120.0),
                0.0,
                "incoming tick starts out"
            );
            let arriving = observe(0.7, 120.0);
            assert!(
                (arriving - leaving).abs() < 1e-5,
                "density={density}: the same distance past either edge \
                 looks the same, got {arriving} and {leaving}"
            );
            assert_eq!(
                observe(0.8, 120.0),
                1.0,
                "on the edge, it's in"
            );
            assert_eq!(
                observe(0.9, 20.0),
                leaving,
                "seeking must reproduce the fade"
            );
        }
    }

    /// The presence of each tick a moving axis styles at `time`, by
    /// value, for an axis sliding 0..100 to 50..150 between 1 and 2 s
    /// and back between 3 and 4 s.
    fn sliding_axis(
        edge: PlotEdge,
    ) -> impl FnMut(f64) -> Vec<(f64, f64)> {
        let left = signal(0.0);
        let scale = left.map(|left| {
            Linear::new((left, left + 100.0), (0.0, 400.0))
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .ticks(5.0)
            .follow(&scale)
            .plot_edge(edge)
            .look(move |tick| {
                output
                    .lock()
                    .expect("observer")
                    .push((tick.value, tick.presence));
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene.compile([
            wait(s(1)),
            left.to(50.0).over(s(1)).ease(ease::linear),
            wait(s(1)),
            left.to(0.0).over(s(1)).ease(ease::linear),
        ]);
        move |time| {
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_secs_f64(time));
            let mut ticks = seen.lock().expect("observer").clone();
            ticks.sort_by(|a, b| a.0.total_cmp(&b.0));
            ticks
        }
    }

    #[test]
    fn edge_ticks_stay_until_the_view_moves_and_views_look_the_same_however_reached()
     {
        let mut observe = sliding_axis(PlotEdge::default());
        // At rest, the ticks on both edges are fully shown right up to
        // the move. (Seeking there from mid-move, since a still axis does
        // no tick work.)
        observe(1.5);
        let resting = observe(0.99);
        for edge in [0.0, 100.0] {
            assert!(
                resting.contains(&(edge, 1.0)),
                "tick {edge} on the edge at rest, got {resting:?}"
            );
        }
        // With tick 20 fading 10 units past the edge: going there, coming
        // back, and seeking back to it.
        let going = observe(1.45);
        let coming_back = observe(3.55);
        let seeking = observe(1.45);
        assert!(going.iter().any(|&(_, presence)| presence < 1.0));
        for other in [&coming_back, &seeking] {
            assert_eq!(going.len(), other.len());
            for (a, b) in going.iter().zip(other) {
                assert!(
                    a.0 == b.0 && (a.1 - b.1).abs() < 1e-9,
                    "{going:?} != {other:?}"
                );
            }
        }
        // Once the view stops, so do the ticks.
        observe(2.0);
        assert_eq!(observe(2.9), []);
    }

    #[test]
    fn windowed_edges_show_ticks_fully_until_out_of_the_window() {
        let mut observe = sliding_axis(PlotEdge::Window(24.0));
        // Halfway, tick 20 is 20 canvas units past the left edge: shown
        // through the window, not faded.
        let ticks = observe(1.5);
        assert!(
            ticks.contains(&(20.0, 1.0)),
            "a windowed tick keeps its presence, got {ticks:?}"
        );
        assert!(ticks.iter().all(|&(_, presence)| presence == 1.0));
        let side = Axis::new(
            Linear::new((0.0, 100.0), (0.0, 400.0)),
            Side::Left,
        )
        .window((0.0, 400.0), 10.0);
        assert_eq!((side.y0, side.y1), (-10.0, 410.0));
        assert!(side.x0 < -1e4 && side.x1 > 1e4);
    }

    /// A bottom axis over 0..100, 4 canvas units a unit with a tick every
    /// 20 (80 units), sliding to 100..200 over 4 s: each tick moves 100
    /// units a second.
    fn moving_axis(
        edge: PlotEdge,
    ) -> crate::CompiledScene<scenery_2d::World> {
        let left = signal(0.0);
        let scale = left.map(|left| {
            Linear::new((left, left + 100.0), (0.0, 400.0))
        });
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .ticks(5.0)
            .follow(&scale)
            .plot_edge(edge)
            .look(|tick| TickLook::new().opacity(tick.presence)),
        );
        scene.compile([left.to(100.0).over(s(4)).ease(ease::linear)])
    }

    /// `compiled` painted as last sampled, on a 400 by 100 canvas.
    fn painted(
        compiled: &mut crate::CompiledScene<scenery_2d::World>,
    ) -> scenery_render::DisplayList {
        use scenery_render::{DisplayList, View};
        let size = super::super::Size::new(400.0, 100.0);
        let view = View {
            viewport: size,
            canvas: size,
            scale_factor: 1.0,
        };
        let mut list = DisplayList::new();
        super::super::Painter::default()
            .paint(compiled, view, &mut list);
        list
    }

    #[test]
    fn a_window_masks_labels_and_marks_along_the_axis_or_clips_them()
    {
        use scenery_render::Item;
        for feather in [0.0, 24.0] {
            let mut compiled = moving_axis(PlotEdge::Window(feather));
            compiled.sample(s(1));
            let list = painted(&mut compiled);
            let masks: Vec<Mask> = list
                .items()
                .filter_map(|item| match item {
                    Item::PushMask { mask, .. } => Some(*mask),
                    _ => None,
                })
                .collect();
            // Labels and marks, each.
            assert_eq!(masks.len(), 2, "feather {feather}");
            for mask in masks {
                assert_eq!(mask.feather, Feather::xy(feather, 0.0));
                // The plot, widened by half the 80-unit spacing.
                assert_eq!(
                    (mask.rect.x0, mask.rect.x1),
                    (-40.0, 440.0)
                );
                // Without a feather, painting needs no layers.
                assert_eq!(mask.is_clip(), feather == 0.0);
            }
        }
    }

    #[test]
    fn ticks_past_the_reach_go_inactive_until_seeking_back() {
        use scenery_render::Item;
        for edge in [PlotEdge::Fade(16.0), PlotEdge::Window(24.0)] {
            let mut compiled = moving_axis(edge);
            // Whether tick 20's mark or grid line is drawn at `time`: it's
            // at 80 - 100 t canvas units, and the view centres the canvas.
            let mut drawn = |time: f64| {
                compiled.sample(Duration::from_secs_f64(time));
                let x = 80.0 - 100.0 * time + 200.0;
                painted(&mut compiled).items().any(|item| {
                    matches!(item, Item::Path { transform, .. }
                        if (transform.translation().x - x).abs() < 1e-3)
                })
            };
            // On the edge at 0.8 s; past the reach (16 units fading, 96
            // through the window) by 1.8 s.
            assert!(drawn(0.8), "{edge:?}");
            assert!(!drawn(1.8), "{edge:?}");
            assert!(drawn(0.8), "{edge:?}: seeking back");
        }
    }

    #[test]
    fn static_axes_plan_once_and_do_not_wake_for_unrelated_animation()
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let formats = Arc::new(AtomicUsize::new(0));
        let styles = Arc::new(AtomicUsize::new(0));
        let format_count = formats.clone();
        let style_count = styles.clone();
        let fixed = signal(100.0);
        let source = fixed
            .map(|high| high)
            .map(|high| Linear::new((0.0, high), (0.0, 400.0)));
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .follow(&source)
            .format_with(move |scale, _| {
                format_count.fetch_add(1, Ordering::Relaxed);
                scale.default_format()
            })
            .look(move |tick| {
                style_count.fetch_add(1, Ordering::Relaxed);
                TickLook::new().opacity(tick.presence)
            }),
        );
        let dot = scene.add(super::super::Circle::new(2.0));
        let mut compiled =
            scene.compile([dot.position_x().to(100.0).over(s(3))]);
        assert_eq!(
            formats.load(Ordering::Relaxed),
            1,
            "a constant computed scale needs one planning sample"
        );
        styles.store(0, Ordering::Relaxed);
        for time in [0.5, 2.0, 1.0, 3.0, 0.0] {
            compiled.sample(Duration::from_secs_f64(time));
        }
        assert_eq!(
            styles.load(Ordering::Relaxed),
            0,
            "static ticks must not update with scene time"
        );
    }

    #[test]
    fn planning_follows_bound_properties_and_time_dependencies() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        for time_driven in [false, true] {
            let calls = Arc::new(AtomicUsize::new(0));
            let output = calls.clone();
            let left = signal(0.0);
            let mut scene = CanvasScene::new();
            let root = scene.add(
                Group::new()
                    .position(left.map(|x| Point::new(x, 0.0))),
            );
            let source = if time_driven {
                crate::computed(scene.time(), |time| {
                    Linear::new(
                        (0.0, 100.0 + time.as_secs_f64()),
                        (0.0, 400.0),
                    )
                })
            } else {
                root.position_x().map(|left| {
                    Linear::new((left, left + 100.0), (0.0, 400.0))
                })
            };
            scene.add(
                Axis::new(
                    Linear::new((0.0, 100.0), (0.0, 400.0)),
                    Side::Bottom,
                )
                .follow(&source)
                .format_with(move |scale, _| {
                    output.fetch_add(1, Ordering::Relaxed);
                    scale.default_format()
                }),
            );
            scene.compile([
                left.to(50.0).over(s(1)),
                wait(s(1)),
                left.to(0.0).over(s(1)),
            ]);
            assert!(
                calls.load(Ordering::Relaxed) > 1,
                "time_driven={time_driven}: indirect animation must not be classified as static"
            );
        }
    }

    #[test]
    fn tick_updates_sleep_during_holds_and_resume_when_seeking() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let output = calls.clone();
        let left = signal(0.0);
        let source = left.map(|left| {
            Linear::new((left, left + 100.0), (0.0, 400.0))
        });
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .follow(&source)
            .look(move |tick| {
                assert!(
                    tick.presence > 0.0,
                    "inactive ticks need no styling"
                );
                output.fetch_add(1, Ordering::Relaxed);
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene.compile([
            left.to(50.0).over(s(1)).ease(ease::linear),
            wait(s(4)),
            left.to(0.0).over(s(1)).ease(ease::linear),
        ]);
        compiled.sample(s(1));
        calls.store(0, Ordering::Relaxed);
        compiled.sample(Duration::from_secs_f64(1.1));
        assert_eq!(
            calls.load(Ordering::Relaxed),
            0,
            "ticks show by position, so nothing changes once the scale stops"
        );
        compiled.sample(s(2));
        calls.store(0, Ordering::Relaxed);
        for time in [2.1, 3.0, 4.0, 2.5] {
            compiled.sample(Duration::from_secs_f64(time));
        }
        assert_eq!(
            calls.load(Ordering::Relaxed),
            0,
            "held scales and settled fades do no tick work"
        );
        compiled.sample(Duration::from_secs_f64(0.5));
        assert!(
            calls.load(Ordering::Relaxed) > 0,
            "seeking into a zoom wakes visible ticks"
        );
    }

    #[test]
    fn zero_duration_fades_switch_tick_keys_and_seek_backwards() {
        let left = signal(0.0);
        let source = left.map(|left| {
            Linear::new((left, left + 100.0), (0.0, 400.0))
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .ticks(5.0)
            .follow(&source)
            .fade(Duration::ZERO)
            .look(move |tick| {
                output.lock().expect("observer").push(tick.value);
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene
            .compile([left.to(50.0).over(s(2)).ease(ease::linear)]);
        // Tick 120 is past the edge's fade band at 0.5 s and tick 20 at
        // 1.1 s.
        for (time, exiting, entering) in [
            (0.5, true, false),
            (1.1, false, true),
            (0.5, true, false),
        ] {
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_secs_f64(time));
            let values = seen.lock().expect("observer");
            assert_eq!(values.contains(&20.0), exiting, "at {time}");
            assert_eq!(
                values.contains(&120.0),
                entering,
                "at {time}"
            );
        }
    }

    #[test]
    fn animated_paths_cull_and_map_data_without_scaling_their_strokes()
     {
        let start = signal(0.0);
        let plot = start.map(|left| {
            Plot::new(
                Linear::new((left, left + 1.0), (0.0, 100.0)),
                Linear::new((0.0, 10.0), (0.0, 200.0)),
            )
        });
        let plot = Plot::follow(&plot);
        let points: Arc<[Point]> = [
            (0.0, 0.0),
            (1.0, 10.0),
            (2.0, 5.0),
            (3.0, 0.0),
            (4.0, 10.0),
            (5.0, 5.0),
        ]
        .map(Point::from)
        .into();
        let mut scene = CanvasScene::new();
        let line = scene.add(
            plot.line(points.clone(), Curve::Linear)
                .stroke(Color::WHITE, 3.0),
        );
        let area = scene.add(plot.area(points, 0.0, Curve::Linear));
        let mut compiled = scene
            .compile([start.to(1.0).over(s(1)).ease(ease::linear)]);
        compiled.sample(Duration::from_millis(500));
        assert_eq!(compiled[line].stroke_width, 3.0);
        // Showing x 0.5 to 1.5: real samples reach past both edges, for
        // the caller's clip to cut; the last two are culled.
        let elements = compiled[line].geometry.elements();
        assert_eq!(elements.len(), 4);
        assert_eq!(
            elements.first(),
            Some(&kurbo::PathEl::MoveTo(Point::new(-50.0, 0.0)))
        );
        assert_eq!(
            elements.last(),
            Some(&kurbo::PathEl::LineTo(Point::new(250.0, 0.0)))
        );
        assert_eq!(
            compiled[area].geometry.elements().last(),
            Some(&kurbo::PathEl::ClosePath)
        );
        let middle = (*compiled[line].geometry).clone();
        compiled.sample(s(1));
        compiled.sample(Duration::from_millis(500));
        assert_eq!(compiled[line].geometry.as_ref(), &middle);
    }

    #[test]
    fn density_presence_depends_on_the_scale_and_zero_duration_plans_initialize()
     {
        let high = signal(100.0);
        let scale =
            high.map(|high| Linear::new((0.0, high), (0.0, 400.0)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .follow(&scale)
            .density(30.0, 80.0)
            .look(move |tick| {
                output
                    .lock()
                    .expect("observer")
                    .push((tick.value, tick.presence));
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene.compile([
            high.to(200.0).over(s(1)),
            wait(s(1)),
            high.to(100.0).over(s(1)),
        ]);
        seen.lock().expect("observer").clear();
        compiled.sample(s(3));
        let end = seen.lock().expect("observer").clone();
        seen.lock().expect("observer").clear();
        compiled.sample(Duration::ZERO);
        assert_eq!(*seen.lock().expect("observer"), end);
        let initial = Linear::new((0.0, 10.0), (0.0, 100.0));
        let scale = signal(0.0).map(move |_| initial);
        let mut scene = CanvasScene::new();
        scene.add(Axis::new(initial, Side::Bottom).follow(&scale));
        let compiled = scene.compile([]);
        assert!(
            compiled.model().len() > 3,
            "the zero-duration axis has its tick nodes"
        );
    }

    /// The ticks an axis shows at the end of zooming out 0..100 to
    /// 0..400 along 400 canvas units, and whether any faded on the way.
    fn zoomed_out(
        ticks: Ticks<Linear>,
    ) -> (Vec<(f64, String)>, bool) {
        let high = signal(100.0);
        let scale =
            high.map(|high| Linear::new((0.0, high), (0.0, 400.0)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let output = seen.clone();
        let mut scene = CanvasScene::new();
        scene.add(
            Axis::new(
                Linear::new((0.0, 100.0), (0.0, 400.0)),
                Side::Bottom,
            )
            .ticks(400.0 / 110.0)
            .follow(&scale)
            .ticks(ticks)
            .look(move |tick| {
                output.lock().expect("observer").push((
                    tick.value,
                    tick.label.to_owned(),
                    tick.presence,
                ));
                TickLook::new().opacity(tick.presence)
            }),
        );
        let mut compiled = scene
            .compile([high.to(400.0).over(s(2)).ease(ease::linear)]);
        let mut faded = false;
        for millis in (0..=2000).step_by(100) {
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_millis(millis));
            // Ticks near the moving end fade in by position; check
            // those well inside the view.
            let inside = 0.8 * (100.0 + 0.15 * millis as f64);
            faded |= seen.lock().expect("observer").iter().any(
                |&(value, _, presence)| {
                    value > 0.0 && value < inside && presence < 1.0
                },
            );
        }
        let mut shown: Vec<_> = seen
            .lock()
            .expect("observer")
            .iter()
            .filter(|&&(_, _, presence)| presence > 0.0)
            .map(|(value, label, _)| (*value, label.clone()))
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        (shown, faded)
    }

    #[test]
    fn kept_ticks_stay_at_their_step_or_values_while_the_view_zooms()
    {
        let every = |step: f64, top: f64| -> Vec<(f64, String)> {
            (0..)
                .map(|n| f64::from(n) * step)
                .take_while(|&value| value <= top)
                .map(|value| (value, format!("{value}")))
                .collect()
        };
        let (contextual, faded) = zoomed_out(Ticks::spacing(110.0));
        assert!(faded, "contextual ticks re-choose their step");
        assert_eq!(contextual, every(100.0, 400.0));
        for ticks in [Ticks::every(20.0), Ticks::fixed(110.0)] {
            let (kept, faded) = zoomed_out(ticks.clone());
            assert!(!faded, "{ticks:?} faded a tick in the view");
            assert_eq!(kept, every(20.0, 400.0), "{ticks:?}");
        }
        let (kept, faded) =
            zoomed_out(Ticks::at([0.0, 25.0, 250.0, 500.0]));
        assert!(!faded);
        assert_eq!(
            kept,
            [
                (0.0, "0".into()),
                (25.0, "25".into()),
                (250.0, "250".into())
            ]
        );
    }
}
