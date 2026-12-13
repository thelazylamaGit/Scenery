//! [`Grid`]: lines over cells, and a space to place objects in cell
//! units, seen through a view that zooms and pans inside a fixed frame.

use std::ops::Range;
use std::sync::Arc;

use kurbo::{BezPath, Rect, Size};
use motiongfx::prelude::ThreadSafe;
use scenery_chart::ZoomPath;

use super::chart_view::{
    Domains, ViewStep, validate_curvature, validate_range,
};
use super::{
    ChartView, ChartViewHandle, Color, Group, Handle, Model2d,
    NodeId, Path, Point,
};
use crate::animate::sealed::Build;
use crate::animation::Change;
use crate::{Animation, Scene, computed};
use scenery_2d::Insert;

/// The most lines a grid draws each way: past it, a level draws none.
const MOST_LINES: f64 = 10_000.0;

/// How strong [`GridLines::divided`]'s fainter lines are.
const DIVIDED_OPACITY: f64 = 0.35;

/// A grid of `columns` by `rows` cells drawn in a fixed frame, through a
/// view of the cells that can zoom and pan, as a chart's does. Add
/// objects under its handle to place them in cell units: they follow the
/// view, so zooming to a corner enlarges the cells and everything on
/// them together.
///
/// Cell units count columns right and rows down from the grid's top-left
/// corner: cell `(c, r)` covers columns `c..c + 1` and rows `r..r + 1`.
/// Inside the grid, canvas y points up, so a row `r` is at y `-r`;
/// [`GridHandle::center`] and [`GridHandle::point`] convert. The view
/// is the part of the grid that stays in the frame, fitted without
/// stretching cells: a view wider than the frame's shape shows more
/// rows, a taller one more columns.
///
/// Strokes under the grid keep their widths in canvas units as it zooms
/// ([`fixed_strokes`](super::Object::fixed_strokes)), and its lines are
/// drawn in the frame, so they stay as wide too. Lines and objects are
/// clipped to the frame. Move, scale or fade the whole grid, frame
/// included, through [`GridHandle::frame`]; for a rounded or outlined
/// frame, add the grid under a group with a rounded clip and draw a
/// rectangle around it.
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::{Grid, GridLines, prelude::*};
///
/// let mut scene = Scene::new();
/// let grid = scene.add(
///     Grid::new(128, 128)
///         .frame((640.0, 640.0))
///         .lines(GridLines::layered(40.0))
///         .border(Color::WHITE, 2.0),
/// );
/// // A cell's highlight and a route through cell centres, in cell units.
/// let picked = scene.add_to(grid, Rectangle::new(0.9, 0.9).position(grid.center(3, 4)));
/// let route = [(0, 0), (1, 0), (1, 1), (2, 1)].map(|(c, r)| grid.center(c, r));
/// scene.add_to(grid, Path::new(route).stroke(Color::WHITE, 2.0));
/// // Focus on the top-left quarter: the frame stays put.
/// scene.compile([grid.zoom().to((0.0..64.0, 0.0..64.0)).over(s(2))]);
/// # let _ = picked;
/// ```
#[derive(Clone, Debug)]
#[must_use = "a grid is only drawn after it is passed to `scene.add(..)`"]
pub struct Grid {
    columns: u32,
    rows: u32,
    frame: Size,
    view: Option<(Range<f64>, Range<f64>)>,
    lines: GridLines,
    color: Color,
    width: f64,
    border: Option<(Color, f64)>,
}

impl Grid {
    /// A grid of `columns` by `rows` cells, each 40 canvas units square
    /// until a [`frame`](Self::frame) is set, showing all of them, with a
    /// 1-unit line at every cell edge.
    ///
    /// # Panics
    ///
    /// If `columns` or `rows` is zero.
    #[track_caller]
    pub fn new(columns: u32, rows: u32) -> Self {
        assert!(
            columns > 0 && rows > 0,
            "a grid needs at least one column and row, got {columns}x{rows}"
        );
        Self {
            columns,
            rows,
            frame: Size::new(
                40.0 * f64::from(columns),
                40.0 * f64::from(rows),
            ),
            view: None,
            lines: GridLines::every(1.0),
            color: Color::from_rgb8(64, 70, 84),
            width: 1.0,
            border: None,
        }
    }

    /// The rectangle the grid is seen in, in canvas units, centred on the
    /// grid's position: what stays still as the view moves.
    ///
    /// # Panics
    ///
    /// If `size` isn't finite and positive.
    #[track_caller]
    pub fn frame(mut self, size: impl Into<Size>) -> Self {
        let size = size.into();
        assert!(
            size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0,
            "a grid's frame must be finite and positive, got {size:?}"
        );
        self.frame = size;
        self
    }

    /// The part of the grid the frame starts on, in cell units: columns
    /// and rows, which may be fractional or reach past the grid. All of
    /// it by default.
    ///
    /// # Panics
    ///
    /// If a range is not finite and increasing.
    #[track_caller]
    pub fn view(
        mut self,
        columns: Range<f64>,
        rows: Range<f64>,
    ) -> Self {
        validate_range(&columns);
        validate_range(&rows);
        self.view = Some((columns, rows));
        self
    }

    /// Where its lines go as the view zooms; a line at every cell edge,
    /// kept, by default. See [`GridLines`].
    pub fn lines(mut self, lines: GridLines) -> Self {
        self.lines = lines;
        self
    }

    /// Its lines' colour and width in canvas units; a width of 0 draws
    /// none. Fainter lines are this colour, faded.
    pub fn stroke(mut self, color: Color, width: f64) -> Self {
        self.color = color;
        self.width = width;
        self
    }

    /// Outline the grid's own edge, which moves with the view, in `color`
    /// and `width` canvas units, over its lines. For an outline of the
    /// frame, which stays still, draw a rectangle around the grid.
    pub fn border(mut self, color: Color, width: f64) -> Self {
        self.border = Some((color, width));
        self
    }
}

/// Where a [`Grid`]'s lines go as its view zooms. Steps and spacings are
/// in cells and canvas units:
///
/// | Lines | Zooming in or out |
/// |---|---|
/// | [`every`](Self::every) | Kept every so many cells: they spread apart and crowd together |
/// | [`divided`](Self::divided) | Kept, with fainter lines dividing each gap |
/// | [`adaptive`](Self::adaptive) | Halved or doubled to stay about a spacing apart; finer lines fade in only as cells grow |
/// | [`layered`](Self::layered) | As adaptive, with fainter levels between them always: halves strengthen into lines as quarters fade in |
///
/// Adaptive and layered lines step by powers of two cells, so every
/// level splits the one above it and lines stay on cell edges, splitting
/// cells into halves and quarters when zoomed in close.
#[derive(Clone, Debug, PartialEq)]
pub struct GridLines(Lines);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Lines {
    /// Every `step` cells, with `parts` fainter lines' gaps between.
    Every { step: f64, parts: u32 },
    /// At a power of two cells, about `spacing` canvas units apart, with
    /// `depth` finer levels fading in below it.
    Spacing { spacing: f64, depth: u8 },
}

impl GridLines {
    /// A line every `cells` cells, kept as the view zooms.
    ///
    /// # Panics
    ///
    /// If `cells` isn't finite and positive.
    #[track_caller]
    pub fn every(cells: f64) -> Self {
        Self::divided(cells, 1)
    }

    /// A line every `cells` cells, with fainter lines dividing each gap
    /// into `parts`, as manim's number plane: kept as the view zooms.
    ///
    /// # Panics
    ///
    /// If `cells` isn't finite and positive, or `parts` is zero.
    #[track_caller]
    pub fn divided(cells: f64, parts: u32) -> Self {
        assert!(
            cells.is_finite() && cells > 0.0,
            "grid lines need a finite, positive step, got {cells}"
        );
        assert!(parts > 0, "a gap divides into at least one part");
        Self(Lines::Every { step: cells, parts })
    }

    /// Lines about `spacing` canvas units apart, at a power of two cells,
    /// halved or doubled as the view zooms; the finer level fades in as it
    /// nears the spacing, so there is mostly one level showing.
    ///
    /// # Panics
    ///
    /// If `spacing` isn't finite and positive.
    #[track_caller]
    pub fn adaptive(spacing: f64) -> Self {
        Self::spaced(spacing, 1)
    }

    /// Lines as [`adaptive`](Self::adaptive), with two fainter levels
    /// always between them, as Desmos's and Blender's grids: each
    /// strengthens as the view zooms in, from nothing at a quarter of the
    /// spacing apart to full at the spacing.
    ///
    /// # Panics
    ///
    /// If `spacing` isn't finite and positive.
    #[track_caller]
    pub fn layered(spacing: f64) -> Self {
        Self::spaced(spacing, 2)
    }

    #[track_caller]
    fn spaced(spacing: f64, depth: u8) -> Self {
        assert!(
            spacing.is_finite() && spacing > 0.0,
            "grid lines need a finite, positive spacing, got {spacing}"
        );
        Self(Lines::Spacing { spacing, depth })
    }

    /// How many paths draw these lines: one per level.
    fn levels(&self) -> usize {
        match self.0 {
            Lines::Every { parts: 1, .. } => 1,
            Lines::Every { .. } => 2,
            Lines::Spacing { depth, .. } => 1 + usize::from(depth),
        }
    }
}

/// An added [`Grid`]. Pass it to `scene.add_to` to place objects in its
/// cell units; see [`Grid`].
#[derive(Clone, Copy, Debug)]
pub struct GridHandle {
    frame: Handle<Group>,
    content: Handle<Group>,
    view: ChartViewHandle,
    extent: (f64, f64),
}

impl GridHandle {
    /// A zoom of its view, kept over the grid; animate it with
    /// `.to((columns, rows))`. See [`GridZoom`].
    pub fn zoom(self) -> GridZoom {
        GridZoom {
            view: self.view,
            curvature: None,
            bounds: Some(self.extent),
        }
    }

    /// Its view: the columns (`x_domain`) and rows (`y_domain`) in the
    /// frame, to read, bind or animate one at a time.
    pub fn view(self) -> ChartViewHandle {
        self.view
    }

    /// The group holding the whole grid, frame included: move, scale,
    /// turn or fade it like any object.
    pub fn frame(self) -> Handle<Group> {
        self.frame
    }

    /// The centre of cell `(column, row)`, in the grid's cell units.
    #[must_use]
    pub fn center(self, column: i32, row: i32) -> Point {
        self.point(f64::from(column) + 0.5, f64::from(row) + 0.5)
    }

    /// The point `column` columns right and `row` rows down from the
    /// grid's top-left corner, in its cell units.
    #[must_use]
    pub fn point(self, column: f64, row: f64) -> Point {
        Point::new(column, -row)
    }
}

/// Places objects in the grid's cell units.
impl From<GridHandle> for NodeId {
    fn from(grid: GridHandle) -> Self {
        grid.content.into()
    }
}

/// A grid's view moving to other columns and rows, both at once: direct
/// by default, or [`smooth`](Self::smooth). Animate it like any value,
/// with a `(columns, rows)` pair: `.to(..)`, `.to_with(..)`, `.from(..)`
/// or `.set(..)`, timed with `.over(..)`, `.ease(..)` or a spring.
///
/// A direct zoom between views on the grid stays on it; a smooth one,
/// which pulls back mid-way, keeps over the grid with less curvature
/// where it would pull back past its edges, unless
/// [`unbounded`](Self::unbounded).
#[derive(Clone, Copy, Debug)]
#[must_use = "a zoom does nothing until it is animated"]
pub struct GridZoom {
    view: ChartViewHandle,
    /// `None` for a direct zoom.
    curvature: Option<f64>,
    /// The grid's columns and rows, which a smooth path stays over.
    bounds: Option<(f64, f64)>,
}

impl GridZoom {
    /// Zoom along a smooth path that pulls back mid-way to show where it's
    /// going, as D3's `interpolateZoom` does, with curvature √2.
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

    /// Let a smooth path pull back past the grid's edges, keeping its
    /// full curvature.
    pub fn unbounded(mut self) -> Self {
        self.bounds = None;
        self
    }
}

/// Columns and rows of a grid's view.
type View = (Range<f64>, Range<f64>);

fn domains((x, y): View) -> Domains {
    Domains { x, y }
}

impl<M: Model2d> Build<M> for GridZoom {
    type Value = View;

    #[track_caller]
    fn build<A>(self, change: Change<View, A>) -> Animation<M>
    where
        A: Fn(&View) -> View + Clone + ThreadSafe,
    {
        let change = match change {
            Change::To(view) => Change::To(domains(view)),
            Change::From(view) => Change::From(domains(view)),
            Change::With(calculate) => {
                Change::With(move |view: &Domains| {
                    domains(calculate(&(
                        view.x.clone(),
                        view.y.clone(),
                    )))
                })
            }
        };
        let bounds =
            self.bounds.map_or([None, None], |(columns, rows)| {
                [Some((0.0, columns)), Some((0.0, rows))]
            });
        ViewStep {
            view: self.view,
            curvature: self.curvature,
            bounds,
            change,
        }
        .build()
    }
}

/// Where a view puts the cells in the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Canvas units per cell.
    scale: f64,
    /// The view's centre column and row, at the frame's centre.
    column: f64,
    row: f64,
}

impl Fit {
    /// The view fitted into `frame` without stretching cells.
    fn new(frame: Size, view: &ChartView) -> Self {
        let (columns, rows) = (view.x_domain(), view.y_domain());
        Self {
            scale: (frame.width / (columns.end - columns.start))
                .min(frame.height / (rows.end - rows.start)),
            column: (columns.start + columns.end) / 2.0,
            row: (rows.start + rows.end) / 2.0,
        }
    }

    /// Where `column`, `row` is in the frame.
    fn point(self, column: f64, row: f64) -> Point {
        Point::new(
            (column - self.column) * self.scale,
            (self.row - row) * self.scale,
        )
    }

    /// The cell-unit group's position: where cell space's origin is.
    fn origin(self) -> Point {
        self.point(0.0, 0.0)
    }
}

/// One level of a grid's lines for one view, and its opacity.
#[derive(Clone, Debug, PartialEq)]
struct Level {
    path: Arc<BezPath>,
    opacity: f64,
}

/// The power of two cells at least `spacing` canvas units apart, at
/// `scale` canvas units per cell.
fn power_step(spacing: f64, scale: f64) -> f64 {
    (spacing / scale).log2().ceil().exp2()
}

/// The grid's columns and rows the frame shows, as `(columns, rows)`.
fn shown(
    fit: Fit,
    frame: Size,
    extent: (f64, f64),
) -> (Range<f64>, Range<f64>) {
    let (half_columns, half_rows) = (
        frame.width / 2.0 / fit.scale,
        frame.height / 2.0 / fit.scale,
    );
    (
        (fit.column - half_columns).max(0.0)
            ..(fit.column + half_columns).min(extent.0),
        (fit.row - half_rows).max(0.0)
            ..(fit.row + half_rows).min(extent.1),
    )
}

/// Pushes into `out` the multiples of `step` in `range`, leaving out
/// every `skip`th from zero if given; none past [`MOST_LINES`].
fn multiples(
    range: &Range<f64>,
    step: f64,
    skip: Option<f64>,
    out: &mut Vec<f64>,
) {
    out.clear();
    // Lines on the grid's edges stay through rounding.
    let slack = 1e-9 * step;
    let first = ((range.start - slack) / step).ceil();
    let last = ((range.end + slack) / step).floor();
    let count = last - first;
    if count.is_nan() || count >= MOST_LINES {
        return;
    }
    let mut k = first;
    while k <= last {
        if skip.is_none_or(|skip| k.rem_euclid(skip) != 0.0) {
            out.push(k * step);
        }
        k += 1.0;
    }
}

/// A path through the lines at `columns` and `rows`, across what's shown.
fn path(
    fit: Fit,
    shown: &(Range<f64>, Range<f64>),
    columns: &[f64],
    rows: &[f64],
) -> BezPath {
    let (across, down) = shown;
    let mut path = BezPath::new();
    for &column in columns {
        path.move_to(fit.point(column, down.start));
        path.line_to(fit.point(column, down.end));
    }
    for &row in rows {
        path.move_to(fit.point(across.start, row));
        path.line_to(fit.point(across.end, row));
    }
    path
}

impl Lines {
    /// Each level's lines for a view fitted as `fit`, coarsest first,
    /// [`GridLines::levels`] of them.
    fn drawn(
        self,
        fit: Fit,
        frame: Size,
        extent: (f64, f64),
    ) -> Vec<Level> {
        let shown = shown(fit, frame, extent);
        let visible = !shown.0.is_empty() && !shown.1.is_empty();
        let (mut columns, mut rows) = (Vec::new(), Vec::new());
        let mut level = |step: f64,
                         skip: Option<f64>,
                         opacity: f64| {
            if visible {
                multiples(&shown.0, step, skip, &mut columns);
                multiples(&shown.1, step, skip, &mut rows);
            }
            Level {
                path: Arc::new(path(fit, &shown, &columns, &rows)),
                opacity,
            }
        };
        match self {
            Self::Every { step, parts } => {
                let mut levels = vec![level(step, None, 1.0)];
                if parts > 1 {
                    let part = step / f64::from(parts);
                    levels.push(level(
                        part,
                        Some(f64::from(parts)),
                        DIVIDED_OPACITY,
                    ));
                }
                levels
            }
            Self::Spacing { spacing, depth } => {
                let step = power_step(spacing, fit.scale);
                let depth_f = f64::from(depth);
                let mut levels = vec![level(step, None, 1.0)];
                for k in 1..=depth {
                    let finer = step / f64::from(k).exp2();
                    // Full at the spacing apart, nothing at a 2^depth-th
                    // of it, by the zoom's own measure: its logarithm.
                    let apart = finer * fit.scale;
                    let opacity =
                        ((apart / spacing).log2() / depth_f + 1.0)
                            .clamp(0.0, 1.0);
                    levels.push(level(finer, Some(2.0), opacity));
                }
                levels
            }
        }
    }
}

/// The outline of the grid's shown part of its edge, in the frame.
fn border(fit: Fit, extent: (f64, f64)) -> Arc<BezPath> {
    let (a, b) = (fit.point(0.0, 0.0), fit.point(extent.0, extent.1));
    Arc::new(Rect::from_points(a, b).to_path(0.1))
}

use kurbo::Shape as _;

impl<M: Model2d> Insert<Scene<M>> for Grid {
    type Output = GridHandle;

    #[track_caller]
    fn insert(
        self,
        scene: &mut Scene<M>,
        parent: Option<NodeId>,
    ) -> GridHandle {
        let extent = (f64::from(self.columns), f64::from(self.rows));
        let (columns, rows) =
            self.view.unwrap_or((0.0..extent.0, 0.0..extent.1));
        let start = ChartView::new(columns, rows);
        let frame = self.frame;
        let lines = self.lines.0;
        let fit = Fit::new(frame, &start);
        let view = start.register(scene);
        let fits = computed(view.domains(), move |view| {
            Fit::new(frame, &view)
        });
        let group = Group::new()
            .clip(Rect::from_center_size(Point::ZERO, frame));
        let group = match parent {
            Some(parent) => scene.add_to(parent, group),
            None => scene.add(group),
        };
        // Finest first, so stronger lines draw over fainter ones.
        let start_levels = lines.drawn(fit, frame, extent);
        let paths: Vec<_> = start_levels
            .iter()
            .rev()
            .map(|level| {
                scene.add_to(
                    group,
                    Path::from_bez_path((*level.path).clone())
                        .stroke(self.color, self.width)
                        .opacity(level.opacity),
                )
            })
            .collect();
        let content = scene.add_to(
            group,
            Group::new()
                .fixed_strokes()
                .position(fits.map(|fit| fit.origin()))
                .scale(fits.map(|fit| fit.scale)),
        );
        let drawn =
            fits.map(move |fit| lines.drawn(fit, frame, extent));
        let count = self.lines.levels();
        for (index, handle) in paths.into_iter().enumerate() {
            let at = count - 1 - index;
            scene.bind(
                handle.geometry(),
                drawn.map(move |levels| levels[at].path.clone()),
                std::convert::identity,
            );
            if at > 0 {
                scene.bind(
                    handle.opacity(),
                    drawn.map(move |levels| levels[at].opacity),
                    std::convert::identity,
                );
            }
        }
        if let Some((color, width)) = self.border {
            // Over the content, so cells at the edge don't cover it.
            let edge = scene.add_to(
                group,
                Path::from_bez_path((*border(fit, extent)).clone())
                    .stroke(color, width),
            );
            scene.bind(
                edge.geometry(),
                fits.map(move |fit| border(fit, extent)),
                std::convert::identity,
            );
        }
        GridHandle {
            frame: group,
            content,
            view,
            extent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Size = Size::new(400.0, 400.0);

    fn fit(columns: Range<f64>, rows: Range<f64>) -> Fit {
        Fit::new(FRAME, &ChartView::new(columns, rows))
    }

    /// Each line's ends, in the frame.
    fn segments(path: &BezPath) -> Vec<(Point, Point)> {
        path.elements()
            .chunks(2)
            .map(|pair| match pair {
                [
                    kurbo::PathEl::MoveTo(a),
                    kurbo::PathEl::LineTo(b),
                ] => (*a, *b),
                other => panic!("a line, not {other:?}"),
            })
            .collect()
    }

    fn lines(lines: GridLines, fit: Fit) -> Vec<Level> {
        lines.0.drawn(fit, FRAME, (128.0, 128.0))
    }

    #[test]
    fn a_view_fits_without_stretching_and_maps_rows_down() {
        let whole = fit(0.0..10.0, 0.0..10.0);
        assert_eq!(whole.scale, 40.0);
        assert_eq!(whole.point(0.0, 0.0), Point::new(-200.0, 200.0));
        assert_eq!(
            whole.point(10.0, 10.0),
            Point::new(200.0, -200.0)
        );
        // Wider than the frame: it fits the columns, showing more rows.
        let wide = fit(0.0..20.0, 0.0..10.0);
        assert_eq!(wide.scale, 20.0);
        assert_eq!(wide.point(10.0, 5.0), Point::ZERO);
    }

    #[test]
    fn lines_cover_the_shown_part_of_the_grid_only() {
        let every = GridLines::every(1.0).0;
        let drawn = |fit| every.drawn(fit, FRAME, (10.0, 10.0));
        // Eleven each way, edges included.
        let all = drawn(fit(0.0..10.0, 0.0..10.0));
        assert_eq!(segments(&all[0].path).len(), 22);
        // Zoomed out, the lines stop at the grid's edges.
        let out = drawn(fit(-10.0..20.0, -10.0..20.0));
        let edge = fit(-10.0..20.0, -10.0..20.0).point(0.0, 0.0);
        assert_eq!(segments(&out[0].path)[0].0, edge);
        assert_eq!(segments(&out[0].path).len(), 22);
        // Zoomed in on a corner: only what the frame shows.
        let corner = drawn(fit(0.0..2.5, 0.0..2.5));
        assert_eq!(segments(&corner[0].path).len(), 6);
        // Panned off the grid: nothing.
        let off = drawn(fit(20.0..30.0, 0.0..10.0));
        assert!(off[0].path.elements().is_empty());
    }

    #[test]
    fn divided_lines_add_a_faint_level_between_kept_ones() {
        let levels = lines(
            GridLines::divided(4.0, 4),
            fit(0.0..8.0, 0.0..8.0),
        );
        assert_eq!(levels.len(), 2);
        // Lines at 0, 4 and 8 each way; the 6 between them faint.
        assert_eq!(segments(&levels[0].path).len(), 6);
        assert_eq!(segments(&levels[1].path).len(), 12);
        assert_eq!(levels[1].opacity, DIVIDED_OPACITY);
    }

    #[test]
    fn adaptive_lines_nest_by_powers_of_two_and_fade_in_between() {
        let adaptive = GridLines::adaptive(40.0);
        // 40 units per cell: lines every cell, halves faded out.
        let cells =
            lines(adaptive.clone(), fit(0.0..10.0, 0.0..10.0));
        assert_eq!(segments(&cells[0].path).len(), 22);
        assert_eq!(cells[1].opacity, 0.0);
        // 60 units per cell: halves 30 apart, partly in, by the log.
        let between =
            lines(adaptive.clone(), fit(0.0..400.0 / 60.0, 0.0..1.0));
        assert!((between[1].opacity - 1.5f64.log2()).abs() < 1e-9);
        // Just under 80: halves nearly 40 apart, about to take over,
        // between the cell lines only: 5 each way.
        let closer =
            lines(adaptive.clone(), fit(0.0..5.0 + 1e-9, 0.0..5.0));
        assert!(closer[1].opacity > 0.99);
        assert_eq!(segments(&closer[1].path).len(), 10);
        // Zoomed out to 5 units per cell: every eighth line.
        let out = lines(adaptive, fit(0.0..80.0, 0.0..80.0));
        assert_eq!(segments(&out[0].path).len(), 22);
    }

    #[test]
    fn layered_lines_always_show_a_fainter_level() {
        // At every zoom, one finer level is between half and full
        // strength, and the next below it fading.
        for cells in [10.0, 13.0, 17.0, 23.0, 31.0] {
            let levels = lines(
                GridLines::layered(40.0),
                fit(0.0..cells, 0.0..cells),
            );
            assert_eq!(levels.len(), 3);
            assert!(
                (0.5..1.0).contains(&levels[1].opacity),
                "{cells}"
            );
            assert!(
                (0.0..0.5).contains(&levels[2].opacity),
                "{cells}"
            );
        }
    }
}
