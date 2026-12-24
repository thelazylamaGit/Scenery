//! A frame with one of every kind of item, for backend crates' tests
//! (feature `test-util`).

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Ellipse, Line, PathEl, Point, Rect,
    Shape, Stroke, Vec2,
};
use peniko::{Color, Extend, FontData, Gradient};

use crate::{
    Feather, Fill, Glyph, GlyphMethod, GlyphRun, GlyphStyle,
    GlyphTransform, Mask, Paint, PlacedGradient, RoundedBox, Shadow,
    Sink, StrokePaint,
};

/// Whether [`frame`] paints a glyph run. Some backends parse the font
/// while recording, so their tests need a real font or no glyphs.
#[derive(Debug, Clone, Copy)]
pub enum Glyphs {
    /// Paint a glyph run.
    With,
    /// Leave glyphs out.
    Without,
}

/// Paints one of every kind of item, with colour and gradient fills, plain
/// and dashed strokes, rotation, scale, outer and inset shadows, a clip and
/// a feathered mask, with boxes whose corners differ, one fitted as CSS
/// fits them.
pub fn frame(sink: &mut impl Sink, font: &FontData, glyphs: Glyphs) {
    let outline = Stroke::new(2.0);
    let dashed = Stroke::new(1.5).with_dashes(0.5, [4.0, 2.0]);
    let both = Paint {
        fill: Some(Color::from_rgb8(255, 134, 47).into()),
        stroke: Some(StrokePaint {
            style: &outline,
            color: Color::WHITE,
        }),
    };
    let spin = Affine::translate((40.0, 30.0)) * Affine::rotate(0.4);
    let card =
        RoundedBox::new(Rect::new(-10.0, -5.0, 10.0, 5.0), 2.0);
    // The card casts a blurred shadow, and has a hard inset one, with
    // different corners, between its fill and its outline.
    sink.box_shadow(
        spin,
        card,
        Shadow::new(Color::BLACK.with_alpha(0.5))
            .offset((1.0, 3.0))
            .blur(4.0)
            .spread(1.0),
    );
    sink.rect(
        spin,
        card,
        Paint {
            stroke: None,
            ..both
        },
    );
    sink.box_shadow(
        spin,
        RoundedBox::new(card.rect(), (4.0, 2.0, 0.0, 2.0)),
        Shadow::new(Color::WHITE).offset((0.0, 1.0)).inset(),
    );
    sink.rect(spin, card, Paint { fill: None, ..both });
    sink.rect(
        Affine::IDENTITY,
        RoundedBox::sharp(Rect::new(0.0, 0.0, 8.0, 8.0)),
        Paint {
            fill: Some(Color::BLACK.into()),
            stroke: None,
        },
    );
    // A tab fully rounded on top: its corners fit to its height.
    sink.rect(
        Affine::translate((50.0, 4.0)),
        RoundedBox::new(
            Rect::new(0.0, 0.0, 24.0, 8.0),
            (1e3, 1e3, 0.0, 0.0),
        ),
        both,
    );
    sink.circle(spin, Circle::new(Point::ZERO, 7.5), both);
    sink.segment(
        Affine::IDENTITY,
        Line::new((0.0, 0.0), (30.0, 12.0)),
        StrokePaint {
            style: &dashed,
            color: Color::BLACK,
        },
    );
    sink.outline(
        spin,
        &[
            PathEl::MoveTo((0.0, 0.0).into()),
            PathEl::LineTo((6.0, 3.0).into()),
            PathEl::LineTo((0.0, 6.0).into()),
            PathEl::ClosePath,
        ],
        both,
    );
    let mut curve = BezPath::new();
    curve.move_to((0.0, 0.0));
    curve.quad_to((10.0, 20.0), (20.0, 0.0));
    let curve = Arc::new(curve);
    sink.path(
        Affine::scale(1.5),
        &curve,
        Paint {
            fill: None,
            stroke: both.stroke,
        },
    );
    // The gradient-filled curve is clipped to its left half, the clip's
    // corners rounded.
    sink.push_clip(
        spin,
        RoundedBox::new(
            Rect::new(0.0, -5.0, 10.0, 25.0),
            (3.0, 0.0, 3.0, 6.0),
        )
        .into(),
    );
    let fade = Gradient::new_linear((0.0, 0.0), (0.0, 1.0))
        .with_stops([Color::WHITE, Color::TRANSPARENT]);
    sink.path(
        spin,
        &curve,
        Paint {
            fill: Some(Fill::Gradient {
                gradient: &fade,
                transform: Affine::scale(20.0),
            }),
            stroke: None,
        },
    );
    sink.pop_clip();
    // A circle and a rectangle faded as one by a turned mask, soft along
    // its width.
    sink.push_mask(
        spin,
        Mask::rounded_rect(
            Rect::new(-12.0, -6.0, 12.0, 6.0),
            (4.0, 0.0, 2.0, 0.0),
        )
        .feather(Feather::xy(8.0, 0.0))
        .opacity(0.8),
    );
    sink.circle(spin, Circle::new(Point::ZERO, 9.0), both);
    sink.rect(
        spin,
        RoundedBox::sharp(Rect::new(-14.0, -2.0, 14.0, 2.0)),
        Paint {
            fill: Some(Color::WHITE.into()),
            stroke: None,
        },
    );
    sink.pop_mask();
    if let Glyphs::With = glyphs {
        let run = GlyphRun {
            transform: spin,
            font,
            font_size: 18.0,
            normalized_coords: &[3, -7],
            style: GlyphStyle::Fill,
            method: GlyphMethod::Vector,
        };
        let tilted = Glyph {
            transform: GlyphTransform::from_affine(
                Affine::rotate(0.3) * Affine::scale(1.2),
            ),
            ..Glyph::new(9, 11.5, 0.0, Color::from_rgb8(255, 134, 47))
        };
        let glyphs = [
            Glyph::new(5, 0.0, 0.0, Color::WHITE),
            tilted,
            Glyph::new(7, 20.0, 0.0, Color::WHITE),
        ];
        sink.glyphs(run, glyphs.into_iter());
        sink.glyphs(
            GlyphRun {
                style: GlyphStyle::Stroke(&outline),
                ..run
            },
            glyphs.into_iter(),
        );
    }
}

/// Paints a blue box over a green one just like it, both reaching past a
/// round mask over `area`. A mask cuts them as one picture, so none of the
/// green shows, not even along the edge.
pub fn stacked_in_a_round_mask(sink: &mut impl Sink, area: Rect) {
    sink.push_mask(Affine::IDENTITY, Mask::rounded_rect(area, 20.0));
    for color in
        [Color::from_rgb8(0, 255, 0), Color::from_rgb8(0, 0, 255)]
    {
        let paint = Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        let over = RoundedBox::sharp(area.inflate(4.0, 4.0));
        sink.rect(Affine::IDENTITY, over, paint);
    }
    sink.pop_mask();
}

/// Several gradients filling each of: a sharp box on whole pixels, one
/// between them, turned and round ones, a circle and a path. They are of
/// each kind, some seen through others, and the last box's lowest is
/// between two circles, which not every backend can draw its own way. All
/// within 160 by 120 pixels.
pub fn several_gradients(sink: &mut impl Sink) {
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgb8(80, 160, 255);
    let green = Color::from_rgb8(120, 220, 160);
    let place = PlacedGradient::new;
    let down = Gradient::new_linear((0.0, -16.0), (0.0, 16.0))
        .with_stops([Color::BLACK.with_alpha(0.0), Color::BLACK]);
    let across = Gradient::new_linear((-20.0, 0.0), (20.0, 0.0))
        .with_stops([Color::WHITE, orange]);
    let spot = Gradient::new_radial((0.0, 0.0), 14.0)
        .with_stops([blue, blue.with_alpha(0.0)]);
    let turn =
        Gradient::new_sweep((0.0, 0.0), 0.0, std::f32::consts::TAU)
            .with_stops([orange, blue, green, orange]);
    let cone = Gradient::new_two_point_radial(
        (0.0, 0.0),
        4.0,
        (8.0, 0.0),
        30.0,
    )
    .with_stops([Color::WHITE, green]);
    let id = Affine::IDENTITY;
    let square = [place(down.clone(), id), place(across, id)];
    let mut spots = vec![
        place(spot.clone(), Affine::translate((-8.0, 0.0))),
        place(spot, Affine::scale_non_uniform(1.4, 0.8)),
        place(down.clone(), Affine::rotate(0.6)),
    ];
    PlacedGradient::lay_over(&mut spots, green);
    let turned = [place(down.clone(), id), place(turn, id)];
    let coned = [place(down, id), place(cone, id)];
    let outline = Stroke::new(2.0);
    let filled = |gradients| Paint {
        fill: Some(Fill::Gradients(gradients)),
        stroke: None,
    };
    let outlined = |gradients| Paint {
        stroke: Some(StrokePaint {
            style: &outline,
            color: Color::WHITE,
        }),
        ..filled(gradients)
    };
    let at = |x: f64, y: f64| Affine::translate((x, y));
    let rect = Rect::new(-20.0, -16.0, 20.0, 16.0);
    let sharp = RoundedBox::sharp(rect);
    let round = RoundedBox::new(rect, (12.0, 4.0, 0.0, 8.0));
    sink.rect(at(26.0, 22.0), sharp, filled(&square));
    sink.rect(at(76.4, 22.3), sharp, filled(&spots));
    sink.rect(at(130.0, 24.0), round, outlined(&spots));
    sink.rect(
        at(28.0, 84.0) * Affine::rotate(0.4),
        round,
        filled(&turned),
    );
    sink.circle(
        at(78.0, 62.0),
        Circle::new(Point::ZERO, 15.0),
        outlined(&turned),
    );
    let mut leaf = BezPath::new();
    leaf.move_to((-20.0, 0.0));
    leaf.quad_to((0.0, -24.0), (20.0, 0.0));
    leaf.quad_to((0.0, 24.0), (-20.0, 0.0));
    sink.path(at(78.0, 98.0), &Arc::new(leaf), filled(&square));
    sink.rect(at(130.0, 84.0), round, filled(&coned));
}

/// The gradients CSS makes that stops from 0 to 1 don't cover, a box of
/// each: circles that start away from their centre, repeating and not;
/// turns of part of a circle and past a whole one; two colours in one
/// place, no pixel's centre just between them; and an ellipse too tall for
/// its height to matter. All within 160
/// by 120 pixels.
pub fn css_gradients(sink: &mut impl Sink) {
    use std::f32::consts::TAU;

    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgb8(80, 160, 255);
    let two = [orange, blue];
    let edge =
        [(0.0, orange), (0.5, orange), (0.5, blue), (1.0, blue)];
    let centre = (0.0, 0.0);
    let ring = |from, to| {
        Gradient::new_two_point_radial(centre, from, centre, to)
    };
    let turn = |from, to| Gradient::new_sweep(centre, from, to);
    let repeat = Extend::Repeat;
    let id = Affine::IDENTITY;
    let up = Affine::rotate(-FRAC_PI_2);
    let tall = Affine::scale_non_uniform(1.0, 1e6);
    let gradients = [
        (ring(6.0, 15.0).with_stops(two), id),
        (ring(6.0, 13.0).with_stops(two).with_extend(repeat), id),
        (ring(4.0, 16.0).with_stops(edge), id),
        (ring(0.0, 14.0).with_stops(two), tall),
        (turn(0.0, TAU).with_stops(two), up),
        (turn(TAU * 0.2, TAU * 0.7).with_stops(two), up),
        (turn(-TAU * 0.2, TAU * 1.3).with_stops(two), up),
        (
            turn(0.0, TAU / 2.0).with_stops(edge).with_extend(repeat),
            up,
        ),
        (
            turn(TAU * 0.4, TAU * 0.6)
                .with_stops(two)
                .with_extend(repeat),
            up,
        ),
        (
            Gradient::new_linear((-3.1, 0.0), (4.4, 0.0))
                .with_stops(edge)
                .with_extend(repeat),
            id,
        ),
        (
            Gradient::new_linear((-3.1, 0.0), (4.4, 0.0))
                .with_stops(edge),
            Affine::rotate(0.5),
        ),
    ];
    let shape =
        RoundedBox::sharp(Rect::new(-17.0, -17.0, 17.0, 17.0));
    for (index, (gradient, transform)) in gradients.iter().enumerate()
    {
        let (row, column) = ((index / 4) as f64, (index % 4) as f64);
        let at = Affine::translate((
            20.0 + 38.0 * column,
            20.0 + 38.0 * row,
        ));
        let fill = Fill::Gradient {
            gradient,
            transform: *transform,
        };
        let paint = Paint {
            fill: Some(fill),
            stroke: None,
        };
        sink.rect(at, shape, paint);
    }
}

/// Fills shapes with an opaque blue gradient over a green one, their edges
/// covering pixels in part: a round box over `area`, and in it a turned
/// box, a circle and a path, on blue. Each shape cuts both as one, so none
/// of the green shows, not even along the edges.
pub fn stacked_gradients(sink: &mut impl Sink, area: Rect) {
    let flat = |color: Color| {
        let gradient = Gradient::new_linear((0.0, 0.0), (1.0, 0.0))
            .with_stops([color, color]);
        PlacedGradient::new(gradient, Affine::IDENTITY)
    };
    let green = flat(Color::from_rgb8(0, 255, 0));
    let blue = flat(Color::from_rgb8(0, 0, 255));
    let gradients = [blue, green];
    let paint = Paint {
        fill: Some(Fill::Gradients(&gradients)),
        stroke: None,
    };
    let id = Affine::IDENTITY;
    sink.rect(id, RoundedBox::new(area, 20.0), paint);
    let centre = area.center().to_vec2();
    let small = Rect::new(-10.0, -8.0, 10.0, 8.0);
    let left = Affine::translate(centre - Vec2::new(24.0, 0.0));
    sink.rect(
        left * Affine::rotate(0.4),
        RoundedBox::sharp(small),
        paint,
    );
    let above = Affine::translate(centre - Vec2::new(0.0, 16.0));
    sink.circle(above, Circle::new(Point::ZERO, 9.3), paint);
    let right = Affine::translate(centre + Vec2::new(24.0, 0.0));
    let ellipse = Ellipse::new(Point::ZERO, (10.0, 7.0), 0.3);
    sink.path(right, &Arc::new(ellipse.to_path(0.1)), paint);
}
