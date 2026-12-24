//! [`RoundedBox`]: a rectangle with a radius per corner, fitted as CSS
//! fits `border-radius`.

use std::f64::consts::{FRAC_PI_2, PI};

use kurbo::{
    Affine, PathEl, Point, Rect, RoundedRect, RoundedRectRadii,
    Shape, Vec2,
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

    /// This box with every edge moved out by `by` (in, if negative), its
    /// corners growing with it and sharp ones staying sharp, as CSS grows
    /// a shadow's corners by its spread. Shrunk past nothing, it is empty
    /// at its centre.
    ///
    /// ```
    /// use kurbo::Rect;
    /// use scenery_render::RoundedBox;
    ///
    /// let button = RoundedBox::new(Rect::new(0.0, 0.0, 60.0, 20.0), 4.0);
    /// // A focus ring 2 units outside it.
    /// let ring = button.grown(2.0);
    /// assert_eq!(ring.rect(), Rect::new(-2.0, -2.0, 62.0, 22.0));
    /// assert_eq!(ring.single_radius(), Some(6.0));
    /// ```
    #[must_use]
    pub fn grown(&self, by: f64) -> Self {
        let grown = self.rect.inflate(by, by);
        let rect = if grown.width() < 0.0 || grown.height() < 0.0 {
            Rect::from_center_size(self.rect.center(), (0.0, 0.0))
        } else {
            grown
        };
        let corner = |radius: f64| {
            if radius > 0.0 {
                (radius + by).max(0.0)
            } else {
                0.0
            }
        };
        Self::new(
            rect,
            RoundedRectRadii::new(
                corner(self.radii.top_left),
                corner(self.radii.top_right),
                corner(self.radii.bottom_right),
                corner(self.radii.bottom_left),
            ),
        )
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

    /// Whether every edge, drawn through `transform` into the target's
    /// pixels, is sharp and between two of them, so that it covers no
    /// pixel in part.
    #[must_use]
    pub fn fits_pixels(&self, transform: Affine) -> bool {
        // So little of a pixel that no 8-bit colour shows it.
        const NEAR: f64 = 1.0 / 1024.0;
        let [a, b, c, d, ..] = transform.as_coeffs();
        let upright = b == 0.0 && c == 0.0 || a == 0.0 && d == 0.0;
        let whole = |v: f64| (v - v.round()).abs() <= NEAR;
        self.is_sharp() && upright && {
            let Rect { x0, y0, x1, y1 } =
                transform.transform_rect_bbox(self.rect);
            [x0, y0, x1, y1].into_iter().all(whole)
        }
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
#[derive(Clone, Debug)]
pub struct RoundedBoxPath {
    arcs: [CornerArc; 4],
    corner: usize,
    segment: u32,
    state: PathState,
}

/// One corner's arc, a quarter circle from its corner's [`DIRECTIONS`]
/// entry to the next.
#[derive(Clone, Copy, Debug)]
struct CornerArc {
    centre: Point,
    radius: f64,
    /// Cubic segments, as kurbo's `Arc` divides a quarter: none for a
    /// sharp corner, one for any radius under about 367 tolerances.
    segments: u32,
}

/// Where each corner's arc starts from its centre, clockwise (y down)
/// from the top left: angles pi, 3pi/2, 0 and pi/2.
const DIRECTIONS: [Vec2; 4] = [
    Vec2::new(-1.0, 0.0),
    Vec2::new(0.0, -1.0),
    Vec2::new(1.0, 0.0),
    Vec2::new(0.0, 1.0),
];

impl CornerArc {
    fn start(&self, corner: usize) -> Point {
        self.centre + DIRECTIONS[corner] * self.radius
    }

    /// Segment `index` of corner `corner`'s arc. One segment, the usual
    /// case, needs no trigonometry: its ends point along the axes.
    fn segment(&self, corner: usize, index: u32) -> PathEl {
        let (from, to, arm) = if self.segments == 1 {
            // 4/3 tan(pi/8): a quarter circle's cubic handle length.
            const ARM: f64 = 0.552_284_749_830_793_6;
            (DIRECTIONS[corner], DIRECTIONS[(corner + 1) % 4], ARM)
        } else {
            let step = FRAC_PI_2 / f64::from(self.segments);
            let angle = PI + FRAC_PI_2 * corner as f64;
            let unit = |at: f64| {
                let (sin, cos) = at.sin_cos();
                Vec2::new(cos, sin)
            };
            (
                unit(angle + step * f64::from(index)),
                unit(angle + step * f64::from(index + 1)),
                4.0 / 3.0 * (step / 4.0).tan(),
            )
        };
        // The tangent along increasing angle, scaled to the handle.
        let handle = |unit: Vec2| Vec2::new(-unit.y, unit.x) * arm;
        let p0 = self.centre + from * self.radius;
        let p3 = self.centre + to * self.radius;
        PathEl::CurveTo(
            p0 + handle(from) * self.radius,
            p3 - handle(to) * self.radius,
            p3,
        )
    }
}

#[derive(Clone, Copy, Debug)]
enum PathState {
    Start,
    Arcs,
    Done,
}

impl Iterator for RoundedBoxPath {
    type Item = PathEl;

    fn next(&mut self) -> Option<PathEl> {
        match self.state {
            PathState::Start => {
                self.state = PathState::Arcs;
                Some(PathEl::MoveTo(self.arcs[0].start(0)))
            }
            PathState::Arcs => {
                let arc = &self.arcs[self.corner];
                if self.segment < arc.segments {
                    let element =
                        arc.segment(self.corner, self.segment);
                    self.segment += 1;
                    return Some(element);
                }
                self.segment = 0;
                if self.corner < 3 {
                    self.corner += 1;
                    Some(PathEl::LineTo(
                        self.arcs[self.corner].start(self.corner),
                    ))
                } else {
                    self.state = PathState::Done;
                    Some(PathEl::ClosePath)
                }
            }
            PathState::Done => None,
        }
    }
}

impl Shape for RoundedBox {
    type PathElementsIter<'iter> = RoundedBoxPath;

    fn path_elements(&self, tolerance: f64) -> RoundedBoxPath {
        let arc = |(at, inwards, radius): (Point, Vec2, f64)| {
            // kurbo's `Arc::append_iter` division, so paths match its
            // `RoundedRect`'s: n = ceil(max(e, 4) / 4) with
            // e = (1.1163 r / tolerance)^(1/6), which is 1 while the
            // sixth power is at most 4^6.
            let scaled = 1.1163 * radius / tolerance;
            let segments = if radius <= 0.0 {
                0
            } else if scaled <= 4096.0 {
                1
            } else {
                (scaled.powf(1.0 / 6.0) / 4.0).ceil() as u32
            };
            CornerArc {
                centre: at + inwards * radius,
                radius,
                segments,
            }
        };
        RoundedBoxPath {
            arcs: self.corners().map(arc),
            corner: 0,
            segment: 0,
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
    fn a_box_fits_pixels_only_sharp_upright_and_on_them() {
        let at = |x: f64| Affine::translate((x, 3.0));
        let sharp =
            RoundedBox::sharp(Rect::new(0.0, 0.0, 100.0, 30.0));
        assert!(sharp.fits_pixels(at(2.0)));
        assert!(sharp.fits_pixels(at(2.0) * Affine::scale(1.5)));
        assert!(!sharp.fits_pixels(at(2.5)));
        assert!(!sharp.fits_pixels(Affine::scale(1.01)));
        assert!(!sharp.fits_pixels(Affine::rotate(0.1)));
        assert!(!tab().fits_pixels(at(2.0)));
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
    fn the_path_divides_arcs_as_kurbo_does() {
        // One to three segments a corner at each tolerance. kurbo also
        // draws a sharp corner as a curve of no length, which ours skips.
        let rect = Rect::new(-4e4, -3e4, 4e4, 3e4);
        for tolerance in [0.1, 0.01, 1.0] {
            for radii in
                [(3.0, 30.0, 0.5, 300.0), (500.0, 4e3, 2e4, 1.0)]
            {
                let shape = RoundedBox::new(rect, radii);
                let ours: Vec<_> =
                    shape.path_elements(tolerance).collect();
                let theirs: Vec<_> = shape
                    .as_rounded_rect()
                    .unwrap()
                    .path_elements(tolerance)
                    .collect();
                assert_eq!(ours.len(), theirs.len(), "{radii:?}");
                let points = |element: &PathEl| match *element {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => vec![p],
                    PathEl::QuadTo(a, b) => vec![a, b],
                    PathEl::CurveTo(a, b, c) => vec![a, b, c],
                    PathEl::ClosePath => vec![],
                };
                for (a, b) in ours.iter().zip(&theirs) {
                    for (p, q) in points(a).into_iter().zip(points(b))
                    {
                        assert!(
                            p.distance(q) < 1e-6,
                            "{a:?} vs {b:?}"
                        );
                    }
                }
            }
        }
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
