//! [`Instance`]: one simple shape as the shape pipeline draws it, and which
//! shapes it can draw exactly.
//!
//! Every simple shape is a rounded box, as GPUI's quad is: a rectangle as
//! itself, with a radius per corner, a circle as a square whose corner
//! radius is half its size, and a segment as a box along it, filled with
//! the stroke's colour, whose corner radius is half its width for round
//! caps. Positions and directions go into
//! the instance's transform, so the shader only ever draws boxes.

use bytemuck::{Pod, Zeroable};
use kurbo::{Affine, Cap, Circle, Join, Line, Rect, Stroke, Vec2};
use peniko::Color;

use scenery_render::{
    Fill, Item, Paint, RoundedBox, Shadow, StrokePaint,
};

use crate::gradients::Gradients;
use crate::shadows::Shadows;

/// One shape, uploaded as-is to the shape pipeline's instance buffer.
///
/// Values are converted the way Vello converts them (`f32` transform
/// coefficients, premultiplied RGBA8 colours), so the two paths start from
/// the same numbers.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Instance {
    /// The affine from the box's space to the target's pixels, as kurbo's
    /// coefficients `[a, b, c, d, e, f]`.
    pub transform: [f32; 6],
    /// The box's half width and half height. The box is centred on its
    /// space's origin, which the transform places: 8 bytes, not 16, and
    /// exact, since the centre's move is made in `f64`.
    pub half: [f32; 2],
    /// The box's corner radii, as `RoundedBox` fits them: top left, top
    /// right, bottom right, bottom left (y down). A shadow holds its blur's
    /// standard deviation in the first, an image its top-left texel in the
    /// atlas in the first two.
    pub radii: [f32; 4],
    /// The stroke's width in the box's space; zero when not stroked.
    pub stroke_width: f32,
    /// The fill, premultiplied RGBA8 with red in the low byte; zero when
    /// not filled. With [`GRADIENT_FILL`] set, a gradient record instead.
    pub fill: u32,
    /// The stroke's colour, packed as `fill` is.
    pub stroke: u32,
    /// The [`Kind`] in the low byte, its [`Corner`] in the low bits of the
    /// next and [`GRADIENT_FILL`] in its top bit, and its entry in the clip
    /// table in the high 16 bits.
    pub shape: u32,
}

/// Set in [`Instance::shape`] when `fill` is a gradient record.
pub(crate) const GRADIENT_FILL: u32 = 1 << 15;

const _: () = assert!(size_of::<Instance>() == 64);

/// Which distance function draws an instance. Simple shapes are all boxes;
/// later kinds (stars, arcs, custom shapes) get their own tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Box = 0,
    /// A box shadow (`shaders/shadow.wgsl`).
    Shadow = 1,
    /// An image from the atlas, tinted (`shaders/image.wgsl`).
    #[cfg(feature = "text-atlas")]
    Image = 2,
}

/// Set in an image's corner bits when it is text, whose coverage the
/// shader corrects for gamma and contrast.
#[cfg(feature = "text-atlas")]
const IMAGE_TEXT: u32 = 1;

/// How a sharp box's stroke meets at its corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Corner {
    /// Sharp: a miter join, or no stroke at all.
    Sharp = 0,
    /// Rounded by half the stroke width: a round join.
    Round = 1,
}

/// A rectangle's corner meets at a right angle; a miter join stays sharp
/// only while the stroke's miter limit allows `1 / sin(45°)`.
const RIGHT_ANGLE_MITER: f64 = std::f64::consts::SQRT_2;

impl Instance {
    /// This shape drawn within clip-table entry `entry`.
    pub fn clipped(self, entry: u16) -> Self {
        Self {
            shape: self.shape & 0xffff | u32::from(entry) << 16,
            ..self
        }
    }

    /// `item` as an instance, its gradient fill added to `gradients` and
    /// a shadow's record to `shadows`, or `None` if the shape pipeline
    /// can't draw it exactly, so it goes to Vello.
    pub fn of(
        item: &Item<'_>,
        gradients: &mut Gradients,
        shadows: &mut Shadows,
    ) -> Option<Self> {
        match *item {
            Item::Rect {
                transform,
                shape,
                paint,
            } => Self::rect(transform, shape, paint, gradients),
            Item::Circle {
                transform,
                shape,
                paint,
            } => Self::circle(transform, shape, paint, gradients),
            Item::Segment {
                transform,
                shape,
                stroke,
            } => Self::segment(transform, shape, stroke),
            Item::BoxShadow {
                transform,
                shape,
                shadow,
            } => Self::shadow(transform, shape, shadow, shadows),
            // Outlines, paths, glyphs and any later kind.
            _ => None,
        }
    }

    /// `shape` as a box, with a radius per corner, or `None` if the
    /// pipeline can't draw it exactly: a gradient it can't draw, a dashed
    /// outline, or a sharp box's corners joined other than mitered or
    /// rounded.
    pub fn rect(
        transform: Affine,
        shape: &RoundedBox,
        paint: Paint<'_>,
        gradients: &mut Gradients,
    ) -> Option<Self> {
        let corner = match paint.stroke {
            // A rounded corner is a smooth curve, so the join never shows;
            // a box with any rounded corner draws the others' strokes
            // mitered.
            Some(stroke) if shape.is_sharp() => corner(stroke.style)?,
            _ => Corner::Sharp,
        };
        let r = shape.radii();
        Self::new(
            transform,
            shape.rect(),
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left],
            paint,
            corner,
            gradients,
        )
    }

    /// `shape` as a square box with corners of its radius, or `None` if it
    /// has a gradient it can't draw or a dashed outline.
    pub fn circle(
        transform: Affine,
        shape: &Circle,
        paint: Paint<'_>,
        gradients: &mut Gradients,
    ) -> Option<Self> {
        let Circle { center, radius } = *shape;
        let square = Rect::from_center_size(
            center,
            (2.0 * radius, 2.0 * radius),
        );
        Self::new(
            transform,
            square,
            [radius; 4],
            paint,
            Corner::Sharp,
            gradients,
        )
    }

    /// `shape` as a box along it, filled with the stroke's colour: as long
    /// as the segment plus any caps, as wide as the stroke, with corners of
    /// half its width for round caps. `None` if it is dashed or its two
    /// ends have different caps.
    pub fn segment(
        transform: Affine,
        shape: &Line,
        stroke: StrokePaint<'_>,
    ) -> Option<Self> {
        let style = stroke.style;
        if style.start_cap != style.end_cap
            || !style.dash_pattern.is_empty()
        {
            return None;
        }
        let half_width = style.width * 0.5;
        let (reach, radius) = match style.start_cap {
            Cap::Butt => (0.0, 0.0),
            Cap::Square => (half_width, 0.0),
            Cap::Round => (half_width, half_width),
        };
        let Line { p0, p1 } = *shape;
        let delta = p1 - p0;
        let length = delta.hypot();
        let along = if length > 0.0 {
            delta / length
        } else {
            kurbo::Vec2::new(1.0, 0.0)
        };
        // The segment's own frame: x along it from `p0`, y across it.
        let frame = Affine::new([
            along.x, along.y, -along.y, along.x, p0.x, p0.y,
        ]);
        let body = Rect::new(
            -reach,
            -half_width,
            length + reach,
            half_width,
        );
        Self::new(
            transform * frame,
            body,
            [radius; 4],
            Paint {
                fill: Some(stroke.color.into()),
                stroke: None,
            },
            Corner::Sharp,
            // A solid fill adds no gradient.
            &mut Gradients::default(),
        )
    }

    /// `shadow` cast by `shape`, its record added to `shadows`, or `None`
    /// for a transform the pipeline can't invert. Its instance holds the
    /// blurred shape, the blur's standard deviation in the first radius,
    /// the colour, its side in the corner bits and its record in the
    /// stroke word.
    pub fn shadow(
        transform: Affine,
        shape: &RoundedBox,
        shadow: &Shadow,
        shadows: &mut Shadows,
    ) -> Option<Self> {
        if !transform.is_finite() || transform.determinant() == 0.0 {
            return None;
        }
        let cast = shadow.cast(*shape);
        let (transform, half, centre) =
            centred(transform, cast.shape.rect());
        Some(Self {
            transform,
            half,
            radii: [cast.std_dev as f32, 0.0, 0.0, 0.0],
            stroke_width: 0.0,
            fill: packed(cast.color),
            stroke: shadows.push(&cast, centre),
            shape: u32::from(Kind::Shadow as u8)
                | u32::from(cast.inset) << 8,
        })
    }

    /// The atlas's mask image `tile`, its top-left corner at pixel `(x,
    /// y)`, tinted `color`, and corrected as text if `text`. Its colour is
    /// in the stroke word too, where the shader's coverage reads it.
    #[cfg(feature = "text-atlas")]
    pub fn image(
        x: i32,
        y: i32,
        tile: &scenery_atlas::Tile,
        color: Color,
        text: bool,
    ) -> Self {
        let half = [
            f32::from(tile.width) * 0.5,
            f32::from(tile.height) * 0.5,
        ];
        let color = packed(color);
        Self {
            transform: [
                1.0,
                0.0,
                0.0,
                1.0,
                x as f32 + half[0],
                y as f32 + half[1],
            ],
            half,
            radii: [f32::from(tile.x), f32::from(tile.y), 0.0, 0.0],
            stroke_width: 0.0,
            fill: color,
            stroke: color,
            shape: Kind::Image as u32
                | if text { IMAGE_TEXT << 8 } else { 0 },
        }
    }

    /// A box, or `None` for a gradient it can't draw, a dashed outline or
    /// a transform the pipeline can't invert. A gradient is added to
    /// `gradients` last, once nothing else can turn the shape away.
    fn new(
        transform: Affine,
        rect: Rect,
        radii: [f64; 4],
        paint: Paint<'_>,
        corner: Corner,
        gradients: &mut Gradients,
    ) -> Option<Self> {
        if !transform.is_finite() || transform.determinant() == 0.0 {
            return None;
        }
        let (stroke_width, stroke) = match paint.stroke {
            Some(stroke) if !stroke.style.dash_pattern.is_empty() => {
                return None;
            }
            Some(stroke) => {
                (stroke.style.width, packed(stroke.color))
            }
            None => (0.0, 0),
        };
        let (transform, half, centre) = centred(transform, rect);
        let (fill, flag) = match paint.fill {
            None | Some(Fill::Gradients([])) => (0, 0),
            Some(Fill::Solid(color)) => (packed(color), 0),
            // The gradient's transform maps its space into the shape's;
            // the box's is the shape's moved to its centre.
            Some(Fill::Gradient {
                gradient,
                transform: to_shape,
            }) => (
                gradients.push(
                    gradient,
                    Affine::translate(-centre) * to_shape,
                )?,
                GRADIENT_FILL,
            ),
            Some(Fill::Gradients(several)) => (
                gradients
                    .push_all(several, Affine::translate(-centre))?,
                GRADIENT_FILL,
            ),
        };
        Some(Self {
            transform,
            half,
            radii: radii.map(|r| r as f32),
            stroke_width: stroke_width as f32,
            fill,
            stroke,
            shape: u32::from(Kind::Box as u8)
                | u32::from(corner as u8) << 8
                | flag,
        })
    }
}

/// `transform` moved to `rect`'s centre, as `f32` coefficients; `rect`'s
/// half size; and the centre, in the shape's space.
fn centred(
    transform: Affine,
    rect: Rect,
) -> ([f32; 6], [f32; 2], Vec2) {
    let centre = rect.center().to_vec2();
    // `transform * Affine::translate(centre)`: only the translation moves.
    let [a, b, c, d, e, f] = transform.as_coeffs();
    let moved = [
        a,
        b,
        c,
        d,
        e + a * centre.x + c * centre.y,
        f + b * centre.x + d * centre.y,
    ];
    (
        moved.map(|v| v as f32),
        [rect.width() * 0.5, rect.height() * 0.5]
            .map(|h| h.abs() as f32),
        centre,
    )
}

/// How a sharp box's stroke meets at its corners, or `None` if the pipeline
/// can't draw that join.
fn corner(style: &Stroke) -> Option<Corner> {
    match style.join {
        Join::Round => Some(Corner::Round),
        Join::Miter if style.miter_limit >= RIGHT_ANGLE_MITER => {
            Some(Corner::Sharp)
        }
        // A bevel, or a miter past its limit, which Vello draws bevelled.
        Join::Miter | Join::Bevel => None,
    }
}

/// `color` packed as Vello packs a solid colour: premultiplied RGBA8, red
/// in the low byte.
fn packed(color: Color) -> u32 {
    color.premultiply().to_rgba8().to_u32()
}

#[cfg(test)]
mod tests {
    use kurbo::Point;
    use scenery_render::PlacedGradient;

    use super::*;

    fn stroked(style: &Stroke) -> Paint<'_> {
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style,
                color: Color::WHITE,
            }),
        }
    }

    const FILLED: Paint<'static> = Paint {
        fill: Some(Fill::Solid(Color::WHITE)),
        stroke: None,
    };

    fn rect(radius: f64) -> RoundedBox {
        RoundedBox::new(Rect::new(-4.0, -2.0, 4.0, 2.0), radius)
    }

    fn corner_of(instance: Instance) -> u32 {
        instance.shape >> 8 & 0x7f
    }

    #[test]
    fn packs_values_as_vello_does() {
        let spin =
            Affine::translate((3.0, 4.0)) * Affine::rotate(0.5);
        let color = Color::from_rgba8(255, 0, 0, 128);
        let paint = Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        let instance = Instance::rect(
            spin,
            &rect(1.5),
            paint,
            &mut Gradients::default(),
        )
        .expect("drawable");
        assert_eq!(
            instance.transform,
            spin.as_coeffs().map(|c| c as f32)
        );
        assert_eq!(instance.half, [4.0, 2.0]);
        assert_eq!(instance.radii, [1.5; 4]);
        // Red halved by the alpha, alpha in the high byte.
        assert_eq!(instance.fill, 0x80_00_00_80);
        assert_eq!(instance.stroke_width, 0.0);
        assert_eq!(instance.shape, Kind::Box as u32);
    }

    #[test]
    fn rectangles_take_each_corners_radius_and_a_drawable_corner() {
        let id = Affine::IDENTITY;
        // Fitted as CSS fits them: the top corners meet down the sides.
        let tab = RoundedBox::new(
            Rect::new(0.0, 0.0, 8.0, 4.0),
            (100.0, 100.0, 0.0, 0.0),
        );
        let instance = Instance::rect(
            id,
            &tab,
            FILLED,
            &mut Gradients::default(),
        )
        .expect("drawable");
        assert_eq!(instance.radii, [4.0, 4.0, 0.0, 0.0]);

        // kurbo's strokes default to round joins.
        let miter = Stroke::new(1.0).with_join(Join::Miter);
        let round = Stroke::new(1.0).with_join(Join::Round);
        let bevel = Stroke::new(1.0).with_join(Join::Bevel);
        let clipped = Stroke::new(1.0)
            .with_join(Join::Miter)
            .with_miter_limit(1.2);
        let corner = |stroke: &Stroke, radius| {
            Instance::rect(
                id,
                &rect(radius),
                stroked(stroke),
                &mut Gradients::default(),
            )
            .map(corner_of)
        };
        assert_eq!(corner(&miter, 0.0), Some(Corner::Sharp as u32));
        assert_eq!(corner(&round, 0.0), Some(Corner::Round as u32));
        assert_eq!(corner(&bevel, 0.0), None);
        assert_eq!(corner(&clipped, 0.0), None);
        // Rounded corners hide the join, so any join draws.
        assert_eq!(corner(&bevel, 1.0), Some(Corner::Sharp as u32));
    }

    #[test]
    fn a_circle_is_a_square_with_corners_of_its_radius() {
        let circle = Circle::new(Point::new(5.0, 6.0), 3.0);
        let instance = Instance::circle(
            Affine::IDENTITY,
            &circle,
            FILLED,
            &mut Gradients::default(),
        )
        .expect("drawable");
        // Centred on the circle's centre, which the transform places.
        assert_eq!(
            instance.transform,
            [1.0, 0.0, 0.0, 1.0, 5.0, 6.0]
        );
        assert_eq!(instance.half, [3.0, 3.0]);
        assert_eq!(instance.radii, [3.0; 4]);
    }

    #[test]
    fn a_segment_is_a_box_along_it() {
        let line = Line::new((10.0, 20.0), (10.0, 30.0));
        let white = |style| StrokePaint {
            style,
            color: Color::WHITE,
        };
        let butt = Stroke::new(2.0).with_caps(Cap::Butt);
        let square = Stroke::new(2.0).with_caps(Cap::Square);
        let round = Stroke::new(2.0).with_caps(Cap::Round);
        let of = |style| {
            Instance::segment(Affine::IDENTITY, &line, white(style))
                .expect("drawable")
        };
        // Pointing down: x runs along +y, centred on the middle.
        assert_eq!(
            of(&butt).transform,
            [0.0, 1.0, -1.0, 0.0, 10.0, 25.0]
        );
        assert_eq!(of(&butt).half, [5.0, 1.0]);
        // Square caps reach a half width past each end.
        assert_eq!(of(&square).half, [6.0, 1.0]);
        assert_eq!(of(&round).radii, [1.0; 4]);
        // Filled with the stroke's colour, with no stroke of its own.
        assert_eq!(of(&butt).fill, packed(Color::WHITE));
        assert_eq!(of(&butt).stroke_width, 0.0);

        let mixed = Stroke::new(1.0)
            .with_start_cap(Cap::Round)
            .with_end_cap(Cap::Butt);
        assert!(
            Instance::segment(Affine::IDENTITY, &line, white(&mixed))
                .is_none()
        );
    }

    #[test]
    fn dashes_and_degenerate_transforms_go_to_vello() {
        let dashed = Stroke::new(1.0).with_dashes(0.0, [2.0, 1.0]);
        let circle = Circle::new(Point::ZERO, 3.0);
        assert!(
            Instance::circle(
                Affine::IDENTITY,
                &circle,
                stroked(&dashed),
                &mut Gradients::default()
            )
            .is_none()
        );
        let line = Line::new((0.0, 0.0), (5.0, 0.0));
        let white = StrokePaint {
            style: &dashed,
            color: Color::WHITE,
        };
        assert!(
            Instance::segment(Affine::IDENTITY, &line, white)
                .is_none()
        );
        let flat = Affine::scale_non_uniform(1.0, 0.0);
        assert!(
            Instance::circle(
                flat,
                &circle,
                FILLED,
                &mut Gradients::default()
            )
            .is_none()
        );
        assert!(
            Instance::circle(
                Affine::IDENTITY,
                &circle,
                FILLED,
                &mut Gradients::default()
            )
            .is_some()
        );
    }

    #[test]
    fn a_gradient_fill_is_a_record_unless_the_shader_cant_draw_it() {
        let mut gradients = Gradients::default();
        let linear =
            peniko::Gradient::new_linear((0.0, 0.0), (10.0, 0.0))
                .with_stops([Color::BLACK, Color::WHITE]);
        let two_centres = peniko::Gradient::new_two_point_radial(
            (0.0, 0.0),
            1.0,
            (4.0, 0.0),
            8.0,
        )
        .with_stops([Color::BLACK, Color::WHITE]);
        let fill = |gradient| Paint {
            fill: Some(Fill::Gradient {
                gradient,
                transform: Affine::scale(2.0),
            }),
            stroke: None,
        };
        let id = Affine::IDENTITY;
        let filled = Instance::rect(
            id,
            &rect(0.0),
            fill(&linear),
            &mut gradients,
        )
        .expect("a linear gradient is drawn here");
        assert_eq!(filled.shape & GRADIENT_FILL, GRADIENT_FILL);
        assert_eq!(filled.fill, 0);
        assert_eq!(corner_of(filled), Corner::Sharp as u32);
        // The record maps the box's space into the gradient's.
        let record = gradients.records()[0];
        assert_eq!(
            record.to_gradient[..6],
            [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]
        );
        assert!(
            Instance::rect(
                id,
                &rect(0.0),
                fill(&two_centres),
                &mut gradients
            )
            .is_none()
        );
        assert_eq!(gradients.records().len(), 1);
    }

    #[test]
    fn several_gradients_are_a_chain_of_records_or_none() {
        let linear =
            peniko::Gradient::new_linear((0.0, 0.0), (10.0, 0.0))
                .with_stops([Color::BLACK, Color::WHITE]);
        let radial = peniko::Gradient::new_radial((0.0, 0.0), 8.0)
            .with_stops([Color::BLACK, Color::WHITE]);
        let two_centres = peniko::Gradient::new_two_point_radial(
            (0.0, 0.0),
            1.0,
            (4.0, 0.0),
            8.0,
        )
        .with_stops([Color::BLACK, Color::WHITE]);
        let placed = |gradient: &peniko::Gradient| {
            PlacedGradient::new(gradient.clone(), Affine::IDENTITY)
        };
        let mut gradients = Gradients::default();
        let mut fill = |several: &[PlacedGradient]| {
            let paint = Paint {
                fill: Some(Fill::Gradients(several)),
                stroke: None,
            };
            Instance::rect(
                Affine::IDENTITY,
                &rect(0.0),
                paint,
                &mut gradients,
            )
        };
        let filled = fill(&[placed(&linear), placed(&radial)])
            .expect("both are drawn here");
        // One of them can't be: whichever it is, nothing of the others
        // stays.
        for at in 0..3 {
            let mut several =
                [placed(&linear), placed(&linear), placed(&radial)];
            several[at] = placed(&two_centres);
            assert!(fill(&several).is_none());
        }
        assert_eq!(filled.shape & GRADIENT_FILL, GRADIENT_FILL);
        let empty = fill(&[]).expect("nothing is drawn anywhere");
        assert_eq!((empty.fill, empty.shape & GRADIENT_FILL), (0, 0));

        // The lowest first, each over the one before.
        assert_eq!(filled.fill, 1);
        let records = gradients.records();
        assert_eq!(records.len(), 2);
        assert_eq!(gradients.stops().len(), 4);
        assert_eq!([records[0].info[3], records[1].info[3]], [0, 1]);
        assert_eq!([records[0].info[1], records[1].info[1]], [0, 2]);
    }
}
