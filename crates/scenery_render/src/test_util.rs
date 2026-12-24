//! A frame with one of every kind of item, for backend crates' tests
//! (feature `test-util`).

use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Circle, Line, PathEl, Point, Rect, Stroke,
};
use peniko::{Color, FontData, Gradient};

use crate::{
    Feather, Fill, Glyph, GlyphMethod, GlyphRun, GlyphStyle,
    GlyphTransform, Mask, Paint, RoundedBox, Shadow, Sink,
    StrokePaint,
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
