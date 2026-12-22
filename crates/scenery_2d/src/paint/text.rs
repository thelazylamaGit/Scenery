//! Texts as glyph runs: the outline behind the fill, each glyph painted
//! with the colour, opacity and transform of the selections covering it.

use kurbo::{Affine, Join, Stroke};
use scenery_render::{
    Glyph, GlyphMethod, GlyphRun, GlyphStyle, GlyphTransform, Sink,
};
use scenery_text::TextAlign;

use crate::{Text, Transform};

/// A text's frame: `base` then its node's transform, multiplied step by
/// step as paths are (see `path::frame`).
#[inline]
fn frame(base: Affine, local: &Transform) -> Affine {
    base * Affine::translate((local.position.x, -local.position.y))
        * Affine::rotate(-local.rotation)
        * Affine::scale(local.scale)
}

/// How far left of the node's position the block starts.
fn anchor(align: TextAlign, width: f64) -> f64 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => width / 2.0,
        TextAlign::Right => width,
    }
}

/// Which of a text's two glyph runs is being painted.
#[derive(Clone, Copy)]
enum Layer {
    /// The outline, behind the fill, in the text's stroke colour.
    Outline,
    /// The letters, including explicit selection colours.
    Fill,
}

pub(super) fn text(
    sink: &mut impl Sink,
    text: &Text,
    base: Affine,
    local: &Transform,
    opacity: f64,
) {
    if local.scale == 0.0 || opacity <= 0.0 {
        return;
    }
    #[cfg(feature = "math")]
    if let Some(math) = &text.math {
        return math.paint(sink, text, frame(base, local), opacity);
    }
    let Some(layout) = text.prepared() else {
        return;
    };
    let transform = frame(base, local)
        * Affine::translate((
            -anchor(text.layout.align, layout.size.width),
            0.0,
        ));
    let opacity = opacity.clamp(0.0, 1.0);
    let outline = (text.stroke_width > 0.0
        && text.stroke_color.components[3] > 0.0)
        .then(|| {
            Stroke::new(text.stroke_width).with_join(Join::Round)
        });
    let mut paint = |pass, style| {
        for (index, run) in layout.runs.iter().enumerate() {
            layer(
                sink,
                GlyphRun {
                    transform,
                    font: &run.font,
                    font_size: run.font_size,
                    normalized_coords: &run.normalized_coords,
                    style,
                    method: GlyphMethod::Vector,
                },
                text,
                (index, &run.glyphs),
                pass,
                opacity,
            );
        }
    };
    if let Some(outline) = &outline {
        paint(Layer::Outline, GlyphStyle::Stroke(outline));
    }
    paint(Layer::Fill, GlyphStyle::Fill);
}

/// Sends one layout run with its selection spans, unless all are invisible.
#[inline]
fn layer(
    sink: &mut impl Sink,
    run: GlyphRun<'_>,
    text: &Text,
    (index, glyphs): (usize, &[scenery_text::Glyph]),
    layer: Layer,
    opacity: f64,
) {
    if text
        .selections()
        .iter()
        .all(|selection| selection.transform == Transform::IDENTITY)
    {
        layer_with(
            sink,
            run,
            text,
            (index, glyphs),
            layer,
            opacity,
            |glyph, _| glyph,
        );
    } else {
        layer_with(
            sink,
            run,
            text,
            (index, glyphs),
            layer,
            opacity,
            |mut glyph, covering| {
                transform_glyph(&mut glyph, text, covering);
                glyph
            },
        );
    }
}

fn layer_with(
    sink: &mut impl Sink,
    run: GlyphRun<'_>,
    text: &Text,
    (index, glyphs): (usize, &[scenery_text::Glyph]),
    layer: Layer,
    opacity: f64,
    map: impl Fn(Glyph, &[u32]) -> Glyph + Copy,
) {
    let painted = text.spans(index).iter().flat_map(|span| {
        let covering = text.covering(span);
        let mut color = text.fill;
        let mut latest = 0;
        let mut selected = 1.;
        for &index in covering {
            text.selections()[index as usize].apply_paint(
                &mut latest,
                &mut color,
                &mut selected,
            );
        }
        if matches!(layer, Layer::Outline) {
            color = text.stroke_color;
        }
        let color = color.with_alpha(
            color.components[3] * (opacity * selected) as f32,
        );
        // Every glyph in a span shares the same opacity.
        let visible = if color.components[3] > 0.0 {
            &glyphs[span.glyphs.clone()]
        } else {
            &[]
        };
        visible.iter().map(move |glyph| {
            let painted =
                Glyph::new(glyph.id, glyph.x, glyph.y, color);
            map(painted, covering)
        })
    });
    if painted.clone().next().is_some() {
        sink.glyphs(run, painted);
    }
}

/// Applies selections from the shortest outwards, about their own centres.
fn transform_glyph(
    painted: &mut Glyph,
    text: &Text,
    covering: &[u32],
) {
    // The shortest selection moves first, then each longer one around it.
    let mut moved = None;
    for &at in covering.iter().rev() {
        let (selection, centre) = text.selection_at(at);
        let (Some(centre), true) =
            (centre, selection.transform != Transform::IDENTITY)
        else {
            continue;
        };
        let (position, linear) = moved.get_or_insert((
            kurbo::Point::new(painted.x.into(), painted.y.into()),
            Affine::IDENTITY,
        ));
        let (movement, turn) = selection.movement(centre);
        *position = movement * *position;
        *linear = turn * *linear;
    }
    if let Some((position, linear)) = moved {
        painted.x = position.x as f32;
        painted.y = position.y as f32;
        painted.transform = GlyphTransform::from_affine(linear);
    }
}
