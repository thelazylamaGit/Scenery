//! [`Grid`]: lines over cells, and a space to place objects in cell
//! units, seen through a view that zooms and pans inside a fixed frame.

use std::ops::Range;
use std::sync::Arc;

use kurbo::{BezPath, Rect, Size};
use scenery_chart::Linear;

use super::animated_chart::Choice;
use super::{
    ChartView, ChartViewHandle, Color, Group, Handle, Model2d,
    NodeId, Path, Point, Ticks,
};
use crate::{Scene, computed};
use scenery_2d::Insert;

/// The most lines a grid draws each way: past it, a level draws none.
const MOST_LINES: f64 = 10_000.0;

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
/// included, through [`GridHandle::frame`].
///
/// # Examples
///
/// ```
/// use motiongfx::prelude::s;
/// use scenery_motiongfx::canvas::{ChartView, Grid, Ticks, prelude::*};
///
/// let mut scene = Scene::new();
/// let grid = scene.add(
///     Grid::new(128, 128)
///         .frame((640.0, 640.0))
///         .lines(Ticks::spacing(20.0)),
/// );
/// // A cell's highlight and a route through cell centres, in cell units.
/// let picked = scene.add_to(grid, Rectangle::new(0.9, 0.9).position(grid.center(3, 4)));
/// let route = [(0, 0), (1, 0), (1, 1), (2, 1)].map(|(c, r)| grid.center(c, r));
/// scene.add_to(grid, Path::new(route).stroke(Color::WHITE, 2.0));
/// // Focus on the top-left quarter: the frame stays put.
/// scene.compile([grid
///     .view()
///     .domains()
///     .to(ChartView::new(0.0..64.0, 0.0..64.0))
///     .over(s(2))]);
/// # let _ = picked;
/// ```
#[derive(Clone, Debug)]
#[must_use = "a grid is only drawn after it is passed to `scene.add(..)`"]
pub struct Grid {
    columns: u32,
    rows: u32,
    frame: Size,
    view: Option<(Range<f64>, Range<f64>)>,
    lines: Ticks<Linear>,
    color: Color,
    width: f64,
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
            lines: Ticks::every(1.0),
            color: Color::from_rgb8(64, 70, 84),
            width: 1.0,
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
        super::chart_view::validate_range(&columns);
        super::chart_view::validate_range(&rows);
        self.view = Some((columns, rows));
        self
    }

    /// Where its lines go, in cell units, as the view moves:
    ///
    /// | Choice | Zooming in or out |
    /// |---|---|
    /// | [`Ticks::every`] | A line every given number of cells, kept (default: every cell) |
    /// | [`Ticks::spacing`] | Lines about this many canvas units apart, at a power of two cells: halves and quarters of a cell fade in zooming in, every second, fourth… line stays zooming out |
    /// | [`Ticks::fixed`] | The power of two cells the starting view takes at this spacing, kept |
    /// | [`Ticks::at`] | Only at the given columns and rows |
    ///
    /// # Panics
    ///
    /// If a step given with [`Ticks::every`] isn't finite and positive.
    #[track_caller]
    pub fn lines(mut self, ticks: Ticks<Linear>) -> Self {
        if let Choice::Every(step) = ticks.choice() {
            assert!(
                step.is_finite() && *step > 0.0,
                "a grid's line step must be finite and positive, got {step}"
            );
        }
        self.lines = ticks;
        self
    }

    /// Its lines' colour and width in canvas units; a width of 0 draws
    /// none.
    pub fn stroke(mut self, color: Color, width: f64) -> Self {
        self.color = color;
        self.width = width;
        self
    }
}

/// An added [`Grid`]. Pass it to `scene.add_to` to place objects in its
/// cell units; see [`Grid`].
#[derive(Clone, Copy, Debug)]
pub struct GridHandle {
    frame: Handle<Group>,
    content: Handle<Group>,
    view: ChartViewHandle,
}

impl GridHandle {
    /// Its view: the columns (`x_domain`) and rows (`y_domain`) in the
    /// frame. Animate it to zoom and pan the grid inside its frame, as a
    /// chart's view, smooth zooms included.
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

/// The lines a grid draws for one view: those shown fully, and a finer
/// level fading in between them with its opacity.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    lines: Arc<BezPath>,
    finer: Arc<BezPath>,
    finer_opacity: f64,
}

/// Where a grid's lines go, resolved against its starting view.
#[derive(Clone, Debug, PartialEq)]
enum Lines {
    /// Every `step` cells.
    Every(f64),
    /// At a power of two cells, about this many canvas units apart.
    Spacing(f64),
    /// At these columns and rows.
    At(Arc<[f64]>),
}

impl Lines {
    fn new(ticks: &Ticks<Linear>, start: Fit) -> Self {
        match ticks.choice() {
            Choice::Every(step) => Self::Every(*step),
            Choice::Spacing(spacing) => Self::Spacing(*spacing),
            Choice::Fixed(spacing) => {
                Self::Every(power_step(*spacing, start.scale))
            }
            Choice::At(values) => Self::At(values.clone()),
        }
    }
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

/// Pushes into `out` the multiples of `step` in `range`, only the odd
/// ones if `odd`; none past [`MOST_LINES`].
fn multiples(
    range: &Range<f64>,
    step: f64,
    odd: bool,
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
        if !odd || k.rem_euclid(2.0) == 1.0 {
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
    /// The lines for a view fitted as `fit`.
    fn drawn(
        &self,
        fit: Fit,
        frame: Size,
        extent: (f64, f64),
    ) -> Drawn {
        let shown = shown(fit, frame, extent);
        let (mut columns, mut rows) = (Vec::new(), Vec::new());
        let mut level = |step: f64, odd: bool| {
            multiples(&shown.0, step, odd, &mut columns);
            multiples(&shown.1, step, odd, &mut rows);
            Arc::new(path(fit, &shown, &columns, &rows))
        };
        let nothing = || Arc::new(BezPath::new());
        if shown.0.is_empty() || shown.1.is_empty() {
            return Drawn {
                lines: nothing(),
                finer: nothing(),
                finer_opacity: 0.0,
            };
        }
        match self {
            Self::Every(step) => Drawn {
                lines: level(*step, false),
                finer: nothing(),
                finer_opacity: 0.0,
            },
            Self::Spacing(spacing) => {
                let step = power_step(*spacing, fit.scale);
                // The finer level is between half the spacing and the
                // spacing apart: it fades in across that.
                let finer = step / 2.0;
                Drawn {
                    lines: level(step, false),
                    finer: level(finer, true),
                    finer_opacity: (2.0 * finer * fit.scale
                        / spacing
                        - 1.0)
                        .clamp(0.0, 1.0),
                }
            }
            Self::At(values) => {
                let inside = |range: &Range<f64>| -> Vec<f64> {
                    values
                        .iter()
                        .copied()
                        .filter(|value| {
                            range.contains(value)
                                || *value == range.end
                        })
                        .collect()
                };
                Drawn {
                    lines: Arc::new(path(
                        fit,
                        &shown,
                        &inside(&shown.0),
                        &inside(&shown.1),
                    )),
                    finer: nothing(),
                    finer_opacity: 0.0,
                }
            }
        }
    }
}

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
        let fit = Fit::new(frame, &start);
        let lines = Lines::new(&self.lines, fit);
        let drawn = lines.drawn(fit, frame, extent);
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
        let stroke = |path: &BezPath| {
            Path::from_bez_path(path.clone())
                .stroke(self.color, self.width)
        };
        let finer = matches!(lines, Lines::Spacing(_)).then(|| {
            scene.add_to(
                group,
                stroke(&drawn.finer).opacity(drawn.finer_opacity),
            )
        });
        let main = scene.add_to(group, stroke(&drawn.lines));
        let content = scene.add_to(
            group,
            Group::new()
                .fixed_strokes()
                .position(fits.map(|fit| fit.origin()))
                .scale(fits.map(|fit| fit.scale)),
        );
        let drawn =
            fits.map(move |fit| lines.drawn(fit, frame, extent));
        scene.bind(
            main.geometry(),
            drawn.map(|drawn| drawn.lines.clone()),
            std::convert::identity,
        );
        if let Some(finer) = finer {
            scene.bind(
                finer.geometry(),
                drawn.map(|drawn| drawn.finer.clone()),
                std::convert::identity,
            );
            scene.bind(
                finer.opacity(),
                drawn.map(|drawn| drawn.finer_opacity),
                std::convert::identity,
            );
        }
        GridHandle {
            frame: group,
            content,
            view,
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
        let lines = Lines::Every(1.0);
        let all = lines.drawn(
            fit(0.0..10.0, 0.0..10.0),
            FRAME,
            (10.0, 10.0),
        );
        // Eleven each way, edges included.
        assert_eq!(segments(&all.lines).len(), 22);
        // Zoomed out, the lines stop at the grid's edges.
        let out = lines.drawn(
            fit(-10.0..20.0, -10.0..20.0),
            FRAME,
            (10.0, 10.0),
        );
        let edge = fit(-10.0..20.0, -10.0..20.0).point(0.0, 0.0);
        assert_eq!(segments(&out.lines)[0].0, edge);
        assert_eq!(segments(&out.lines).len(), 22);
        // Zoomed in on a corner: only what the frame shows.
        let corner =
            lines.drawn(fit(0.0..2.5, 0.0..2.5), FRAME, (10.0, 10.0));
        assert_eq!(segments(&corner.lines).len(), 6);
        // Panned off the grid: nothing.
        let off = lines.drawn(
            fit(20.0..30.0, 0.0..10.0),
            FRAME,
            (10.0, 10.0),
        );
        assert!(off.lines.elements().is_empty());
    }

    #[test]
    fn spaced_lines_nest_by_powers_of_two_and_fade_in_between() {
        let lines = Lines::Spacing(40.0);
        let extent = (128.0, 128.0);
        // 40 units per cell: lines every cell, halves faded out.
        let cells =
            lines.drawn(fit(0.0..10.0, 0.0..10.0), FRAME, extent);
        assert_eq!(segments(&cells.lines).len(), 22);
        assert_eq!(cells.finer_opacity, 0.0);
        // 60 units per cell: halves are 30 apart, halfway faded in.
        let closer = lines.drawn(
            fit(0.0..400.0 / 60.0, 0.0..400.0 / 60.0),
            FRAME,
            extent,
        );
        assert!((closer.finer_opacity - 0.5).abs() < 1e-9);
        // Halves sit between the cell lines, never on them.
        for (a, b) in segments(&closer.finer) {
            let column = a.x / 60.0 + 400.0 / 120.0;
            assert!(
                (column.fract() - 0.5).abs() < 1e-9 || a.x != b.x
            );
        }
        // Zoomed out to 5 units per cell: every eighth line.
        let out =
            lines.drawn(fit(0.0..80.0, 0.0..80.0), FRAME, extent);
        assert_eq!(segments(&out.lines).len(), 22);
    }

    #[test]
    fn fixed_lines_keep_the_starting_power_of_two() {
        let start = fit(0.0..80.0, 0.0..80.0);
        assert_eq!(
            Lines::new(&Ticks::fixed(40.0), start),
            Lines::Every(8.0)
        );
        assert_eq!(
            Lines::new(&Ticks::every(3.0), start),
            Lines::Every(3.0)
        );
    }
}
