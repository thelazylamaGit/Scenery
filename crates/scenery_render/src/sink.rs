//! [`Sink`]: what a frame is painted into, and the paint it takes.

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, Rect, RoundedRect, Stroke,
};
use peniko::{Color, FontData, Gradient};

use crate::{Mask, PlacedGradient, RoundedBox, Shadow};

/// Receives a frame's items in paint order. Each backend implements it in
/// its own form: [`DisplayList`](crate::DisplayList) records the frame,
/// `scenery_render_vello::Recorder` writes straight into a
/// `vello::Scene`.
///
/// Shapes arrive as the kurbo types they are, so a backend can draw each
/// kind its own way. Painters are generic over the sink, so calls are
/// statically dispatched; the trait is not meant for `dyn Sink`.
pub trait Sink {
    /// A rectangle, possibly with rounded corners, each of its own
    /// radius.
    fn rect(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        paint: Paint<'_>,
    );

    /// A circle.
    fn circle(
        &mut self,
        transform: Affine,
        shape: Circle,
        paint: Paint<'_>,
    );

    /// A straight stroked segment, such as a line's shaft.
    fn segment(
        &mut self,
        transform: Affine,
        shape: Line,
        stroke: StrokePaint<'_>,
    );

    /// A short outline, such as a triangle, given by its path elements.
    fn outline(
        &mut self,
        transform: Affine,
        elements: &[PathEl],
        paint: Paint<'_>,
    );

    /// A path whose geometry is shared rather than copied each frame.
    fn path(
        &mut self,
        transform: Affine,
        geometry: &Arc<BezPath>,
        paint: Paint<'_>,
    );

    /// A run of glyphs in one font and size, each with its own colour
    /// and transform.
    fn glyphs(
        &mut self,
        run: GlyphRun<'_>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    );

    /// `shadow` cast by the box `shape`, as CSS's `box-shadow` paints it:
    /// outside the box, or inside it if the shadow is inset. Paint an
    /// outer shadow before its box and an inset one over the box's fill.
    fn box_shadow(
        &mut self,
        transform: Affine,
        shape: RoundedBox,
        shadow: Shadow,
    );

    /// Clips the items that follow to `shape`, within any clip already
    /// pushed, until the matching [`pop_clip`](Self::pop_clip).
    fn push_clip(&mut self, transform: Affine, shape: ClipShape<'_>);

    /// Ends the clip pushed last.
    fn pop_clip(&mut self);

    /// Fades the items that follow, as one group, by `mask` drawn through
    /// `transform`, within any clip or mask already pushed, until the
    /// matching [`pop_mask`](Self::pop_mask).
    fn push_mask(&mut self, transform: Affine, mask: Mask);

    /// Ends the mask pushed last.
    fn pop_mask(&mut self);

    /// Marks that what follows changes on its own, apart from what came
    /// before: a movie's frame, then the controls over it. It changes
    /// nothing in the picture. A backend that keeps what it prepared for
    /// the last frame keeps each section's apart, so a change in one
    /// doesn't prepare the other again; the rest ignore it, as they do by
    /// default.
    fn section(&mut self) {}
}

/// The shape a clip keeps drawing within, in its own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipShape<'a> {
    /// A rectangle, with rounded corners if its radii aren't zero.
    RoundedBox(RoundedBox),
    /// Any path, its inside by the non-zero rule.
    Path(&'a Arc<BezPath>),
}

impl From<Rect> for ClipShape<'_> {
    fn from(rect: Rect) -> Self {
        Self::RoundedBox(RoundedBox::sharp(rect))
    }
}

impl From<RoundedBox> for ClipShape<'_> {
    fn from(rect: RoundedBox) -> Self {
        Self::RoundedBox(rect)
    }
}

impl From<RoundedRect> for ClipShape<'_> {
    fn from(rect: RoundedRect) -> Self {
        Self::RoundedBox(rect.into())
    }
}

/// How a shape is painted: its interior, its outline, or both. The fill is
/// drawn first.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Paint<'a> {
    /// The interior, if filled.
    pub fill: Option<Fill<'a>>,
    /// The outline, if stroked.
    pub stroke: Option<StrokePaint<'a>>,
}

impl Paint<'_> {
    /// Whether this paints nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fill.is_none() && self.stroke.is_none()
    }
}

/// What fills a shape's interior.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill<'a> {
    /// One colour, opacity included.
    Solid(Color),
    /// A gradient, opacity included in its stops.
    Gradient {
        /// The gradient, in its own space.
        gradient: &'a Gradient,
        /// From the gradient's space to the shape's.
        transform: Affine,
    },
    /// Several gradients, the first on top. They are blended with each
    /// other first and the shape cuts them once, so none shows past
    /// another along its edge, as separate shapes over each other would.
    ///
    /// For a colour under them, see [`PlacedGradient::lay_over`].
    Gradients(&'a [PlacedGradient]),
}

impl From<Color> for Fill<'_> {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

/// An outline's style and colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokePaint<'a> {
    /// Width, joins, caps and dashes.
    pub style: &'a Stroke,
    /// The colour, opacity included.
    pub color: Color,
}

/// One positioned glyph of a run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The glyph's ID in its font.
    pub id: u32,
    /// Its horizontal position, in the run's space.
    pub x: f32,
    /// Its vertical position, in the run's space.
    pub y: f32,
    /// Its colour, opacity included.
    pub color: Color,
    /// Its scale, rotation and skew about its origin, in the run's space.
    pub transform: GlyphTransform,
}

impl Glyph {
    /// Glyph `id` at `(x, y)` in `color`, untransformed.
    #[must_use]
    pub const fn new(id: u32, x: f32, y: f32, color: Color) -> Self {
        Self {
            id,
            x,
            y,
            color,
            transform: GlyphTransform::IDENTITY,
        }
    }
}

/// A glyph's own scale, rotation and skew about its origin: the linear
/// part of an affine transform, `[a, b, c, d]` as in kurbo's
/// [`Affine::new`]. Moving a glyph changes its position instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphTransform(pub [f32; 4]);

impl GlyphTransform {
    /// No change.
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0]);

    /// The linear part of `transform`; its translation is dropped.
    #[must_use]
    pub fn from_affine(transform: Affine) -> Self {
        let [a, b, c, d, _, _] = transform.as_coeffs();
        Self([a as f32, b as f32, c as f32, d as f32])
    }

    /// As an affine transform with no translation.
    #[must_use]
    pub fn affine(self) -> Affine {
        let [a, b, c, d] = self.0.map(f64::from);
        Affine::new([a, b, c, d, 0.0, 0.0])
    }
}

/// Whether a glyph run's outlines are filled or stroked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlyphStyle<'a> {
    /// Fill each glyph.
    Fill,
    /// Stroke each glyph's outline with this style.
    Stroke(&'a Stroke),
}

/// The settings shared by a run of glyphs.
#[derive(Debug, Clone, Copy)]
pub struct GlyphRun<'a> {
    /// From the run's space to the target's pixels.
    pub transform: Affine,
    /// The font the glyphs are from.
    pub font: &'a FontData,
    /// The font size, in pixels per em of the run's space.
    pub font_size: f32,
    /// The font's variation coordinates, normalised (empty for a font
    /// without variations).
    pub normalized_coords: &'a [i16],
    /// Whether the glyphs are filled or stroked.
    pub style: GlyphStyle<'a>,
    /// How the producer asks for the glyphs to be drawn.
    pub method: GlyphMethod,
}

/// How a glyph run asks to be drawn. A backend that can't draw a run the
/// way it asks draws it as [`Vector`](Self::Vector) outlines, so asking is
/// never an error. The producer chooses once for the run's life, never by
/// its current transform, so text doesn't change look as it moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GlyphMethod {
    /// Exact outlines, under any transform: for scene text.
    #[default]
    Vector,
    /// Hinted glyph images kept in a texture atlas: for small, upright
    /// text that moves but doesn't turn or change size, such as UI labels.
    /// Backends without an atlas draw it as [`Vector`](Self::Vector).
    Atlas,
}
