//! Charts driven by sources, with retained ticks planned from the baked timeline.

mod active_ticks;
use active_ticks::ActiveTicks;

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use scenery_2d::{Feather, Insert, Mask, NodeId};
use scenery_chart::{AreaPoint, Curve, Lines, Scale, Series};

use super::{
    Axis, BezPath, Color, Group, Handle, Model2d, Object, Path, Plot,
    Point, Rect, Text, TextStyle,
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
            motiongfx::path!(scenery_2d::Path.geometry)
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
                        let data = Series::new(&points);
                        let (a, b) = plot.x().domain();
                        let window = data
                            .curve_window((a.min(b), a.max(b)), curve)
                            .iter();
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
                            lines.line(
                                window.map(|p| plot.point(p.x, p.y)),
                                path,
                            );
                        }
                    },
                );
            },
        );
        object
    }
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

/// How far past the plot's edge, by default, tick labels and marks fade
/// out along the axis, in canvas units: the soft band's full width,
/// centred on the edge of the plot widened by half a tick spacing.
pub const DEFAULT_EDGE_FEATHER: f64 = 48.0;

/// A tick within this many canvas units past an edge counts as on it: a
/// domain animated onto the edge can land a rounding error either side.
const ON_EDGE: f64 = 1e-6;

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
    labels_clip: Option<Rect>,
    edge_feather: f64,
    family: Arc<str>,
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
            labels_clip: None,
            edge_feather: DEFAULT_EDGE_FEATHER,
            family: "Fira Sans".into(),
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
    /// plot's edge fade by position instead, over the
    /// [`edge_feather`](Self::edge_feather).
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
    /// Clips labels separately, for a date or price strip beside the plot.
    #[must_use]
    pub fn labels_clip(self, labels_clip: Rect) -> Self {
        Self {
            labels_clip: Some(labels_clip),
            ..self
        }
    }
    /// How far tick labels and marks fade along the axis as they move
    /// past the edge of its range, in canvas units: the width of a soft
    /// band centred on the plot's edge widened by half a tick spacing, so
    /// a label whose tick is on the edge is whole at rest.
    /// [`DEFAULT_EDGE_FEATHER`] by default; 0 cuts them there instead.
    /// Across the axis they're never cut, and grid lines are clipped to
    /// [`grid_clip`](Self::grid_clip) regardless.
    ///
    /// # Panics
    ///
    /// If `width` is negative or not finite.
    #[must_use]
    #[track_caller]
    pub fn edge_feather(self, width: f64) -> Self {
        Self {
            edge_feather: validated_feather(width),
            ..self
        }
    }
    /// Font family used for the pre-laid-out labels.
    #[must_use]
    pub fn font_family(self, family: impl Into<Arc<str>>) -> Self {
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
        // Labels and tick marks fade out past the plot's edge, widened by
        // half a tick spacing so a label on the edge is whole, by a mask
        // along the axis; marks get a group of their own for it.
        let window = self.axis.window(
            edges(&self.axis.scale, self.margin),
            spacing(&self.axis.scale, self.axis.count) / 2.0,
        );
        let marks = if self.axis.tick_size != 0.0 {
            scene.add_to(root, Group::new())
        } else {
            root
        };
        let canvas = scene.model_mut().canvas_mut();
        if let Some(rect) = self.grid_clip {
            canvas.set_clip(grid, Some(scenery_2d::Clip::new(rect)));
        }
        let feather = self.edge_feather;
        let along = if self.axis.side.horizontal() {
            Feather::xy(feather, 0.0)
        } else {
            Feather::xy(0.0, feather)
        };
        for group in [labels, marks] {
            if group == root {
                continue;
            }
            match self.labels_clip.filter(|_| group == labels) {
                Some(rect) => {
                    canvas.set_clip(
                        group,
                        Some(scenery_2d::Clip::new(rect)),
                    );
                }
                // No feather is a plain clip, with no layers.
                None if feather == 0.0 => {
                    canvas.set_clip(
                        group,
                        Some(scenery_2d::Clip::new(window)),
                    );
                }
                None => {
                    canvas.set_mask(
                        group,
                        Some(Mask::rect(window).feather(along)),
                    );
                }
            }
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
                for &index in active.indices() {
                    let track = &plan.tracks[index];
                    let was_visible = &mut visible[index];
                    let mut presence = timed_presence(
                        &track.spans,
                        time,
                        plan.duration,
                        fade,
                    );
                    if presence == 0.0 {
                        if *was_visible {
                            track.hide(world);
                            *was_visible = false;
                        }
                        continue;
                    }
                    let along = scale.map(track.value);
                    let spacing = (scale
                        .map(track.value + track.level)
                        - along)
                        .abs();
                    if let Some((hidden, visible)) = density {
                        presence *= smooth(
                            (spacing - hidden) / (visible - hidden),
                        );
                    }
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
                    for (id, opacity) in [
                        (
                            track.grid.map(NodeId::from),
                            style.grid_opacity,
                        ),
                        (
                            track.mark.map(NodeId::from),
                            style.grid_opacity,
                        ),
                        (
                            track.text.map(NodeId::from),
                            style.label_opacity,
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
                            let position = if Some(id)
                                == track.text.map(NodeId::from)
                            {
                                axis.label_position(along).0
                            } else {
                                axis.point(along, 0.0)
                            };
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
                                path.stroke != style.grid
                                    || path.stroke_width
                                        != style.width
                            })
                        {
                            let path = world
                                .get_mut(id)
                                .expect("tick exists");
                            path.stroke = style.grid;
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
        let feather = self.edge_feather;
        scene.plan_source(source, move |compiled, samples| {
            let duration = samples
                .last()
                .map_or(0.0, |(time, _)| time.as_secs_f64());
            let mut tracks: Vec<Track> = Vec::new();
            let mut previous = Vec::new();
            let mut ticks = Vec::new();
            let mut texts = Vec::new();
            let fade = fade.min(duration / 4.0);
            let mut previous_scale: Option<&S> = None;
            // Past the mask's window (half a spacing), the outer half of its
            // soft band and a label's half-width (under half a spacing, or
            // labels would overlap), a tick can't show.
            let reach = |scale: &S| {
                spacing(scale, axis.count) + feather / 2.0
            };
            for (time, scale) in &samples {
                // Ticks reaching past the edges, at the step the plot's
                // own span takes, so marks can show there.
                let (wide, count) =
                    widened(scale, axis.count, reach(scale));
                wide.ticks(count, &mut ticks);
                let level = ticks
                    .windows(2)
                    .map(|p| (p[1] - p[0]).abs())
                    .find(|step| *step > 0.0)
                    .unwrap_or_else(|| {
                        let (a, b) = scale.domain();
                        (b - a).abs()
                    });
                let format = formatter.as_ref().map_or_else(
                    || axis.format.clone(),
                    |f| f(&wide, &ticks),
                );
                wide.tick_labels(count, &format, &ticks, &mut texts);
                let mut current = Vec::new();
                for (&value, text) in ticks.iter().zip(&texts) {
                    if text.is_empty()
                        || !in_reach(
                            scale,
                            value,
                            margin,
                            reach(scale),
                        )
                        || filter.as_ref().is_some_and(|f| !f(value))
                    {
                        continue;
                    }
                    let index = tracks
                        .iter()
                        .position(|t| {
                            t.value == value
                                && t.label.as_ref() == text
                        })
                        .unwrap_or_else(|| {
                            tracks.push(Track {
                                value,
                                label: text.as_str().into(),
                                level,
                                spans: Vec::new(),
                                grid: None,
                                mark: None,
                                text: None,
                            });
                            tracks.len() - 1
                        });
                    tracks[index].level =
                        tracks[index].level.max(level);
                    if !previous.contains(&index) {
                        // Reaching the plot shows by position; a tick
                        // added by a spacing change fades in.
                        let entering = previous_scale.is_some_and(
                            |previous: &S| {
                                !in_reach(
                                    previous,
                                    value,
                                    margin,
                                    reach(previous),
                                )
                            },
                        );
                        let start = if time.is_zero() {
                            f64::NEG_INFINITY
                        } else {
                            time.as_secs_f64()
                        };
                        tracks[index].spans.push(Span {
                            start,
                            end: f64::INFINITY,
                            fade_in: !entering,
                            fade_out: true,
                        });
                    }
                    current.push(index);
                }
                for &index in &previous {
                    if !current.contains(&index) {
                        let track = &mut tracks[index];
                        // Leaving past the edge has already hidden it by
                        // position; a tick dropped by a spacing change
                        // fades out.
                        let leaving = !in_reach(
                            scale,
                            track.value,
                            margin,
                            reach(scale),
                        );
                        let span = track
                            .spans
                            .last_mut()
                            .expect("selected tick has a span");
                        span.end = time.as_secs_f64();
                        span.fade_out = !leaving;
                    }
                }
                previous = current;
                previous_scale = Some(scale);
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
                    for (time, scale) in &samples {
                        let visible = in_reach(
                            scale,
                            track.value,
                            margin,
                            reach(scale),
                        );
                        if visible && !inside {
                            track.spans.push(Span {
                                start: if time.is_zero() {
                                    f64::NEG_INFINITY
                                } else {
                                    time.as_secs_f64()
                                },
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
            if fades.is_empty() {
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

/// An edge feather, checked.
///
/// # Panics
///
/// If `width` is negative or not finite.
#[track_caller]
pub(super) fn validated_feather(width: f64) -> f64 {
    assert!(
        width.is_finite() && width >= 0.0,
        "an edge feather must be finite and nonnegative, got {width}"
    );
    width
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

    type Compiled = crate::CompiledScene<scenery_2d::World>;
    /// Each tick's value and presence as last styled.
    type Observed = Arc<Mutex<Vec<(f64, f64)>>>;

    /// An axis sliding 0..100 to 100..200 over 4 s, 4 canvas units a unit
    /// with a tick every 20: the view moves 100 canvas units a second,
    /// and each tick every 0.8 s. With `feather` as its edge feather.
    fn moving_axis(feather: f64) -> (Compiled, Observed) {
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
            .edge_feather(feather)
            .look(move |tick| {
                output
                    .lock()
                    .expect("observer")
                    .push((tick.value, tick.presence));
                TickLook::new().opacity(tick.presence)
            }),
        );
        let compiled = scene
            .compile([left.to(100.0).over(s(4)).ease(ease::linear)]);
        (compiled, seen)
    }

    /// Paints `compiled` as last sampled: the display list and the
    /// canvas x of every grid line and tick mark drawn.
    fn painted(
        compiled: &mut Compiled,
    ) -> (scenery_render::DisplayList, Vec<f64>) {
        use scenery_render::{DisplayList, Item, View};
        let size = super::super::Size::new(400.0, 100.0);
        let view = View {
            viewport: size,
            canvas: size,
            scale_factor: 1.0,
        };
        let mut list = DisplayList::new();
        super::super::Painter::default()
            .paint(compiled, view, &mut list);
        let marks = list
            .items()
            .filter_map(|item| match item {
                // The view centres the canvas.
                Item::Path { transform, .. } => {
                    Some(transform.translation().x - 200.0)
                }
                _ => None,
            })
            .collect();
        (list, marks)
    }

    #[test]
    fn ticks_past_the_edge_keep_their_presence_and_go_inactive_past_reach()
     {
        let (mut compiled, seen) = moving_axis(32.0);
        let count = compiled.model().len();
        let mut observe = |time, value| {
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_secs_f64(time));
            assert_eq!(compiled.model().len(), count);
            let presence = seen
                .lock()
                .expect("observer")
                .iter()
                .find(|(tick, _)| *tick == value)
                .map(|(_, presence)| *presence);
            let (_, marks) = painted(&mut compiled);
            let x = 4.0 * (value - 25.0 * time);
            let drawn =
                marks.iter().any(|mark| (mark - x).abs() < 1e-3);
            (presence, drawn)
        };
        // Tick 20 reaches the left edge at 0.8 s. Its mask fades it from
        // there; its own presence stays whole.
        assert_eq!(observe(0.8, 20.0), (Some(1.0), true));
        assert_eq!(observe(1.5, 20.0), (Some(1.0), true));
        // Past a spacing and half the feather, 96 units, at 1.76 s, it's
        // no longer styled and its nodes are inactive.
        assert_eq!(observe(2.5, 20.0), (None, false));
        // Seeking back brings it back as it was.
        assert_eq!(observe(1.5, 20.0), (Some(1.0), true));
        // An arriving tick likewise: 220 is in reach from 3.84 s.
        assert_eq!(observe(3.5, 220.0), (None, false));
        assert_eq!(observe(3.9, 220.0), (Some(1.0), true));
    }

    #[test]
    fn labels_and_marks_are_masked_along_the_axis_or_clipped_without_feather()
     {
        use scenery_render::Item;
        for feather in [0.0, 24.0] {
            let (mut compiled, _) = moving_axis(feather);
            compiled.sample(s(1));
            let (list, _) = painted(&mut compiled);
            let masks: Vec<_> = list
                .items()
                .filter_map(|item| match item {
                    Item::PushMask { mask, .. } => Some(*mask),
                    _ => None,
                })
                .collect();
            let clips = list
                .items()
                .filter(|item| matches!(item, Item::PushClip { .. }))
                .count();
            if feather == 0.0 {
                assert!(
                    masks.is_empty(),
                    "no feather needs no layers"
                );
                assert!(clips > 0, "no feather clips the marks");
            } else {
                assert!(!masks.is_empty(), "the marks are masked");
                for mask in masks {
                    assert_eq!(mask.feather, Feather::xy(24.0, 0.0));
                    // The plot, widened by half the 80 unit spacing.
                    assert_eq!(
                        (mask.rect.x0, mask.rect.x1),
                        (-40.0, 440.0)
                    );
                    assert!(
                        mask.rect.y0 < -1e4 && mask.rect.y1 > 1e4
                    );
                }
            }
        }
        let side = Axis::new(
            Linear::new((0.0, 100.0), (0.0, 400.0)),
            Side::Left,
        )
        .window((0.0, 400.0), 10.0);
        assert_eq!((side.y0, side.y1), (-10.0, 410.0));
    }

    /// The presence of each tick a moving axis styles at `time`, by
    /// value, for an axis sliding 0..100 to 50..150 between 1 and 2 s
    /// and back between 3 and 4 s.
    fn sliding_axis() -> impl FnMut(f64) -> Vec<(f64, f64)> {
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
        let mut observe = sliding_axis();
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
        // Halfway, going there, coming back, and seeking back to it.
        let going = observe(1.5);
        let coming_back = observe(3.5);
        let seeking = observe(1.5);
        assert!(
            going.contains(&(20.0, 1.0)),
            "past the edge, a tick is whole and left to the mask"
        );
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
            .compile([left.to(100.0).over(s(4)).ease(ease::linear)]);
        // Tick 20 leaves the planning reach, 104 canvas units past the
        // left edge (a spacing and half the default feather), at 1.84 s,
        // and tick 220 enters it on the right at 3.76 s.
        for (time, exiting, entering) in [
            (1.5, true, false),
            (3.9, false, true),
            (1.5, true, false),
        ] {
            seen.lock().expect("observer").clear();
            compiled.sample(Duration::from_secs_f64(time));
            let values = seen.lock().expect("observer");
            assert_eq!(values.contains(&20.0), exiting, "at {time}");
            assert_eq!(
                values.contains(&220.0),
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
}
