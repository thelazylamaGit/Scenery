//! [`Mask`] and [`Feather`]: a soft-edged window that fades what's drawn
//! within it.

use kurbo::{Affine, Rect, RoundedRectRadii};

use crate::RoundedBox;

/// The width an edge softens over, per axis: the full width of the soft
/// band, centred on the edge, as After Effects measures a mask's feather.
/// `x` softens the left and right edges, `y` the top and bottom; zero keeps
/// that axis's edges hard. Negative widths count as zero.
///
/// # Examples
///
/// ```
/// use scenery_render::Feather;
///
/// assert_eq!(Feather::new(24.0), Feather::xy(24.0, 24.0));
/// assert_eq!(Feather::from(24.0), Feather::new(24.0));
/// // Soft left and right edges, hard top and bottom.
/// let sides = Feather::xy(48.0, 0.0);
/// assert!(!sides.is_hard());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feather {
    /// The width the left and right edges soften over.
    pub x: f64,
    /// The width the top and bottom edges soften over.
    pub y: f64,
}

impl Feather {
    /// No softening: hard edges.
    pub const NONE: Self = Self::xy(0.0, 0.0);

    /// Every edge softened over `width`.
    #[must_use]
    pub const fn new(width: f64) -> Self {
        Self::xy(width, width)
    }

    /// The left and right edges softened over `x`, the top and bottom over
    /// `y`.
    #[must_use]
    pub const fn xy(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Whether every edge is hard.
    #[must_use]
    pub fn is_hard(self) -> bool {
        !(self.x > 0.0 || self.y > 0.0)
    }

    /// Each axis's width, negative and non-finite ones taken as zero.
    fn widths(self) -> (f64, f64) {
        let width =
            |w: f64| if w.is_finite() { w.max(0.0) } else { 0.0 };
        (width(self.x), width(self.y))
    }
}

impl From<f64> for Feather {
    fn from(width: f64) -> Self {
        Self::new(width)
    }
}

/// Fades what's drawn by a rectangle with soft edges: fully shown inside
/// it, hidden outside, and fading across a [`Feather`] centred on its edge.
/// Pushed around content with [`Sink::push_mask`](crate::Sink::push_mask),
/// in the space of the transform it's pushed with.
///
/// The content is faded as one group, after it's drawn, so overlapping
/// items don't show through each other. Masks nest with each other and
/// with clips, each fading what the others leave.
///
/// # Examples
///
/// ```
/// use kurbo::Rect;
/// use scenery_render::{Feather, Mask};
///
/// // A window whose left and right edges fade over 48 units.
/// let window = Mask::rect(Rect::new(0.0, 0.0, 400.0, 100.0))
///     .feather(Feather::xy(48.0, 0.0));
/// // Nothing shows more than half the feather past the edge.
/// assert_eq!(window.bounds(), Rect::new(-24.0, 0.0, 424.0, 100.0));
///
/// // A vignette: a rounded window inverted to darken only the frame's edges.
/// let vignette = Mask::rounded_rect(Rect::new(0.0, 0.0, 400.0, 300.0), 40.0)
///     .feather(80.0)
///     .inverted();
/// assert!(vignette.inverted);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    /// The rectangle shown, before [`expansion`](Self::expansion).
    pub rect: Rect,
    /// Its corners' radii (y down), fitted to it as CSS fits them (see
    /// [`RoundedBox`]).
    pub radii: RoundedRectRadii,
    /// How far its edges soften.
    pub feather: Feather,
    /// How far its edges move out (in, if negative) from `rect`, corners
    /// rounding or sharpening with them.
    pub expansion: f64,
    /// How much of the content shows inside it, 0 to 1.
    pub opacity: f64,
    /// Whether it shows the content outside it and hides what's inside.
    pub inverted: bool,
}

impl Mask {
    /// Shows only what's within `rect`, with hard edges.
    #[must_use]
    pub fn rect(rect: impl Into<Rect>) -> Self {
        Self::rounded_rect(rect, 0.0)
    }

    /// Shows only what's within `rect` with corners of `radii` (one radius,
    /// or four in CSS's order), with hard edges.
    #[must_use]
    pub fn rounded_rect(
        rect: impl Into<Rect>,
        radii: impl Into<RoundedRectRadii>,
    ) -> Self {
        Self {
            rect: rect.into(),
            radii: radii.into(),
            feather: Feather::NONE,
            expansion: 0.0,
            opacity: 1.0,
            inverted: false,
        }
    }

    /// This mask with its edges softened over `feather`.
    #[must_use]
    pub fn feather(self, feather: impl Into<Feather>) -> Self {
        Self {
            feather: feather.into(),
            ..self
        }
    }

    /// This mask with its edges moved out by `expansion` (in, if
    /// negative).
    #[must_use]
    pub fn expansion(self, expansion: f64) -> Self {
        Self { expansion, ..self }
    }

    /// This mask showing its content at `opacity`.
    #[must_use]
    pub fn opacity(self, opacity: f64) -> Self {
        Self { opacity, ..self }
    }

    /// This mask the other way round: showing what's outside it and
    /// hiding what's inside.
    #[must_use]
    pub fn inverted(self) -> Self {
        Self {
            inverted: true,
            ..self
        }
    }

    /// Where the mask's edge is: `rect` moved out by the expansion. Hard
    /// edges cut here, and soft ones are half shown here.
    #[must_use]
    pub fn edge(&self) -> RoundedBox {
        RoundedBox::new(self.rect, self.radii).grown(self.expansion)
    }

    /// The box the mask's edge softens within: its [`edge`](Self::edge)
    /// grown by half the feather on each axis. A mask hides everything
    /// outside it, and an inverted mask shows everything outside it.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let (x, y) = self.feather.widths();
        self.edge().rect().inflate(x * 0.5, y * 0.5)
    }

    /// The box a backend's layer applying the mask, drawn through
    /// `transform`, should cover: its [`bounds`](Self::bounds), and two
    /// pixels more unless it's inverted. A layer's own edge is
    /// antialiased: past the bounds, where the content's layer has already
    /// cut it, that edge can't let a faint line of content through at a
    /// soft edge. An inverted mask's content isn't cut, so its layer stops
    /// at the bounds, where it hides nothing on a soft edge and cuts a
    /// hard one exactly.
    #[must_use]
    pub fn layer_bounds(&self, transform: Affine) -> Rect {
        if self.inverted {
            return self.bounds();
        }
        let [a, b, c, d, ..] = transform.as_coeffs();
        let pixels_per_unit = a.hypot(b).min(c.hypot(d));
        let pixel = if pixels_per_unit > 0.0 {
            1.0 / pixels_per_unit
        } else {
            0.0
        };
        self.bounds().inflate(2.0 * pixel, 2.0 * pixel)
    }

    /// Whether a plain clip to its [`edge`](Self::edge) stands for the
    /// mask: hard edges, sharp corners, fully opaque and not inverted.
    ///
    /// A clip cuts each item on its own, so along a round corner, where
    /// pixels are partly covered, the items below would show through.
    #[must_use]
    pub fn is_clip(&self) -> bool {
        self.feather.is_hard()
            && self.edge().is_sharp()
            && self.opacity >= 1.0
            && !self.inverted
    }

    /// The blurred rounded rectangle that softens the mask's edges, for a
    /// backend to draw as Vello's `draw_blurred_rounded_rect` does; `None`
    /// if every edge is hard. Within [`bounds`](Self::bounds) it's the
    /// mask's coverage; past them it's zero on soft edges and one on hard
    /// ones, which the bounds cut.
    ///
    /// The feather's width is five standard deviations of the blur: the
    /// blur reaches about two and a half either side of the edge.
    #[must_use]
    pub fn soft_edge(&self) -> Option<SoftEdge> {
        let (x, y) = self.feather.widths();
        let widest = x.max(y);
        if widest <= 0.0 {
            return None;
        }
        let std_dev = widest / 5.0;
        // An axis feathered less than the widest is blurred in a space
        // stretched along it, so one blur softens both by their own width.
        // A hard axis isn't stretched; its edges are pushed past the
        // bounds, which cut it.
        let stretch = |width: f64| {
            if width > 0.0 { widest / width } else { 1.0 }
        };
        let (sx, sy) = (stretch(x), stretch(y));
        let edge = self.edge();
        let past = 3.0 * std_dev;
        let (grow_x, grow_y) = (
            if x > 0.0 { 0.0 } else { past },
            if y > 0.0 { 0.0 } else { past },
        );
        let shape = edge.rect().inflate(grow_x, grow_y);
        let to_blur = Affine::scale_non_uniform(sx, sy);
        let radii = edge.limited_radii();
        let scale = sx.min(sy);
        Some(SoftEdge {
            transform: to_blur.inverse(),
            rect: to_blur.transform_rect_bbox(shape),
            radii: RoundedRectRadii::new(
                radii.top_left * scale,
                radii.top_right * scale,
                radii.bottom_right * scale,
                radii.bottom_left * scale,
            ),
            std_dev,
        })
    }
}

/// A blurred rounded rectangle softening a [`Mask`]'s edges, from
/// [`Mask::soft_edge`]. It's drawn in a space of its own, scaled from the
/// mask's so that one blur softens each axis by that axis's feather.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftEdge {
    /// From the blur's space to the mask's: a scale along the axes.
    pub transform: Affine,
    /// The rectangle blurred, in the blur's space.
    pub rect: Rect,
    /// Its corners' radii, in the blur's space, each within half its
    /// shorter side (the edge's [limited radii](RoundedBox::limited_radii)).
    pub radii: RoundedRectRadii,
    /// The blur's standard deviation, in the blur's space.
    pub std_dev: f64,
}

impl SoftEdge {
    /// The box in the blur's space covering `rect`, a box in the mask's
    /// space, such as the layer it softens: where to draw the blur.
    #[must_use]
    pub fn covering(&self, rect: Rect) -> Rect {
        self.transform.inverse().transform_rect_bbox(rect)
    }

    /// The blurred rounded rectangles to draw over `covering`, a box in the
    /// blur's space ([`covering`](Self::covering)), for a backend whose
    /// blur takes one radius, as Vello's does: one when the corners are
    /// alike, else one per quarter of `covering` about the rectangle's
    /// centre, each with its own corner's radius.
    pub fn pieces(
        &self,
        covering: Rect,
    ) -> impl Iterator<Item = SoftPiece> {
        let r = self.radii;
        let centre = self.rect.center();
        let (cx, cy) = (
            centre.x.clamp(covering.x0, covering.x1),
            centre.y.clamp(covering.y0, covering.y1),
        );
        let Rect { x0, y0, x1, y1 } = covering;
        let pieces = match r.as_single_radius() {
            Some(radius) => [
                Some(SoftPiece {
                    area: covering,
                    radius,
                }),
                None,
                None,
                None,
            ],
            None => [
                (Rect::new(x0, y0, cx, cy), r.top_left),
                (Rect::new(cx, y0, x1, cy), r.top_right),
                (Rect::new(cx, cy, x1, y1), r.bottom_right),
                (Rect::new(x0, cy, cx, y1), r.bottom_left),
            ]
            .map(|(area, radius)| Some(SoftPiece { area, radius })),
        };
        pieces.into_iter().flatten()
    }
}

/// One blurred rounded rectangle of a soft edge, from
/// [`SoftEdge::pieces`]: the edge's rectangle blurred with `radius`,
/// drawn within `area`, both in the blur's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoftPiece {
    /// Where it's drawn.
    pub area: Rect,
    /// The corners' radius.
    pub radius: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expansion_moves_the_edge_and_rounds_round_corners() {
        let mask =
            Mask::rounded_rect(Rect::new(0.0, 0.0, 100.0, 50.0), 4.0)
                .expansion(6.0);
        let edge = mask.edge();
        assert_eq!(edge.rect(), Rect::new(-6.0, -6.0, 106.0, 56.0));
        assert_eq!(edge.radii().top_left, 10.0);
        // A sharp corner stays sharp, and shrinking past nothing leaves
        // an empty edge at the centre.
        let sharp = Mask::rect(Rect::new(0.0, 0.0, 100.0, 50.0));
        assert_eq!(sharp.expansion(6.0).edge().radii().top_left, 0.0);
        assert_eq!(
            sharp.expansion(-40.0).edge().rect(),
            Rect::new(50.0, 25.0, 50.0, 25.0)
        );
    }

    #[test]
    fn uneven_soft_corners_are_four_quarters() {
        let mask = Mask::rounded_rect(
            Rect::new(0.0, 0.0, 100.0, 50.0),
            (10.0, 0.0, 20.0, 0.0),
        )
        .feather(8.0);
        let soft = mask.soft_edge().unwrap();
        let covering = soft.covering(mask.bounds());
        let pieces: Vec<_> = soft.pieces(covering).collect();
        let radii: Vec<f64> =
            pieces.iter().map(|p| p.radius).collect();
        assert_eq!(radii, [10.0, 0.0, 20.0, 0.0]);
        let area: f64 = pieces.iter().map(|p| p.area.area()).sum();
        assert!((area - covering.area()).abs() < 1e-9);
        // Alike corners are one piece over all of it.
        let even = Mask::rounded_rect(mask.rect, 6.0).feather(8.0);
        let soft = even.soft_edge().unwrap();
        let pieces: Vec<_> = soft.pieces(covering).collect();
        assert_eq!(
            pieces,
            [SoftPiece {
                area: covering,
                radius: 6.0
            }]
        );
    }

    #[test]
    fn hard_masks_have_no_soft_edge() {
        let mask = Mask::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert!(mask.is_clip());
        assert_eq!(mask.soft_edge(), None);
        assert_eq!(mask.bounds(), mask.rect);
        assert!(!mask.opacity(0.5).is_clip());
        assert!(!mask.inverted().is_clip());
        // Along a round corner a clip would show what is below.
        assert!(!Mask::rounded_rect(mask.rect, 2.0).is_clip());
        // A negative feather counts as none.
        assert_eq!(mask.feather(-4.0).soft_edge(), None);
    }

    #[test]
    fn an_even_feather_blurs_the_edge_itself() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let soft =
            Mask::rect(rect).feather(20.0).soft_edge().unwrap();
        assert_eq!(soft.transform, Affine::IDENTITY);
        assert_eq!(soft.rect, rect);
        assert_eq!(soft.std_dev, 4.0);
        assert_eq!(
            Mask::rect(rect).feather(20.0).bounds(),
            Rect::new(-10.0, -10.0, 110.0, 60.0)
        );
    }

    #[test]
    fn a_hard_axis_reaches_past_the_bounds() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let mask = Mask::rect(rect).feather(Feather::xy(20.0, 0.0));
        let soft = mask.soft_edge().unwrap();
        assert_eq!(mask.bounds(), Rect::new(-10.0, 0.0, 110.0, 50.0));
        // Three deviations past the hard edges, where the blur is all but
        // one.
        assert_eq!(soft.rect, Rect::new(0.0, -12.0, 100.0, 62.0));
    }

    #[test]
    fn an_uneven_feather_stretches_the_narrower_axis() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let soft = Mask::rect(rect)
            .feather(Feather::xy(20.0, 10.0))
            .soft_edge()
            .unwrap();
        // y is stretched twice over, so a deviation of 4 in the blur's
        // space is 2 along y in the mask's.
        assert_eq!(soft.rect, Rect::new(0.0, 0.0, 100.0, 100.0));
        assert_eq!(
            soft.transform,
            Affine::scale_non_uniform(1.0, 0.5)
        );
        assert_eq!(soft.std_dev, 4.0);
    }
}
