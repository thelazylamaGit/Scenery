use kurbo::Affine;
use peniko::Color;
use scenery_math::{Geometry, MathStyle, PreparedMath, layout};
use scenery_render::{
    Glyph, GlyphMethod, GlyphRun, GlyphStyle, Paint, RoundedBox, Sink,
};
use scenery_render_vello_cpu::Renderer;

fn display(src: &str) -> PreparedMath {
    layout(src, 48.0, MathStyle::Display).unwrap()
}

#[test]
fn selects_whole_terms_across_runs() {
    for (source, expected) in
        [("a^2 + b^2 = c^2", [3, 4]), ("a^2 = c^2 - b^2", [6, 7])]
    {
        let eq = display(source);
        let i = source.find("b^2").unwrap();
        assert_eq!(eq.select(i..i + 3), expected);
        assert_eq!(eq.select(i + 2..i + 3), [expected[1]]);
        assert_eq!(
            eq.select(0..source.len()),
            (0..8).collect::<Vec<_>>()
        );
    }
}

#[test]
fn repeated_variables_are_distinct_and_the_bar_belongs_to_the_fraction()
 {
    let src = r"1 + 2 + \cdots + n = \frac{n(n+1)}{2}";
    let eq = display(src);
    let vars: Vec<_> = src
        .match_indices('n')
        .map(|(i, _)| eq.select(i..i + 1))
        .collect();
    assert_eq!(vars, [vec![6], vec![8], vec![10]]);
    assert_eq!(eq.select(27..33), (8..14).collect::<Vec<_>>());
    assert_eq!(eq.select(21..37), (8..16).collect::<Vec<_>>());
    assert!(matches!(
        eq.items.last().unwrap().geometry,
        Geometry::Rect(_)
    ));
    let expanded = display(&src.replace('n', "100"));
    assert!(expanded.width > eq.width);
    for (i, _) in expanded.source.match_indices("100") {
        assert_eq!(expanded.select(i..i + 3).len(), 3);
    }
}

#[test]
fn nested_fraction_owns_only_its_own_rule_and_contents() {
    let src = r"\frac{a}{\frac{b}{c}}";
    let eq = display(src);
    let inner = src.rfind(r"\frac").unwrap();
    assert_eq!(eq.select(inner..src.len() - 1), [1, 2, 3]);
    assert_eq!(eq.select(0..src.len()), [0, 1, 2, 3, 4]);
}

#[test]
fn arrow_accent_keeps_the_base_selectable() {
    let src = r"\overrightarrow{CD}";
    let eq = display(src);
    let start = src.find("CD").unwrap();
    assert!(eq.ascent > display("CD").ascent);
    assert_eq!(eq.select(start..start + 2).len(), 2);
    assert!(eq.select(0..src.len()).len() > 2);
}

#[test]
fn utf8_selections_and_malformed_input() {
    let eq = display("α + x");
    assert!(eq.select(0..1).is_empty());
    assert_eq!(eq.select(0..2), [0]);
    for src in [r"\frac{a}{", r"\unknowncommand{x}"] {
        let error = layout(src, 48., MathStyle::Display).unwrap_err();
        assert!(src.get(error.source.unwrap()).is_some());
    }
    for size in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(layout("x", size, MathStyle::Inline).is_err());
    }
}

#[test]
fn inline_fractions_share_the_font_and_keep_their_descent() {
    let src = r"\frac{a}{b}";
    let block = display(src);
    let inline = layout(src, 48., MathStyle::Inline).unwrap();
    assert_eq!(inline.font.data.id(), block.font.data.id());
    assert!(inline.descent > 0. && inline.ascent > 0.);
    assert!(
        inline.ascent + inline.descent < block.ascent + block.descent
    );
    assert!(inline.ink.y0 < 0. && inline.ink.y1 > 0.);
}

#[test]
fn colours_do_not_change_selectable_glyph_positions() {
    let eq = display(r"\textcolor{red}{x^2}");
    let plain = display("x^2");
    assert_eq!(eq.ink, plain.ink);
    assert!(
        eq.items
            .iter()
            .all(|item| item.color
                == Some(Color::from_rgb8(255, 0, 0)))
    );
    assert_eq!(eq.select(16..19), [0, 1]);
}

// Exercise the renderer boundary without pulling a renderer into the library.
fn paint(eq: &PreparedMath, sink: &mut impl Sink) {
    let transform = Affine::translate((12., 76.));
    for item in &eq.items {
        let color = item.color.unwrap_or(Color::BLACK);
        let paint = Paint {
            fill: Some(color.into()),
            stroke: None,
        };
        match &item.geometry {
            Geometry::Run { size, glyphs } => sink.glyphs(
                GlyphRun {
                    transform,
                    font: &eq.font,
                    font_size: *size,
                    normalized_coords: &[],
                    style: GlyphStyle::Fill,
                    method: GlyphMethod::Vector,
                },
                glyphs
                    .iter()
                    .map(|g| Glyph::new(g.id, g.x, g.y, color)),
            ),
            Geometry::Rect(r) => {
                sink.rect(transform, RoundedBox::sharp(*r), paint)
            }
            Geometry::Path(p) => sink.path(transform, p, paint),
        }
    }
}

#[test]
fn prepared_geometry_draws_through_the_cpu_sink() {
    let mut renderer = Renderer::new(1024, 160);
    let mut pixels = vec![0; 1024 * 160 * 4];
    for src in [
        "a^2 + b^2 = c^2",
        "a^2 = c^2 - b^2",
        r"1 + 2 + \cdots + n",
        r"1 + 2 + \cdots + n = \frac{n(n+1)}{2}",
        r"1 + 2 + \cdots + 100 = \frac{100(100+1)}{2}",
        r"\cancel{x}",
        r"\begin{pmatrix}a&b\\c&d\end{pmatrix}",
    ] {
        renderer.reset();
        let eq = display(src);
        paint(&eq, &mut renderer);
        renderer.render(Color::WHITE, &mut pixels);
        let dark = |row: &[u8]| row.iter().any(|&b| b < 180);
        assert!(dark(&pixels[..76 * 1024 * 4]), "{src}");
        if src.contains("frac") {
            assert!(dark(&pixels[76 * 1024 * 4..]), "{src}");
        }
    }
}
