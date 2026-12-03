//! Texts as glyph runs: the outline behind the fill, each glyph painted
//! with the colour, opacity and transform of the selections covering it.

use kurbo::{Affine, Join, Stroke, Vec2};
use scenery_render::{
    Glyph, GlyphRun, GlyphStyle, GlyphTransform, Sink,
};
use scenery_text::TextAlign;

use crate::{Text, Transform};

/// A text's frame: `base` then its node's transform, multiplied step by
/// step as `motiongfx_2d` does, so frames match to the last bit.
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
    /// The letters, in the fill colour of the latest selection covering
    /// each.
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
        && text.stroke.components[3] > 0.0)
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
        let color = match (layer, covering.iter().max()) {
            (Layer::Outline, _) => text.stroke,
            (Layer::Fill, Some(&latest)) => {
                text.selection_at(latest).0.fill
            }
            (Layer::Fill, None) => text.fill,
        };
        let selected: f64 = covering
            .iter()
            .map(|&at| {
                text.selection_at(at).0.opacity.clamp(0.0, 1.0)
            })
            .product();
        let color = color.with_alpha(
            color.components[3] * (opacity * selected) as f32,
        );
        glyphs[span.glyphs.clone()]
            .iter()
            .filter(move |_| color.components[3] > 0.0)
            .map(move |glyph| {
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
        let turn = Affine::rotate(-selection.transform.rotation)
            * Affine::scale(selection.transform.scale);
        let moved_to = centre.to_vec2()
            + Vec2::new(
                selection.transform.position.x,
                -selection.transform.position.y,
            );
        *position = (Affine::translate(moved_to)
            * turn
            * Affine::translate(-centre.to_vec2()))
            * *position;
        *linear = turn * *linear;
    }
    if let Some((position, linear)) = moved {
        painted.x = position.x as f32;
        painted.y = position.y as f32;
        painted.transform = GlyphTransform::from_affine(linear);
    }
}
