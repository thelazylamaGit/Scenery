//! [`Plot`] and [`Axis`]: charts drawn through scales from
//! [`scenery_chart`].

use scenery_chart::{AreaPoint, Curve, Lines, Scale};

use super::{
    BezPath, Group, Model2d, Object, Path, Point, Rect, Text,
    TextAlign, Trim,
};

/// Which side of a plot an axis runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// Below the plot, labels underneath.
    Bottom,
    /// Above the plot, labels on top.
    Top,
    /// Left of the plot, labels to the left.
    Left,
    /// Right of the plot, labels to the right.
    Right,
}

impl Side {
    /// Whether the axis runs along x.
    pub(super) fn horizontal(self) -> bool {
        matches!(self, Self::Bottom | Self::Top)
    }

    /// Whether the axis is on the far side of the plot (top or right).
    fn far(self) -> bool {
        matches!(self, Self::Top | Self::Right)
    }
}

/// A plot area: an x and a y [`Scale`] whose ranges are positions in the
/// plot's own space (canvas units, y up). It draws data as lines and
/// areas, gives the axes for its sides, and the clipped group to put data
/// in. Like [`Axes`](super::Axes) it is a description, not an object:
/// add its parts under one [`Group`] to place, move or fade the chart as
/// one.
///
/// ```
/// use scenery_motiongfx::canvas::prelude::*;
/// use scenery_chart::{Curve, Linear};
/// use scenery_motiongfx::canvas::{Plot, Side, colors};
///
/// let prices = [(2000.0, 12.0), (2010.0, 30.0), (2020.0, 260.0)];
/// let plot = Plot::new(
///     Linear::new((2000.0, 2020.0), (0.0, 800.0)),
///     Linear::new((0.0, 300.0), (0.0, 400.0)).nice(5.0),
/// );
/// let x_axis = plot.x_axis(Side::Bottom).ticks(5.0);
/// let y_axis = plot.y_axis(Side::Left).ticks(5.0);
///
/// let mut scene = Scene::new();
/// let chart = scene.add(Group::new().position((-400.0, -200.0)));
/// scene.add_to(chart, (
///     y_axis.grid().stroke(Color::from_rgb8(80, 80, 80), 1.0),
///     x_axis.line().stroke(colors::WHITE, 2.0),
///     x_axis.labels(),
///     y_axis.labels(),
/// ));
/// let data = scene.add_to(chart, plot.clip());
/// scene.add_to(data, plot.line(prices, Curve::MonotoneX).stroke(colors::BLUE, 3.0));
/// assert_eq!(plot.point(2010.0, 150.0), Point::new(400.0, 200.0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plot<X, Y> {
    x: X,
    y: Y,
}

impl<X: Scale, Y: Scale> Plot<X, Y> {
    /// The plot of `x` against `y`.
    #[must_use]
    pub fn new(x: X, y: Y) -> Self {
        Self { x, y }
    }

    /// The x scale.
    #[must_use]
    pub fn x(&self) -> &X {
        &self.x
    }

    /// The y scale.
    #[must_use]
    pub fn y(&self) -> &Y {
        &self.y
    }

    /// Where the data point (`x`, `y`) is in the plot's space.
    #[must_use]
    pub fn point(&self, x: f64, y: f64) -> Point {
        Point::new(self.x.map(x), self.y.map(y))
    }

    /// The plot area: the box the scales' ranges span.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let ((x0, x1), (y0, y1)) = (self.x.range(), self.y.range());
        Rect::new(x0, y0, x1, y1).abs()
    }

    /// A group clipped to the plot area: add data under it, so lines and
    /// areas end at the plot's edges, stroke width and joins included.
    pub fn clip<M: Model2d>(&self) -> Object<Group, M> {
        Group::new().clip(self.bounds())
    }

    /// The axis along x on `side` (bottom or top), its grid lines
    /// spanning the plot's height.
    ///
    /// # Panics
    ///
    /// If `side` is left or right.
    #[must_use]
    #[track_caller]
    pub fn x_axis(&self, side: Side) -> Axis<X>
    where
        X: Clone,
    {
        assert!(
            side.horizontal(),
            "an x axis runs along the top or bottom, not {side:?}"
        );
        let bounds = self.bounds();
        Axis::new(self.x.clone(), side).across((bounds.y0, bounds.y1))
    }

    /// The axis along y on `side` (left or right), its grid lines
    /// spanning the plot's width.
    ///
    /// # Panics
    ///
    /// If `side` is top or bottom.
    #[must_use]
    #[track_caller]
    pub fn y_axis(&self, side: Side) -> Axis<Y>
    where
        Y: Clone,
    {
        assert!(
            !side.horizontal(),
            "a y axis runs along the left or right, not {side:?}"
        );
        let bounds = self.bounds();
        Axis::new(self.y.clone(), side).across((bounds.x0, bounds.x1))
    }

    /// A line through the data `points`, given as (x, y) in data units,
    /// drawn with `curve`; a `None` leaves a gap. It reveals along x
    /// ([`Trim::X`]) when its `end` animates.
    pub fn line<M: Model2d, P: Into<Option<(f64, f64)>>>(
        &self,
        points: impl IntoIterator<Item = P>,
        curve: Curve,
    ) -> Object<Path, M> {
        let mut path = BezPath::new();
        Lines::new(curve).line(
            points
                .into_iter()
                .map(|p| p.into().map(|(x, y)| self.point(x, y))),
            &mut path,
        );
        Path::from_bez_path(path).trim_by(Trim::X)
    }

    /// The area between the data `points`, given as (x, y) in data units,
    /// and the value `baseline`, drawn with `curve`; a `None` leaves a
    /// gap. Fill it to shade under a line.
    pub fn area<M: Model2d, P: Into<Option<(f64, f64)>>>(
        &self,
        points: impl IntoIterator<Item = P>,
        baseline: f64,
        curve: Curve,
    ) -> Object<Path, M> {
        let base = self.y.map(baseline);
        let mut path = BezPath::new();
        Lines::new(curve).area(
            points.into_iter().map(|p| {
                p.into().map(|(x, y)| {
                    AreaPoint::vertical(
                        self.x.map(x),
                        self.y.map(y),
                        base,
                    )
                })
            }),
            &mut path,
        );
        Path::from_bez_path(path)
    }
}

/// An axis for one [`Scale`] along one [`Side`] of a plot: its line,
/// tick marks, grid lines and labels, each a separate part to style and
/// add. Positions are in the plot's space, as [`Plot`] places them; get
/// one from [`Plot::x_axis`] or [`Plot::y_axis`]. The defaults are D3's:
/// about 10 ticks, marks 6 units long and labels 3 units past them.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis<S: Scale> {
    pub(super) scale: S,
    pub(super) side: Side,
    pub(super) count: f64,
    pub(super) format: S::Format,
    /// The plot's extent across the axis, from its near side to its far.
    pub(super) across: (f64, f64),
    pub(super) tick_size: f64,
    pub(super) padding: f64,
    pub(super) label_size: f64,
}

impl<S: Scale> Axis<S> {
    /// The axis of `scale` on `side`, its grid lines spanning nothing
    /// until given [`across`](Self::across).
    #[must_use]
    pub fn new(scale: S, side: Side) -> Self {
        Self {
            format: scale.default_format(),
            scale,
            side,
            count: 10.0,
            across: (0.0, 0.0),
            tick_size: 6.0,
            padding: 3.0,
            label_size: 16.0,
        }
    }

    /// About `count` ticks, which may be fractional: a plot's length over
    /// the spacing wanted, say.
    #[must_use]
    pub fn ticks(self, count: f64) -> Self {
        Self { count, ..self }
    }

    /// Labels in `format`, with the precision the ticks need unless it
    /// has one.
    #[must_use]
    pub fn format(self, format: S::Format) -> Self {
        Self { format, ..self }
    }

    /// The plot's extent across the axis, `(near, far)`: where grid lines
    /// run, and the near or far edge the axis sits on.
    #[must_use]
    pub fn across(self, across: (f64, f64)) -> Self {
        Self { across, ..self }
    }

    /// Tick marks `length` units long, outwards from the plot.
    #[must_use]
    pub fn tick_size(self, length: f64) -> Self {
        Self {
            tick_size: length,
            ..self
        }
    }

    /// Labels `gap` units past the tick marks.
    #[must_use]
    pub fn padding(self, gap: f64) -> Self {
        Self {
            padding: gap,
            ..self
        }
    }

    /// Labels `size` units high, also what places them.
    #[must_use]
    pub fn label_size(self, size: f64) -> Self {
        Self {
            label_size: size,
            ..self
        }
    }

    /// The scale.
    #[must_use]
    pub fn scale(&self) -> &S {
        &self.scale
    }

    /// The values ticked.
    #[must_use]
    pub fn tick_values(&self) -> Vec<f64> {
        let mut ticks = Vec::new();
        self.scale.ticks(self.count, &mut ticks);
        ticks
    }

    /// The edge of the plot the axis is on, across it.
    pub(super) fn edge(&self) -> f64 {
        if self.side.far() {
            self.across.1
        } else {
            self.across.0
        }
    }

    /// Which way is outwards from the plot, across the axis.
    pub(super) fn outwards(&self) -> f64 {
        if self.side.far() { 1.0 } else { -1.0 }
    }

    /// The plot's `edges` along the axis widened by `padding` each way,
    /// and unbounded across it: where marks along the axis can show.
    pub(super) fn window(
        &self,
        (low, high): (f64, f64),
        padding: f64,
    ) -> Rect {
        // Far enough across to never cut a label, and near enough that a
        // mask's soft edge along the axis keeps f32 precision.
        const ACROSS: f64 = 1e5;
        let (start, end) = (low - padding, high + padding);
        if self.side.horizontal() {
            Rect::new(start, -ACROSS, end, ACROSS)
        } else {
            Rect::new(-ACROSS, start, ACROSS, end)
        }
    }

    /// The point `along` the axis and `across` it.
    pub(super) fn point(&self, along: f64, across: f64) -> Point {
        if self.side.horizontal() {
            Point::new(along, across)
        } else {
            Point::new(across, along)
        }
    }

    /// A path of one segment per tick, from `from` to `to` across.
    pub(super) fn label_position(
        &self,
        along: f64,
    ) -> (Point, TextAlign) {
        let across = self.edge()
            + self.outwards()
                * (self.tick_size.max(0.0) + self.padding);
        // A text position marks the top of a block, whose default line height is 1.3 em.
        match self.side {
            Side::Bottom => {
                (Point::new(along, across), TextAlign::Center)
            }
            Side::Top => (
                Point::new(along, across + 1.3 * self.label_size),
                TextAlign::Center,
            ),
            Side::Left => (
                Point::new(across, along + 0.65 * self.label_size),
                TextAlign::Right,
            ),
            Side::Right => (
                Point::new(across, along + 0.65 * self.label_size),
                TextAlign::Left,
            ),
        }
    }

    /// A path of one segment per tick, from `from` to `to` across.
    fn segments<M: Model2d>(
        &self,
        from: f64,
        to: f64,
    ) -> Object<Path, M> {
        let mut path = BezPath::new();
        for value in self.tick_values() {
            let along = self.scale.map(value);
            path.move_to(self.point(along, from));
            path.line_to(self.point(along, to));
        }
        Path::from_bez_path(path)
    }

    /// The axis line along the plot's edge, the scale's range long.
    pub fn line<M: Model2d>(&self) -> Object<Path, M> {
        let (start, end) = self.scale.range();
        let edge = self.edge();
        let mut path = BezPath::new();
        path.move_to(self.point(start, edge));
        path.line_to(self.point(end, edge));
        Path::from_bez_path(path)
    }

    /// A tick mark at each tick, outwards from the plot's edge.
    pub fn tick_marks<M: Model2d>(&self) -> Object<Path, M> {
        let edge = self.edge();
        self.segments(edge, edge + self.outwards() * self.tick_size)
    }

    /// A grid line at each tick, across the plot.
    pub fn grid<M: Model2d>(&self) -> Object<Path, M> {
        self.segments(self.across.0, self.across.1)
    }

    /// A label at each labelled tick, past the tick marks: centred under
    /// or over a horizontal axis, level with the tick beside a vertical
    /// one. Style them by mapping each, say with `.style(..)`; their size
    /// comes from [`label_size`](Self::label_size), which places them.
    #[must_use]
    pub fn labels<M: Model2d>(&self) -> Vec<Object<Text, M>> {
        let ticks = self.tick_values();
        let mut labels = Vec::new();
        self.scale.tick_labels(
            self.count,
            &self.format,
            &ticks,
            &mut labels,
        );
        let size = self.label_size;
        ticks
            .iter()
            .zip(labels)
            .filter(|(_, label)| !label.is_empty())
            .map(|(&value, label)| {
                let along = self.scale.map(value);
                let (position, align) = self.label_position(along);
                Text::new(label.as_str())
                    .font_size(size)
                    .align(align)
                    .position(position)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Scene;
    use super::*;
    use kurbo::PathEl;
    use scenery_chart::{Linear, Log, NumberFormat};

    fn geometry(path: Object<Path>) -> BezPath {
        (*path.state().kind.geometry).clone()
    }

    fn plot() -> Plot<Linear, Linear> {
        Plot::new(
            Linear::new((0.0, 1.0), (10.0, 110.0)),
            Linear::new((0.0, 1.0), (20.0, 220.0)),
        )
    }

    #[test]
    fn each_side_places_lines_marks_and_grid_at_the_plot_edges() {
        let plot = plot();
        for (axis, edge, end, horizontal) in [
            (plot.x_axis(Side::Bottom), 20.0, 14.0, true),
            (plot.x_axis(Side::Top), 220.0, 226.0, true),
            (plot.y_axis(Side::Left), 10.0, 4.0, false),
            (plot.y_axis(Side::Right), 110.0, 116.0, false),
        ] {
            let axis = axis.ticks(2.0);
            let point = |along, across| {
                if horizontal {
                    Point::new(along, across)
                } else {
                    Point::new(across, along)
                }
            };
            let (start, stop) = axis.scale().range();
            assert_eq!(
                geometry(axis.line()).elements(),
                &[
                    PathEl::MoveTo(point(start, edge)),
                    PathEl::LineTo(point(stop, edge)),
                ]
            );
            let along = [start, (start + stop) / 2.0, stop];
            for (path, from, to) in [
                (axis.tick_marks(), edge, end),
                (axis.grid(), axis.across.0, axis.across.1),
            ] {
                let expected: Vec<_> = along
                    .into_iter()
                    .flat_map(|at| {
                        [
                            PathEl::MoveTo(point(at, from)),
                            PathEl::LineTo(point(at, to)),
                        ]
                    })
                    .collect();
                assert_eq!(geometry(path).elements(), expected);
            }
        }
    }

    #[test]
    fn labels_use_scale_formats_and_text_block_alignment() {
        let plot = plot();
        for (axis, positions, align) in [
            (
                plot.x_axis(Side::Bottom),
                [(10.0, 11.0), (60.0, 11.0), (110.0, 11.0)],
                TextAlign::Center,
            ),
            (
                plot.x_axis(Side::Top),
                [(10.0, 255.0), (60.0, 255.0), (110.0, 255.0)],
                TextAlign::Center,
            ),
            (
                plot.y_axis(Side::Left),
                [(1.0, 33.0), (1.0, 133.0), (1.0, 233.0)],
                TextAlign::Right,
            ),
            (
                plot.y_axis(Side::Right),
                [(119.0, 33.0), (119.0, 133.0), (119.0, 233.0)],
                TextAlign::Left,
            ),
        ] {
            let labels: Vec<Object<Text>> =
                axis.ticks(2.0).label_size(20.0).labels();
            // d3.scaleLinear().domain([0, 1]): ticks(2).map(tickFormat(2)).
            for ((label, position), content) in labels
                .iter()
                .zip(positions)
                .zip(["0.0", "0.5", "1.0"])
            {
                assert_eq!(
                    label.state().kind.content.as_ref(),
                    content
                );
                assert_eq!(
                    label.state().transform.position,
                    Point::from(position)
                );
                assert_eq!(label.state().kind.layout.align, align);
                assert_eq!(label.state().kind.layout.size, 20.0);
            }
        }
        let axis = plot
            .x_axis(Side::Bottom)
            .ticks(2.0)
            .format(NumberFormat::percent().precision(0))
            .tick_size(10.0)
            .padding(5.0);
        let labels: Vec<Object<Text>> = axis.labels();
        // d3.scaleLinear().domain([0, 1]): ticks(2).map(tickFormat(2, ".0%")).
        assert_eq!(
            labels
                .iter()
                .map(|l| l.state().kind.content.as_ref())
                .collect::<Vec<_>>(),
            ["0%", "50%", "100%"]
        );
        assert_eq!(
            labels[0].state().transform.position,
            Point::new(10.0, 5.0)
        );
    }

    #[test]
    fn log_keeps_unlabelled_ticks_and_labels_insert_under_the_parent()
    {
        let axis = Axis::new(
            Log::new((1.0, 100.0), (0.0, 200.0)),
            Side::Bottom,
        )
        .ticks(3.0);
        let mut scene = Scene::new();
        let parent = scene.add(Group::new());
        let handles = scene.add_to(parent, axis.labels());
        // d3.scaleLog().domain([1, 100]): ticks(3).map(tickFormat(3)),
        // with empty labels omitted.
        assert_eq!(handles.len(), 3);
        for (handle, expected) in
            handles.into_iter().zip(["1", "10", "100"])
        {
            assert_eq!(
                scene.model().parent(handle),
                Some(parent.into())
            );
            assert_eq!(
                scene
                    .model()
                    .get(handle.id())
                    .unwrap()
                    .content
                    .as_ref(),
                expected
            );
        }
        assert_eq!(geometry(axis.tick_marks()).elements().len(), 38);
        let empty: Vec<Object<Text>> = axis.ticks(0.0).labels();
        assert!(scene.add_to(parent, empty).is_empty());
    }

    #[test]
    fn reversed_ranges_map_points_and_clip_to_normalized_bounds() {
        let plot = Plot::new(
            Linear::new((0.0, 1.0), (110.0, 10.0)),
            Linear::new((0.0, 1.0), (220.0, 20.0)),
        );
        assert_eq!(plot.point(0.25, 0.75), Point::new(85.0, 70.0));
        assert_eq!(
            plot.bounds(),
            Rect::new(10.0, 20.0, 110.0, 220.0)
        );
        let mut scene = Scene::new();
        let group = scene.add(plot.clip());
        assert_eq!(
            scene.model().clip(group).unwrap().rect,
            plot.bounds()
        );
    }

    #[test]
    fn lines_and_areas_use_mapped_points_and_preserve_gaps() {
        let plot = plot();
        let points = [
            Some((0.0, 0.2)),
            Some((0.25, 0.8)),
            None,
            Some((0.75, 0.4)),
            Some((1.0, 1.0)),
        ];
        for curve in [
            Curve::Linear,
            Curve::MonotoneX,
            Curve::Natural,
            Curve::Step,
        ] {
            let mut expected = BezPath::new();
            Lines::new(curve).line(
                points.map(|p| p.map(|(x, y)| plot.point(x, y))),
                &mut expected,
            );
            let line: Object<Path> = plot.line(points, curve);
            assert_eq!(line.state().kind.trim_by, Trim::X);
            assert_eq!(geometry(line), expected);
            Lines::new(curve).area(
                points.map(|p| {
                    p.map(|(x, y)| {
                        AreaPoint::vertical(
                            plot.x().map(x),
                            plot.y().map(y),
                            plot.y().map(-0.5),
                        )
                    })
                }),
                &mut expected,
            );
            assert_eq!(
                geometry(plot.area(points, -0.5, curve)),
                expected
            );
        }
    }

    #[test]
    #[should_panic(
        expected = "an x axis runs along the top or bottom"
    )]
    fn an_x_axis_refuses_a_vertical_side() {
        let _ = plot().x_axis(Side::Left);
    }

    #[test]
    #[should_panic(
        expected = "a y axis runs along the left or right"
    )]
    fn a_y_axis_refuses_a_horizontal_side() {
        let _ = plot().y_axis(Side::Top);
    }
}
