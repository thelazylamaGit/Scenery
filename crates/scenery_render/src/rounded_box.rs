//! [`RoundedBox`]: a rectangle with a radius per corner, fitted as CSS
//! fits `border-radius`.

use std::f64::consts::{FRAC_PI_2, PI};

use kurbo::{
    Arc, ArcAppendIter, PathEl, Point, Rect, RoundedRect,
    RoundedRectRadii, Shape, Vec2,
};

/// A rectangle with circular corners, each of its own radius, as CSS's
/// `border-radius` draws a box.
///
/// Radii are fitted as CSS fits them: where two corners on one side would
/// overlap, all four shrink by the one factor that makes them meet, so a
/// tab rounded only on top keeps round corners as tall as the tab. kurbo's
/// `RoundedRect` instead limits each radius to half the shorter side,
/// which is why boxes have a type of their own. Every backend draws it as
/// a box: the Vello ones by its path, the wgpu one analytically.
///
/// ```
/// use kurbo::Rect;
/// use scenery_render::RoundedBox;
///
/// // A 100 by 30 tab, fully rounded on top.
/// let tab = RoundedBox::new(
///     Rect::new(0.0, 0.0, 100.0, 30.0),
///     (1e4, 1e4, 0.0, 0.0),
/// );
/// assert_eq!(tab.radii().top_left, 30.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundedBox {
    rect: Rect,
    radii: RoundedRectRadii,
}

impl RoundedBox {
    /// `rect` with corners of `radii` (one radius for all four, or four in
    /// CSS's order: top left, top right, bottom right, bottom left; y
    /// down), fitted to it as CSS fits them. Negative radii count as zero.
    #[must_use]
    pub fn new(
        rect: impl Into<Rect>,
        radii: impl Into<RoundedRectRadii>,
    ) -> Self {
        let rect = rect.into().abs();
        let radii = radii.into();
        let clean = |radius: f64| radius.max(0.0);
        let mut radii = RoundedRectRadii::new(
            clean(radii.top_left),
            clean(radii.top_right),
            clean(radii.bottom_right),
            clean(radii.bottom_left),
        );
        // CSS Backgrounds 3, "Overlapping Curves": one factor for all four,
        // the least of each side's length over its two radii.
        let fit = |side: f64, a: f64, b: f64| {
            if a + b > side { side / (a + b) } else { 1.0 }
        };
        let (width, height) = (rect.width(), rect.height());
        let factor = fit(width, radii.top_left, radii.top_right)
            .min(fit(width, radii.bottom_left, radii.bottom_right))
            .min(fit(height, radii.top_left, radii.bottom_left))
            .min(fit(height, radii.top_right, radii.bottom_right));
        if factor < 1.0 {
            radii.top_left *= factor;
            radii.top_right *= factor;
            radii.bottom_right *= factor;
            radii.bottom_left *= factor;
        }
        Self { rect, radii }
    }

    /// `rect` with sharp corners.
    #[must_use]
    pub fn sharp(rect: impl Into<Rect>) -> Self {
        Self {
            rect: rect.into().abs(),
            radii: RoundedRectRadii::from_single_radius(0.0),
        }
    }

    /// The rectangle.
    #[must_use]
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The corners' radii, fitted.
    #[must_use]
    pub fn radii(&self) -> RoundedRectRadii {
        self.radii
    }

    /// The rectangle's width.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.rect.width()
    }

    /// The rectangle's height.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.rect.height()
    }

    /// The rectangle's centre.
    #[must_use]
    pub fn center(&self) -> Point {
        self.rect.center()
    }

    /// The radius of every corner, if they're all alike.
    #[must_use]
    pub fn single_radius(&self) -> Option<f64> {
        self.radii.as_single_radius()
    }

    /// Whether every corner is sharp.
    #[must_use]
    pub fn is_sharp(&self) -> bool {
        self.single_radius() == Some(0.0)
    }

    /// The radii limited to half the shorter side, as kurbo limits them:
    /// what a blur that rounds each quarter of a box on its own can draw.
    /// The same as [`radii`](Self::radii) unless the fit left a corner
    /// wider than that, which only happens where a neighbouring corner is
    /// smaller.
    #[must_use]
    pub fn limited_radii(&self) -> RoundedRectRadii {
        let half = 0.5 * self.rect.width().min(self.rect.height());
        let limit = |radius: f64| radius.min(half);
        RoundedRectRadii::new(
            limit(self.radii.top_left),
            limit(self.radii.top_right),
            limit(self.radii.bottom_right),
            limit(self.radii.bottom_left),
        )
    }

    /// The corners: where each is, the directions into the box from it,
    /// and its radius, in path order (clockwise, y down, from the top
    /// left).
    fn corners(&self) -> [(Point, Vec2, f64); 4] {
        let Rect { x0, y0, x1, y1 } = self.rect;
        let r = self.radii;
        [
            (Point::new(x0, y0), Vec2::new(1.0, 1.0), r.top_left),
            (Point::new(x1, y0), Vec2::new(-1.0, 1.0), r.top_right),
            (
                Point::new(x1, y1),
                Vec2::new(-1.0, -1.0),
                r.bottom_right,
            ),
            (Point::new(x0, y1), Vec2::new(1.0, -1.0), r.bottom_left),
        ]
    }
}

impl From<Rect> for RoundedBox {
    fn from(rect: Rect) -> Self {
        Self::sharp(rect)
    }
}

/// kurbo's radii are already within half the shorter side, so they fit
/// unchanged.
impl From<RoundedRect> for RoundedBox {
    fn from(rect: RoundedRect) -> Self {
        Self::new(rect.rect(), rect.radii())
    }
}

/// The path of a [`RoundedBox`]: each corner's arc and the edges between,
/// clockwise (y down) from the top left corner's arc. Allocates nothing.
#[allow(
    missing_debug_implementations,
    reason = "kurbo's arc iterator has no Debug"
)]
pub struct RoundedBoxPath {
    start: Point,
    /// Where each edge after a corner ends: the next corner's arc start.
    edges: [Point; 3],
    arcs: [Option<ArcAppendIter>; 4],
    corner: usize,
    state: PathState,
}

#[derive(Clone, Copy)]
enum PathState {
    Start,
    Arc,
    Edge,
    Done,
}

impl Iterator for RoundedBoxPath {
    type Item = PathEl;

    fn next(&mut self) -> Option<PathEl> {
        loop {
            match self.state {
                PathState::Start => {
                    self.state = PathState::Arc;
                    return Some(PathEl::MoveTo(self.start));
                }
                PathState::Arc => {
                    if let Some(element) = self.arcs[self.corner]
                        .as_mut()
                        .and_then(Iterator::next)
                    {
                        return Some(element);
                    }
                    self.state = PathState::Edge;
                }
                PathState::Edge => {
                    if self.corner < 3 {
                        let end = self.edges[self.corner];
                        self.corner += 1;
                        self.state = PathState::Arc;
                        return Some(PathEl::LineTo(end));
                    }
                    self.state = PathState::Done;
                    return Some(PathEl::ClosePath);
                }
                PathState::Done => return None,
            }
        }
    }
}

impl Shape for RoundedBox {
    type PathElementsIter<'iter> = RoundedBoxPath;

    fn path_elements(&self, tolerance: f64) -> RoundedBoxPath {
        let corners = self.corners();
        // Each arc starts on the edge before its corner (clockwise) and
        // ends on the edge after; the top left's starts on the left edge.
        let start_of = |(at, inwards, radius): (Point, Vec2, f64),
                        i| {
            // Clockwise, corners 0 and 2 start on a vertical edge.
            if i % 2 == 0 {
                Point::new(at.x, at.y + inwards.y * radius)
            } else {
                Point::new(at.x + inwards.x * radius, at.y)
            }
        };
        let arc = |(at, inwards, radius): (Point, Vec2, f64),
                   i: usize| {
            (radius > 0.0).then(|| {
                Arc {
                    center: at + inwards * radius,
                    radii: Vec2::new(radius, radius),
                    // Top left starts pointing left (pi), each next
                    // corner a quarter turn on.
                    start_angle: PI + FRAC_PI_2 * i as f64,
                    sweep_angle: FRAC_PI_2,
                    x_rotation: 0.0,
                }
                .append_iter(tolerance)
            })
        };
        RoundedBoxPath {
            start: start_of(corners[0], 0),
            edges: [1, 2, 3].map(|i| start_of(corners[i], i)),
            arcs: [0, 1, 2, 3].map(|i| arc(corners[i], i)),
            corner: 0,
            state: PathState::Start,
        }
    }

    fn area(&self) -> f64 {
        let r = self.radii;
        let corners =
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left];
        self.rect.area()
            - corners
                .iter()
                .map(|r| (1.0 - PI / 4.0) * r * r)
                .sum::<f64>()
    }

    fn perimeter(&self, _accuracy: f64) -> f64 {
        let r = self.radii;
        let corners =
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left];
        2.0 * (self.rect.width() + self.rect.height())
            - corners
                .iter()
                .map(|r| (2.0 - FRAC_PI_2) * r)
                .sum::<f64>()
    }

    fn winding(&self, point: Point) -> i32 {
        let Rect { x0, y0, x1, y1 } = self.rect;
        if point.x < x0
            || point.x > x1
            || point.y < y0
            || point.y > y1
        {
            return 0;
        }
        // Outside if past any corner's arc within that corner's square.
        let outside = self.corners().into_iter().any(
            |(at, inwards, radius)| {
                let centre = at + inwards * radius;
                let from = point - centre;
                radius > 0.0
                    && from.x * inwards.x < 0.0
                    && from.y * inwards.y < 0.0
                    && from.hypot2() > radius * radius
            },
        );
        i32::from(!outside)
    }

    fn bounding_box(&self) -> Rect {
        self.rect
    }

    fn as_rect(&self) -> Option<Rect> {
        self.is_sharp().then_some(self.rect)
    }

    fn as_rounded_rect(&self) -> Option<RoundedRect> {
        // Only when kurbo's limit leaves the radii as they are.
        (self.limited_radii() == self.radii)
            .then(|| RoundedRect::from_rect(self.rect, self.radii))
    }
}

#[cfg(test)]
mod tests {
    use kurbo::BezPath;

    use super::*;

    fn tab() -> RoundedBox {
        RoundedBox::new(
            Rect::new(0.0, 0.0, 100.0, 30.0),
            (1e4, 1e4, 0.0, 0.0),
        )
    }

    #[test]
    fn radii_fit_as_css_fits_them() {
        // The top's corners would overlap down the sides: both scale to the
        // tab's height.
        assert_eq!(
            tab().radii(),
            RoundedRectRadii::new(30.0, 30.0, 0.0, 0.0)
        );
        // A pill: the short sides decide.
        let pill =
            RoundedBox::new(Rect::new(0.0, 0.0, 100.0, 30.0), 1e4);
        assert_eq!(pill.single_radius(), Some(15.0));
        // Corners that fit are kept, even past half the shorter side.
        let uneven = RoundedBox::new(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            (90.0, 10.0, 0.0, 0.0),
        );
        assert_eq!(uneven.radii().top_left, 90.0);
        assert_eq!(uneven.limited_radii().top_left, 50.0);
        // Negative radii are zero, and flipped rectangles are made positive.
        let flipped =
            RoundedBox::new(Rect::new(10.0, 10.0, 0.0, 0.0), -3.0);
        assert!(flipped.is_sharp());
        assert_eq!(flipped.rect(), Rect::new(0.0, 0.0, 10.0, 10.0));
    }

    #[test]
    fn kurbos_rounded_rects_convert_unchanged() {
        let kurbo = Rect::new(0.0, 0.0, 40.0, 20.0)
            .to_rounded_rect((4.0, 8.0, 0.0, 10.0));
        let boxed = RoundedBox::from(kurbo);
        assert_eq!(boxed.radii(), kurbo.radii());
        assert_eq!(boxed.as_rounded_rect(), Some(kurbo));
        assert_eq!(tab().as_rounded_rect(), None);
    }

    #[test]
    fn the_path_matches_kurbos_where_kurbo_can_draw_it() {
        let shape = RoundedBox::new(
            Rect::new(0.0, 0.0, 40.0, 20.0),
            (4.0, 8.0, 0.0, 10.0),
        );
        let ours = BezPath::from_iter(shape.path_elements(0.1));
        let area = ours.area();
        let theirs =
            shape.as_rounded_rect().unwrap().to_path(0.1).area();
        assert!((area - theirs).abs() < 1e-6, "{area} vs {theirs}");
        assert!((area - shape.area()).abs() < 0.05, "{area}");
        // Clockwise (y down) is a positive area, as kurbo's rectangles.
        assert!(area > 0.0);
    }

    #[test]
    fn the_path_closes_around_a_fitted_tab() {
        let path = BezPath::from_iter(tab().path_elements(0.1));
        let (area, exact) = (path.area(), tab().area());
        // Arcs are curves within the tolerance of a circle.
        assert!(
            (area / exact - 1.0).abs() < 2e-4,
            "{area} vs {exact}"
        );
        assert_eq!(path.elements().last(), Some(&PathEl::ClosePath));
        // A sharp box is four edges.
        let sharp = RoundedBox::sharp(Rect::new(0.0, 0.0, 4.0, 2.0));
        assert_eq!(sharp.path_elements(0.1).count(), 5);
    }

    #[test]
    fn winding_follows_each_corner() {
        let shape = tab();
        assert_eq!(shape.winding(Point::new(50.0, 15.0)), 1);
        // Past the top left arc, low down (the arc spans the height).
        assert_eq!(shape.winding(Point::new(2.0, 10.0)), 0);
        // The bottom corners are sharp.
        assert_eq!(shape.winding(Point::new(0.5, 29.5)), 1);
        assert_eq!(shape.winding(Point::new(101.0, 15.0)), 0);
        assert!(shape.contains(Point::new(99.5, 29.5)));
    }
}
