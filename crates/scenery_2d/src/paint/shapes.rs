//! Rectangles, circles, triangles and chevrons as sink items, and the
//! outline styling every kind shares.

use std::borrow::Cow;

use kurbo::{Affine, Cap, Join, Point, Stroke};
use peniko::{Color, Gradient};
use scenery_render::{Fill, Paint, Sink, StrokePaint};

use crate::geometry::{self, Geometry};
use crate::{Chevron, Circle, Rectangle, Transform, Triangle};

/// A triangle's or chevron's outline (y down, ready to draw), kept between
/// frames: building one takes a sine and cosine, and rounding a triangle's
/// corners several more per corner.
#[derive(Debug)]
pub(super) struct Outline {
    /// The shape it was built for.
    shape: OutlineShape,
    outline: Geometry,
}

/// What an [`Outline`] depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OutlineShape {
    Triangle { size: f64, angle: f64, radius: f64 },
    Chevron { size: f64, angle: f64 },
}

impl Outline {
    /// The outline of `shape` from `entry`, built by `build` (y up) if
    /// `entry` is empty or holds another shape's.
    fn get(
        entry: &mut Option<Self>,
        shape: OutlineShape,
        build: impl FnOnce() -> Geometry,
    ) -> &Geometry {
        if entry.as_ref().is_none_or(|cached| cached.shape != shape) {
            *entry = Some(Self {
                shape,
                outline: build().flip_y(),
            });
        }
        &entry.as_ref().expect("just filled").outline
    }

    /// The outline of a triangle `size` long, opening at `angle`, with
    /// corners rounded by `radius`.
    pub fn triangle(
        entry: &mut Option<Self>,
        size: f64,
        angle: f64,
        radius: f64,
    ) -> &Geometry {
        Self::get(
            entry,
            OutlineShape::Triangle {
                size,
                angle,
                radius,
            },
            || {
                geometry::rounded(
                    geometry::vertices(size, angle),
                    radius,
                )
            },
        )
    }

    /// The outline of a chevron `size` long, opening at `angle`.
    pub fn chevron(
        entry: &mut Option<Self>,
        size: f64,
        angle: f64,
    ) -> &Geometry {
        Self::get(
            entry,
            OutlineShape::Chevron { size, angle },
            || {
                Geometry::sharp_chevron(geometry::vertices(
                    size, angle,
                ))
            },
        )
    }
}

/// `color` with `opacity` applied, if it would show.
pub(super) fn faded(color: Color, opacity: f32) -> Option<Color> {
    let alpha = color.components[3] * opacity;
    (alpha > 0.0).then(|| color.with_alpha(alpha))
}

/// Maps a y-up shape's own space to the y-down space circles and
/// triangles are drawn in.
pub(super) const FLIP_Y: Affine =
    Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, 0.0]);

/// A shape's interior, ready to paint: a colour, or a gradient with the
/// object's opacity applied and the map into the shape's space.
pub(super) enum Interior<'a> {
    Solid(Color),
    /// Borrowed unless the opacity fades it.
    Gradient(Cow<'a, Gradient>, Affine),
}

impl<'a> Interior<'a> {
    /// `gradient`, faded by `opacity` and drawn through `to_shape`, if
    /// set; otherwise `solid`. `None` if neither would show.
    pub(super) fn new(
        gradient: Option<&'a Gradient>,
        solid: Option<Color>,
        opacity: f32,
        to_shape: Affine,
    ) -> Option<Self> {
        let Some(gradient) = gradient else {
            return solid.map(Self::Solid);
        };
        let gradient = match opacity {
            ..=0.0 => return None,
            1.0.. => Cow::Borrowed(gradient),
            _ => Cow::Owned(gradient.clone().multiply_alpha(opacity)),
        };
        Some(Self::Gradient(gradient, to_shape))
    }

    pub(super) fn fill(&self) -> Fill<'_> {
        match self {
            Self::Solid(color) => Fill::Solid(*color),
            Self::Gradient(gradient, to_shape) => Fill::Gradient {
                gradient,
                transform: *to_shape,
            },
        }
    }
}

/// `color` with `opacity` applied, if an outline `width` wide would show.
pub(super) fn visible(
    color: Color,
    width: f64,
    opacity: f32,
) -> Option<Color> {
    let alpha = color.components[3] * opacity;
    (width > 0.0 && alpha > 0.0).then(|| color.with_alpha(alpha))
}

/// A visible outline with ends and corners.
pub(super) fn styled(
    color: Color,
    width: f64,
    cap: Cap,
    join: Join,
    opacity: f32,
) -> Option<(Stroke, Color)> {
    visible(color, width, opacity).map(|color| {
        (Stroke::new(width).with_caps(cap).with_join(join), color)
    })
}

pub(super) fn stroke_paint(
    outline: Option<&(Stroke, Color)>,
) -> Option<StrokePaint<'_>> {
    outline.map(|(style, color)| StrokePaint {
        style,
        color: *color,
    })
}

#[inline]
pub(super) fn rectangle(
    sink: &mut impl Sink,
    rectangle: &Rectangle,
    base: Affine,
    local: &Transform,
    opacity: f64,
    gradient: Option<&Gradient>,
) {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    if opacity == 0.0 {
        return;
    }
    let stroke = styled(
        rectangle.stroke,
        rectangle.stroke_width,
        rectangle.line_cap,
        rectangle.line_join,
        opacity,
    );
    let shape = rectangle
        .local_rect(local.scale)
        .to_rounded_rect(rectangle.radius * local.scale.abs());
    let fill = rectangle.fill;
    // The shape is drawn y down and already scaled.
    let interior = Interior::new(
        gradient,
        Some(fill.with_alpha(fill.components[3] * opacity)),
        opacity,
        Affine::scale_non_uniform(local.scale, -local.scale),
    );
    sink.rect(
        base * local.without_scale(),
        shape,
        Paint {
            fill: interior.as_ref().map(Interior::fill),
            stroke: stroke_paint(stroke.as_ref()),
        },
    );
}

#[inline]
pub(super) fn circle(
    sink: &mut impl Sink,
    circle: &Circle,
    transform: Affine,
    opacity: f64,
    gradient: Option<&Gradient>,
) {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    if opacity == 0.0
        || circle.radius <= 0.0
        || transform.determinant() == 0.0
    {
        return;
    }
    // A closed curve has no ends or corners: no cap or join.
    let stroke = visible(circle.stroke, circle.stroke_width, opacity)
        .map(|color| (Stroke::new(circle.stroke_width), color));
    let interior = Interior::new(
        gradient,
        faded(circle.fill, opacity),
        opacity,
        FLIP_Y,
    );
    let paint = Paint {
        fill: interior.as_ref().map(Interior::fill),
        stroke: stroke_paint(stroke.as_ref()),
    };
    if !paint.is_empty() {
        sink.circle(
            transform,
            kurbo::Circle::new(Point::ZERO, circle.radius),
            paint,
        );
    }
}

/// The opacity a pointed shape draws with, or `None` if it would draw
/// nothing.
fn wedge_opacity(
    size: f64,
    opacity: f64,
    transform: Affine,
) -> Option<f32> {
    let opacity = opacity.clamp(0.0, 1.0) as f32;
    (size > 0.0 && opacity > 0.0 && transform.determinant() != 0.0)
        .then_some(opacity)
}

/// Draws `triangle`, its outline kept in `outline`.
pub(super) fn triangle(
    sink: &mut impl Sink,
    outline: &mut Option<Outline>,
    triangle: &Triangle,
    transform: Affine,
    opacity: f64,
    gradient: Option<&Gradient>,
) {
    let Some(opacity) =
        wedge_opacity(triangle.size, opacity, transform)
    else {
        return;
    };
    let stroke = styled(
        triangle.stroke,
        triangle.stroke_width,
        triangle.line_cap,
        triangle.line_join,
        opacity,
    );
    let interior = Interior::new(
        gradient,
        faded(triangle.fill, opacity),
        opacity,
        FLIP_Y,
    );
    let paint = Paint {
        fill: interior.as_ref().map(Interior::fill),
        stroke: stroke_paint(stroke.as_ref()),
    };
    if !paint.is_empty() {
        let outline = Outline::triangle(
            outline,
            triangle.size,
            triangle.angle,
            triangle.radius,
        );
        sink.outline(transform, outline.elements(), paint);
    }
}

/// Draws `chevron`, its outline kept in `outline`.
pub(super) fn chevron(
    sink: &mut impl Sink,
    outline: &mut Option<Outline>,
    chevron: &Chevron,
    transform: Affine,
    opacity: f64,
) {
    let Some(opacity) =
        wedge_opacity(chevron.size, opacity, transform)
    else {
        return;
    };
    let Some((style, color)) = styled(
        chevron.stroke,
        chevron.stroke_width,
        chevron.line_cap,
        chevron.line_join,
        opacity,
    ) else {
        return;
    };
    let outline =
        Outline::chevron(outline, chevron.size, chevron.angle);
    sink.outline(
        transform,
        outline.elements(),
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &style,
                color,
            }),
        },
    );
}
