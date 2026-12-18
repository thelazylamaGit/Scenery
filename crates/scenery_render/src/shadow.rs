//! [`Shadow`]: a box's shadow as CSS's `box-shadow` draws it, and the
//! geometry backends draw it from.

use kurbo::{PathEl, Point, Rect, RoundedRectRadii, Vec2};
use peniko::Color;

use crate::RoundedBox;

/// A box's shadow, with CSS's `box-shadow` values: the box's shape moved
/// by `offset`, grown by `spread` and blurred by `blur`, in `color`, drawn
/// outside the box or, `inset`, inside it. Drawn with
/// [`Sink::box_shadow`](crate::Sink::box_shadow).
///
/// Build one from its colour, the one value with no useful default, and
/// set the others as needed; or write it out field by field.
///
/// # Examples
///
/// ```
/// use kurbo::{Rect, Vec2};
/// use peniko::Color;
/// use scenery_render::{RoundedBox, Shadow};
///
/// // A card lifted off the page: 8 units down, softened over 24.
/// let lift = Shadow::new(Color::BLACK.with_alpha(0.3))
///     .offset((0.0, 8.0))
///     .blur(24.0);
/// let card = RoundedBox::new(Rect::new(0.0, 0.0, 200.0, 120.0), 12.0);
/// let cast = lift.cast(card);
/// // A blur radius of 24 is a Gaussian of standard deviation 12.
/// assert_eq!(cast.std_dev, 12.0);
/// assert_eq!(cast.shape.rect(), Rect::new(0.0, 8.0, 200.0, 128.0));
///
/// // A pressed button's inner shadow, grown inwards by 2.
/// let pressed = Shadow {
///     offset: Vec2::new(0.0, 2.0),
///     blur: 6.0,
///     spread: 2.0,
///     color: Color::BLACK,
///     inset: true,
/// };
/// let hole = pressed.cast(card).shape;
/// assert_eq!(hole.rect(), Rect::new(2.0, 4.0, 198.0, 120.0));
/// assert_eq!(hole.radii().top_left, 10.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// How far the shadow is moved from the box, in the box's space. An
    /// outer shadow shows on the side it moves towards; an inset one
    /// shows along the inner edges it moves away from, so an inset shadow
    /// moved down (positive y here) lies along the top edge.
    pub offset: Vec2,
    /// CSS's blur radius: the shadow is blurred by a Gaussian of standard
    /// deviation half of it. Zero (or negative) leaves its edge hard.
    pub blur: f64,
    /// How far the shadow's shape grows past the box on every side (or,
    /// inset, into it); negative shrinks it.
    pub spread: f64,
    /// The colour, opacity included.
    pub color: Color,
    /// Whether it's drawn inside the box, over its background and under
    /// its outline, rather than outside and under it.
    pub inset: bool,
}

impl Default for Shadow {
    fn default() -> Self {
        Self::NONE
    }
}

impl Shadow {
    /// No shadow: transparent, outside the box, with no offset, blur or
    /// spread.
    pub const NONE: Self = Self {
        offset: Vec2::ZERO,
        blur: 0.0,
        spread: 0.0,
        color: Color::TRANSPARENT,
        inset: false,
    };

    /// A hard shadow in `color`, the box's own shape outside it, until
    /// moved, blurred, spread or set inset.
    #[must_use]
    pub const fn new(color: Color) -> Self {
        Self {
            color,
            ..Self::NONE
        }
    }

    /// This shadow moved by `offset`.
    #[must_use]
    pub fn offset(self, offset: impl Into<Vec2>) -> Self {
        Self {
            offset: offset.into(),
            ..self
        }
    }

    /// This shadow blurred by `blur`, CSS's blur radius.
    #[must_use]
    pub const fn blur(self, blur: f64) -> Self {
        Self { blur, ..self }
    }

    /// This shadow with its shape grown by `spread`.
    #[must_use]
    pub const fn spread(self, spread: f64) -> Self {
        Self { spread, ..self }
    }

    /// This shadow drawn inside the box rather than outside it. Inside, it
    /// shows along the edges its offset moves away from: to light or
    /// shade a box's top edge, move it down.
    #[must_use]
    pub const fn inset(self) -> Self {
        Self {
            inset: true,
            ..self
        }
    }

    /// Whether drawing it would show anything: whether its colour isn't
    /// fully transparent.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.color.components[3] > 0.0
    }

    /// The standard deviation of the blur: half the blur radius, or zero
    /// for a hard edge.
    #[must_use]
    pub fn std_dev(&self) -> f64 {
        if self.blur.is_finite() && self.blur > 0.0 {
            self.blur * 0.5
        } else {
            0.0
        }
    }

    /// This shadow cast by `caster`: the geometry every backend draws it
    /// from.
    #[must_use]
    pub fn cast(&self, caster: RoundedBox) -> CastShadow {
        let spread = if self.spread.is_finite() {
            self.spread
        } else {
            0.0
        };
        let moved = caster.rect() + self.offset;
        CastShadow {
            // An inset shadow's hole shrinks by the spread, so its
            // corners tighten as the outer shadow's widen.
            shape: grow(
                moved,
                caster.radii(),
                if self.inset { -spread } else { spread },
            ),
            caster,
            std_dev: self.std_dev(),
            color: self.color,
            inset: self.inset,
        }
    }
}

/// `rect` moved out by `by` on every side (in, if negative), with corners
/// of `radii` growing with it and sharp ones staying sharp, as CSS grows a
/// shadow's corners by its spread. Shrinking past nothing leaves an empty
/// rectangle at the centre.
pub(crate) fn grow(
    rect: Rect,
    radii: RoundedRectRadii,
    by: f64,
) -> RoundedBox {
    let rect = rect.abs();
    let grown = rect.inflate(by, by);
    let shape = if grown.width() < 0.0 || grown.height() < 0.0 {
        Rect::from_center_size(rect.center(), (0.0, 0.0))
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
    RoundedBox::new(
        shape,
        RoundedRectRadii::new(
            corner(radii.top_left),
            corner(radii.top_right),
            corner(radii.bottom_right),
            corner(radii.bottom_left),
        ),
    )
}

/// A [`Shadow`] resolved against the box casting it, from
/// [`Shadow::cast`]: what every backend draws.
///
/// An outer shadow paints `shape` blurred by `std_dev`, except inside
/// `caster`. An inset shadow paints `caster` except where `shape`, the
/// hole, blurred, covers it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastShadow {
    /// The shape blurred: the shadow's for an outer shadow, the hole for
    /// an inset one.
    pub shape: RoundedBox,
    /// The box casting the shadow.
    pub caster: RoundedBox,
    /// The blur's standard deviation; zero for a hard edge.
    pub std_dev: f64,
    /// The colour, opacity included.
    pub color: Color,
    /// Whether it's painted inside the box rather than outside it.
    pub inset: bool,
}

impl CastShadow {
    /// How many standard deviations past its shape a blur visibly reaches:
    /// beyond three, a Gaussian has fallen below one part in a thousand.
    pub const REACH: f64 = 3.0;

    /// The box the shadow paints within: the caster for an inset shadow,
    /// its blurred shape's reach for an outer one.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        if self.inset {
            self.caster.rect()
        } else {
            let reach = Self::REACH * self.std_dev;
            self.shape.rect().inflate(reach, reach)
        }
    }

    /// The area a backend fills or clips to: for an outer shadow, its
    /// [`bounds`](Self::bounds) (and the caster) with the caster cut out;
    /// for an inset one, the caster's box with the hole cut out. A cut-out
    /// is wound the other way, so either fill rule leaves it empty; an
    /// inset shadow's hole can reach past the caster's box, where it's
    /// filled, so it has to be clipped to the caster too.
    #[must_use]
    pub fn cut_out(&self) -> ShadowArea {
        let mut area = ShadowArea::default();
        if self.inset {
            area.push(
                &rounded(plain(self.caster.rect()), None),
                true,
            );
            area.push(&rounded(self.shape, None), false);
        } else {
            area.push(&rounded(plain(self.reach()), None), true);
            area.push(&rounded(self.caster, None), false);
        }
        area
    }

    /// The blurred rounded rectangles to draw, for a backend whose blur
    /// takes one circular radius, as Vello's does: one when the shape's
    /// corners are alike, else one per quarter of the caster, each with
    /// its own corner's radius (exact while the blur is small next to the
    /// box). Quarters round their corners with the
    /// [limited radii](RoundedBox::limited_radii), so a corner the CSS fit
    /// left wider than half the shorter side is drawn that wide.
    ///
    /// An outer shadow's pieces paint the blur within their area. An inset
    /// shadow's pieces are the hole: a backend paints the caster less
    /// them, and their areas, the caster or its quarters, cover it.
    pub fn pieces(&self) -> impl Iterator<Item = ShadowPiece> + '_ {
        let single = self.shape.single_radius();
        let radii = self.shape.limited_radii();
        let quarters: &[Option<Corner>] = match single {
            Some(_) => &[None],
            None => &[
                Some(Corner::TopLeft),
                Some(Corner::TopRight),
                Some(Corner::BottomRight),
                Some(Corner::BottomLeft),
            ],
        };
        quarters.iter().map(move |&quarter| {
            let radius = match quarter {
                None => single.unwrap_or_default(),
                Some(corner) => corner.of(radii),
            };
            ShadowPiece {
                rect: self.shape.rect(),
                radius,
                area: self.area(quarter),
            }
        })
    }

    /// A piece's area: an inset shadow's caster, or for an outer one its
    /// reach with the caster cut out, or a quarter of either about the
    /// caster's centre.
    fn area(&self, quarter: Option<Corner>) -> ShadowArea {
        let mut area = ShadowArea::default();
        let caster = match quarter {
            None => self.caster,
            Some(_) => RoundedBox::new(
                self.caster.rect(),
                self.caster.limited_radii(),
            ),
        };
        if self.inset {
            area.push(&rounded(caster, quarter), true);
            return area;
        }
        let reach = self.reach();
        let outer = match quarter {
            None => reach,
            Some(corner) => {
                corner.quarter(reach, self.caster.rect().center())
            }
        };
        area.push(&rounded(plain(outer), None), true);
        area.push(&rounded(caster, quarter), false);
        area
    }

    /// The outer shadow's bounds grown to hold the caster, so a cut-out
    /// of the caster always lies within them.
    fn reach(&self) -> Rect {
        self.bounds().union(self.caster.rect())
    }
}

/// One blurred rounded rectangle of a shadow, from
/// [`CastShadow::pieces`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPiece {
    /// The rectangle blurred.
    pub rect: Rect,
    /// Its corners' radius.
    pub radius: f64,
    /// Where it's drawn.
    pub area: ShadowArea,
}

/// The most elements a [`ShadowArea`] holds: two rounded rectangles.
const AREA_ELEMENTS: usize = 20;

/// An area of a shadow as path elements: one or two closed contours, a
/// second one wound the other way to cut a hole, filled by either rule.
/// Held inline, so building one allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowArea {
    elements: [PathEl; AREA_ELEMENTS],
    len: usize,
}

impl Default for ShadowArea {
    fn default() -> Self {
        Self {
            elements: [PathEl::ClosePath; AREA_ELEMENTS],
            len: 0,
        }
    }
}

impl ShadowArea {
    /// Its path elements, a kurbo shape as a slice.
    #[must_use]
    pub fn elements(&self) -> &[PathEl] {
        &self.elements[..self.len]
    }

    /// Adds the contour through `turns`, clockwise (y down) or not.
    fn push(&mut self, turns: &Turns, clockwise: bool) {
        let turns = &turns.turns[..turns.len];
        let mut add = |element| {
            self.elements[self.len] = element;
            self.len += 1;
        };
        let at = |i: usize| {
            let turn = turns
                [if clockwise { i } else { turns.len() - 1 - i }];
            if clockwise {
                turn
            } else {
                Turn {
                    from: turn.to,
                    to: turn.from,
                    ..turn
                }
            }
        };
        let mut current = at(turns.len() - 1).to;
        add(PathEl::MoveTo(current));
        for i in 0..turns.len() {
            let turn = at(i);
            if turn.from != current {
                add(PathEl::LineTo(turn.from));
            }
            if turn.to != turn.from {
                // A quarter circle as one cubic, its control points this
                // far along the tangents to the corner.
                const K: f64 = 0.552_284_749_830_793_4;
                add(PathEl::CurveTo(
                    turn.from.lerp(turn.corner, K),
                    turn.to.lerp(turn.corner, K),
                    turn.to,
                ));
            }
            current = turn.to;
        }
        add(PathEl::ClosePath);
    }
}

/// Where a contour turns: along a rounded corner's arc from `from` to
/// `to`, cutting the sharp `corner`, or, with all three equal, sharply.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Turn {
    from: Point,
    to: Point,
    corner: Point,
}

impl Turn {
    fn sharp(at: Point) -> Self {
        Self {
            from: at,
            to: at,
            corner: at,
        }
    }
}

/// `rect` as a box with sharp corners.
fn plain(rect: Rect) -> RoundedBox {
    RoundedBox::sharp(rect)
}

/// A closed contour's turns, clockwise (y down).
struct Turns {
    turns: [Turn; 4],
    len: usize,
}

/// The contour of `shape`, or of its quarter at `quarter` about its
/// centre, whose radii must then be within half the shorter side, so a
/// corner's arc stays within its quarter. Whole, any fitted radii draw:
/// two corners' arcs on one side never overlap.
fn rounded(shape: RoundedBox, quarter: Option<Corner>) -> Turns {
    let rect = shape.rect();
    let radii = shape.radii();
    // A corner's turn: from its arc's end on the edge before it,
    // clockwise, to its end on the edge after.
    let turn = |corner: Corner| {
        let at = corner.point(rect);
        let radius = corner.of(radii);
        let (along_x, along_y) = corner.inwards();
        let on_x = Point::new(at.x + along_x * radius, at.y);
        let on_y = Point::new(at.x, at.y + along_y * radius);
        // Clockwise, the top and bottom edges come before the right and
        // left corners, the sides before the others.
        match corner {
            Corner::TopRight | Corner::BottomLeft => Turn {
                from: on_x,
                to: on_y,
                corner: at,
            },
            Corner::TopLeft | Corner::BottomRight => Turn {
                from: on_y,
                to: on_x,
                corner: at,
            },
        }
    };
    match quarter {
        None => Turns {
            turns: [
                turn(Corner::TopRight),
                turn(Corner::BottomRight),
                turn(Corner::BottomLeft),
                turn(Corner::TopLeft),
            ],
            len: 4,
        },
        Some(corner) => {
            let centre = rect.center();
            let at = corner.point(rect);
            let on_x = Point::new(centre.x, at.y);
            let on_y = Point::new(at.x, centre.y);
            // Clockwise around the quarter: the centre, then whichever
            // edge's midpoint comes first.
            let (first, last) = match corner {
                Corner::TopLeft | Corner::BottomRight => (on_y, on_x),
                Corner::TopRight | Corner::BottomLeft => (on_x, on_y),
            };
            Turns {
                turns: [
                    Turn::sharp(centre),
                    Turn::sharp(first),
                    turn(corner),
                    Turn::sharp(last),
                ],
                len: 4,
            }
        }
    }
}

/// A corner of a rectangle, y down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

impl Corner {
    /// The corner's radius in `radii`.
    fn of(self, radii: RoundedRectRadii) -> f64 {
        match self {
            Self::TopLeft => radii.top_left,
            Self::TopRight => radii.top_right,
            Self::BottomRight => radii.bottom_right,
            Self::BottomLeft => radii.bottom_left,
        }
    }

    /// Where it is on `rect`.
    fn point(self, rect: Rect) -> Point {
        match self {
            Self::TopLeft => Point::new(rect.x0, rect.y0),
            Self::TopRight => Point::new(rect.x1, rect.y0),
            Self::BottomRight => Point::new(rect.x1, rect.y1),
            Self::BottomLeft => Point::new(rect.x0, rect.y1),
        }
    }

    /// The directions from it into the rectangle, along x and along y.
    fn inwards(self) -> (f64, f64) {
        match self {
            Self::TopLeft => (1.0, 1.0),
            Self::TopRight => (-1.0, 1.0),
            Self::BottomRight => (-1.0, -1.0),
            Self::BottomLeft => (1.0, -1.0),
        }
    }

    /// The part of `rect` on its side of `centre`, which `rect` holds.
    fn quarter(self, rect: Rect, centre: Point) -> Rect {
        let (x0, x1) = match self {
            Self::TopLeft | Self::BottomLeft => (rect.x0, centre.x),
            Self::TopRight | Self::BottomRight => (centre.x, rect.x1),
        };
        let (y0, y1) = match self {
            Self::TopLeft | Self::TopRight => (rect.y0, centre.y),
            Self::BottomLeft | Self::BottomRight => {
                (centre.y, rect.y1)
            }
        };
        Rect::new(x0, y0, x1, y1)
    }
}

#[cfg(test)]
mod tests {
    use kurbo::Shape;

    use super::*;

    fn card() -> RoundedBox {
        RoundedBox::new(Rect::new(0.0, 0.0, 100.0, 60.0), 10.0)
    }

    /// Whether `point` is inside `area` by the non-zero rule.
    fn inside(area: &ShadowArea, point: Point) -> bool {
        area.elements().winding(point) != 0
    }

    #[test]
    fn an_outer_shadow_grows_by_its_spread_and_keeps_sharp_corners() {
        let shadow = Shadow::new(Color::BLACK)
            .offset((4.0, 6.0))
            .blur(10.0)
            .spread(3.0);
        let cast = shadow.cast(card());
        assert_eq!(
            cast.shape.rect(),
            Rect::new(1.0, 3.0, 107.0, 69.0)
        );
        assert_eq!(cast.shape.radii().top_left, 13.0);
        assert_eq!(cast.std_dev, 5.0);
        assert_eq!(
            cast.bounds(),
            Rect::new(-14.0, -12.0, 122.0, 84.0)
        );
        let sharp =
            RoundedBox::sharp(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(shadow.cast(sharp).shape.radii().top_left, 0.0);
    }

    #[test]
    fn an_inset_spread_past_half_the_box_closes_the_hole() {
        let shadow = Shadow::new(Color::BLACK).spread(40.0).inset();
        let cast = shadow.cast(card());
        assert_eq!(
            cast.shape.rect(),
            Rect::new(50.0, 30.0, 50.0, 30.0)
        );
        assert_eq!(cast.bounds(), card().rect());
        // No blur, and a negative one, are a hard edge.
        assert_eq!(cast.std_dev, 0.0);
        assert_eq!(
            Shadow {
                blur: -2.0,
                ..shadow
            }
            .std_dev(),
            0.0
        );
    }

    #[test]
    fn an_outer_cut_out_leaves_the_caster_empty() {
        let cast = Shadow::new(Color::BLACK)
            .offset((0.0, 40.0))
            .blur(4.0)
            .cast(card());
        let area = cast.cut_out();
        // Outside the caster but within the shadow's reach, filled; the
        // caster, even where the shadow has moved off it, empty.
        assert!(inside(&area, Point::new(50.0, 90.0)));
        assert!(inside(&area, Point::new(1.0, 1.0))); // past a round corner
        assert!(!inside(&area, Point::new(50.0, 5.0)));
        assert!(!inside(&area, Point::new(50.0, 30.0)));
        assert!(!inside(&area, Point::new(50.0, 150.0)));
    }

    #[test]
    fn an_inset_cut_out_leaves_the_hole_empty() {
        let cast = Shadow::new(Color::BLACK)
            .spread(10.0)
            .inset()
            .cast(card());
        let area = cast.cut_out();
        assert!(inside(&area, Point::new(5.0, 30.0)));
        assert!(!inside(&area, Point::new(50.0, 30.0)));
    }

    #[test]
    fn alike_corners_are_one_piece_and_unlike_ones_four() {
        let shadow = Shadow::new(Color::BLACK).blur(8.0);
        let pieces: Vec<_> = shadow.cast(card()).pieces().collect();
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].radius, 10.0);
        assert_eq!(pieces[0].area, shadow.cast(card()).cut_out());

        let tab =
            RoundedBox::new(card().rect(), (10.0, 20.0, 0.0, 0.0));
        let cast = shadow.cast(tab);
        let pieces: Vec<_> = cast.pieces().collect();
        let radii: Vec<f64> =
            pieces.iter().map(|p| p.radius).collect();
        assert_eq!(radii, [10.0, 20.0, 0.0, 0.0]);
        // Each quarter is outside the caster, on its own side of the
        // centre, and the four together cover the shadow once.
        let probes = [
            Point::new(-5.0, -5.0),
            Point::new(105.0, -5.0),
            Point::new(105.0, 65.0),
            Point::new(-5.0, 65.0),
            Point::new(40.0, -5.0),
            Point::new(20.0, 25.0),
        ];
        for probe in probes {
            let covering = pieces
                .iter()
                .filter(|piece| inside(&piece.area, probe))
                .count();
            let expected = usize::from(!tab.contains(probe));
            assert_eq!(covering, expected, "{probe:?}");
        }
    }

    #[test]
    fn a_whole_cut_out_follows_corners_wider_than_half_the_box() {
        // The CSS fit gives this card top corners of 50, past half its
        // height (30), meeting in the middle of the top.
        let tab =
            RoundedBox::new(card().rect(), (1e3, 1e3, 0.0, 0.0));
        assert_eq!(tab.radii().top_left, 50.0);
        let cast = Shadow::new(Color::BLACK).spread(4.0).cast(tab);
        let area = cast.cut_out();
        // Past the top left arc, where a radius of 30 would still be in
        // the box: outside the tab, so shadowed.
        assert!(inside(&area, Point::new(2.0, 20.0)));
        assert!(!inside(&area, Point::new(50.0, 40.0)));
        // Quarters use the limited radii: half the grown shape's height.
        let pieces: Vec<_> = cast.pieces().collect();
        assert_eq!(pieces[0].radius, 34.0);
    }

    #[test]
    fn inset_quarters_cover_the_caster() {
        let tab =
            RoundedBox::new(card().rect(), (10.0, 20.0, 0.0, 5.0));
        let cast = Shadow::new(Color::BLACK)
            .offset((0.0, 2.0))
            .blur(8.0)
            .inset()
            .cast(tab);
        let pieces: Vec<_> = cast.pieces().collect();
        assert_eq!(pieces.len(), 4);
        for probe in [
            Point::new(5.0, 5.0),
            Point::new(1.0, 1.0),
            Point::new(95.0, 55.0),
            Point::new(45.0, 25.0),
            Point::new(1.0, 59.0),
        ] {
            let covering = pieces
                .iter()
                .filter(|piece| inside(&piece.area, probe))
                .count();
            assert_eq!(
                covering,
                usize::from(tab.contains(probe)),
                "{probe:?}"
            );
        }
    }
}
