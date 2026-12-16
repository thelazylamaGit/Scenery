#![cfg(feature = "math")]

use kurbo::Affine;
use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::{
    Painter, colors::YELLOW, prelude::*,
};
use scenery_render::{DisplayList, Glyph, Item, View};

#[derive(Debug, PartialEq, Default)]
struct Frame {
    glyphs: Vec<(Affine, Glyph)>,
    bars: Vec<f64>,
}
fn frame(scene: &mut CompiledScene, time: u64) -> Frame {
    scene.sample(ms(time));
    let mut list = DisplayList::new();
    let size = Size::new(1200., 600.);
    Painter::default().paint(
        scene,
        View {
            viewport: size,
            canvas: size,
            scale_factor: 1.,
        },
        &mut list,
    );
    let mut result = Frame::default();
    for item in list.items() {
        match item {
            Item::Glyphs { run, glyphs } => result
                .glyphs
                .extend(glyphs.iter().map(|g| (run.transform, *g))),
            Item::Rect {
                shape, transform, ..
            } => result
                .bars
                .push(shape.width() * transform.as_coeffs()[0]),
            _ => {}
        }
    }
    result
}
#[test]
fn term_and_exponent_move_together_and_keep_the_shared_selection() {
    let mut scene = Scene::new();
    scene.defaults(ms(1000), ease::linear);
    let eq = scene.add(
        Math::latex(["a^2", "+", "b^2", "=", "c^2"])
            .color("b^2", YELLOW),
    );
    let mut movie = scene.compile([all([
        eq.morph_to(["a^2", "=", "c^2", "-", "b^2"]),
        eq.part(2).position_y().to(10.),
    ])]);
    assert_eq!(movie[eq].selections().len(), 1);
    let yellow = |f: &Frame| {
        f.glyphs
            .iter()
            .filter(|(_, g)| g.color == YELLOW)
            .map(|(t, g)| *t * Point::new(g.x.into(), g.y.into()))
            .collect::<Vec<_>>()
    };
    let mid = frame(&mut movie, 500);
    assert_eq!(mid.glyphs.len(), 9);
    let a = yellow(&frame(&mut movie, 0));
    let b = yellow(&frame(&mut movie, 1000));
    let m = yellow(&mid);
    assert_eq!((a.len(), b.len(), m.len()), (2, 2, 2));
    for i in 0..2 {
        assert!(a[i].x < b[i].x);
        assert!(a[i].lerp(b[i], 0.5).distance(m[i]) < 0.001);
    }
    assert_eq!(mid, frame(&mut movie, 500));
}
#[test]
fn automatic_matching_preserves_the_correct_exponent() {
    let mut scene = Scene::new();
    let eq = scene
        .add(Math::latex("a^2 + b^2 = c^2").color("b^2", YELLOW));
    let mut movie = scene
        .compile([eq.morph_to("a^2 = c^2 - b^2").over(ms(1000))]);
    let end = frame(&mut movie, 1000);
    let yellow: Vec<_> = end
        .glyphs
        .iter()
        .enumerate()
        .filter_map(|(i, (_, g))| (g.color == YELLOW).then_some(i))
        .collect();
    assert_eq!(yellow, [6, 7]);
}
#[test]
fn replacements_reflow_the_rule_and_seek_in_either_direction() {
    let mut scene = Scene::new();
    scene.defaults(ms(1000), ease::linear);
    let eq = scene.add(Math::latex(r"1 + 2 + \cdots + n"));
    let mut movie = scene.compile([
        eq.append(r" = \frac{n(n+1)}{2}"),
        eq.replace_all("n", "100"),
        eq.replace_all("100", "n"),
    ]);
    let middle = frame(&mut movie, 1500);
    let sum = frame(&mut movie, 1000);
    let expanded = frame(&mut movie, 2000);
    assert_eq!(
        movie[eq].math.as_ref().unwrap().source().as_ref(),
        r"1 + 2 + \cdots + 100 = \frac{100(100+1)}{2}"
    );
    assert_eq!(expanded.glyphs.len(), sum.glyphs.len() + 6);
    assert_eq!(middle.bars.len(), 1);
    assert!(expanded.bars[0] > sum.bars[0]);
    assert!(
        (middle.bars[0] - (expanded.bars[0] + sum.bars[0]) / 2.)
            .abs()
            < 0.001
    );
    assert_eq!(sum, frame(&mut movie, 3000));
    assert_eq!(middle, frame(&mut movie, 1500));
    assert_eq!(sum, frame(&mut movie, 1000));
}
#[test]
fn commands_are_safe_and_failed_edits_report_the_call_site() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex(r"\sin n + n"));
    let mut movie =
        scene.compile([eq.replace("n", "z").over(ms(100))]);
    movie.sample(ms(100));
    assert_eq!(
        movie[eq].math.as_ref().unwrap().source().as_ref(),
        r"\sin z + n"
    );
    for suffix in [r"\unknowncommand", r"\frac{x}{"] {
        let mut scene = Scene::new();
        let eq = scene.add(Math::latex("x"));
        let Err(error) = scene.try_compile([eq.append(suffix)])
        else {
            panic!("expected failed edit")
        };
        let message = error.to_string();
        assert!(
            message.contains("canvas_math.rs")
                && message.contains("LaTeX"),
            "{message}"
        );
    }
}

#[test]
fn replacing_the_first_duplicate_keeps_the_second_selected() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("n+n"));
    let mut movie = scene.compile([
        eq.select_nth("n", 1).fill().set(YELLOW),
        eq.replace("n", "100").over(ms(1000)),
    ]);
    let end = frame(&mut movie, 1000);
    assert_eq!(end.glyphs.last().unwrap().1.color, YELLOW);
}

#[test]
fn back_traverses_the_prepared_transition_in_reverse() {
    let mut scene = Scene::new();
    scene.defaults(ms(1000), ease::linear);
    let eq = scene.add(Math::latex("x"));
    let mut movie = scene.compile([eq.append("+y").back()]);
    assert_eq!(frame(&mut movie, 500), frame(&mut movie, 1500));
    assert_eq!(frame(&mut movie, 0), frame(&mut movie, 2000));
}

#[test]
fn selecting_a_fraction_scales_and_fades_the_rule_with_its_glyphs() {
    let mut scene = Scene::new();
    scene.defaults(ms(1000), ease::linear);
    let fraction = r"\frac{x}{y}";
    let eq = scene.add(Math::latex(fraction));
    let term = eq.select(fraction);
    let mut movie =
        scene.compile([term.scale().to(2.), term.opacity().to(0.)]);
    let before = frame(&mut movie, 0);
    assert_eq!(before.glyphs.len(), 2);
    let scaled = frame(&mut movie, 1000);
    assert_eq!(scaled.bars[0], 2. * before.bars[0]);
    assert_eq!(frame(&mut movie, 2000), Frame::default());
    assert_eq!(before, frame(&mut movie, 0));
}
