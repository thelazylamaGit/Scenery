#![cfg(feature = "math")]

use kurbo::Affine;
use motiongfx::prelude::{ease, ms};
use scenery_motiongfx::canvas::{
    Painter,
    colors::{BLUE, YELLOW},
    prelude::*,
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
    scene.defaults(ms(900), ease::linear);
    let eq = scene.add(Math::latex(r"1 + 2 + \cdots + n"));
    let mut movie = scene.compile([
        eq.append(r" = \frac{n(n+1)}{2}"),
        eq.replace_all("n", "100"),
        eq.replace_all("100", "n"),
    ]);
    // Reflow occupies two thirds of the edit.
    let middle = frame(&mut movie, 1200);
    let sum = frame(&mut movie, 900);
    let expanded = frame(&mut movie, 1800);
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
    assert_eq!(sum, frame(&mut movie, 2700));
    assert_eq!(middle, frame(&mut movie, 1200));
    assert_eq!(sum, frame(&mut movie, 900));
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

#[test]
fn replacement_fades_out_early_then_reveals_after_reflow() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("n+n"));
    let mut movie = scene.compile([eq
        .replace_all("n", "100")
        .over(ms(900))
        .ease(ease::linear)]);
    let visible = |movie: &mut CompiledScene, time| {
        frame(movie, time)
            .glyphs
            .into_iter()
            .map(|(_, g)| g.color.components[3])
            .collect::<Vec<_>>()
    };
    let mut early = visible(&mut movie, 100);
    early.sort_by(f32::total_cmp);
    assert_eq!(early, [0.5, 0.5, 1.]);
    for t in [200, 450, 600] {
        assert_eq!(visible(&mut movie, t), [1.]);
    }
    let late = visible(&mut movie, 750);
    assert_eq!(late.iter().filter(|&&a| a == 0.5).count(), 6);
    assert_eq!(visible(&mut movie, 900), [1.; 7]);
    assert_eq!(visible(&mut movie, 450), [1.]);
}

#[test]
fn instant_set_preserves_selection_identity_and_accepts_a_followup_edit()
 {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("x+y").color("x", YELLOW));
    let mut movie = scene.compile([
        wait(ms(100)),
        eq.set_latex("y+x+z"),
        wait(ms(100)),
        eq.replace("z", "100").over(ms(900)),
    ]);
    let new = frame(&mut movie, 100);
    assert_eq!(new.glyphs.len(), 5);
    assert_eq!(new.glyphs[2].1.color, YELLOW);
    assert_eq!(frame(&mut movie, 1100).glyphs[2].1.color, YELLOW);
    assert_eq!(frame(&mut movie, 99).glyphs[0].1.color, YELLOW);
    assert_eq!(frame(&mut movie, 100), new);
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("x"));
    assert!(scene.try_compile([eq.set_latex(r"\unknown")]).is_err());
}

trait ScaleEdits {
    fn replace_scaled(self) -> Animation;
}
impl ScaleEdits for Handle<Math> {
    fn replace_scaled(self) -> Animation {
        self.replace_with("x", "y", |edit| {
            chain([
                edit.outgoing().scale().to(0.).over(ms(100)),
                wait(ms(50)),
                edit.reflow().over(ms(100)),
                edit.incoming().scale().from(0.).over(ms(200)),
            ])
        })
    }
}

#[test]
fn external_presets_can_scale_terms_without_fading() {
    let mut scene = Scene::new();
    scene.defaults(ms(1000), ease::linear);
    let eq = scene.add(Math::latex("x"));
    let mut movie = scene.compile([
        eq.replace_scaled(),
        eq.append("+z").over(ms(100)),
    ]);
    let first = frame(&mut movie, 0);
    let half = frame(&mut movie, 50);
    assert_eq!(half.glyphs.len(), 1);
    assert_eq!(half.glyphs[0].1.color.components[3], 1.);
    assert_eq!(
        half.glyphs[0].0.as_coeffs()[0] * 2.,
        first.glyphs[0].0.as_coeffs()[0]
    );
    assert_eq!(frame(&mut movie, 125), Frame::default());
    let incoming = frame(&mut movie, 350);
    assert_eq!(incoming.glyphs.len(), 1);
    assert_eq!(
        incoming.glyphs[0].0.as_coeffs()[0],
        half.glyphs[0].0.as_coeffs()[0]
    );
    assert_eq!(frame(&mut movie, 550).glyphs.len(), 3);
    assert_eq!(frame(&mut movie, 50), half);
}

#[test]
fn morph_moves_the_departing_operator_towards_its_replacement() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("a+b=c"));
    let mut movie = scene.compile([eq
        .morph_to("a=c-b")
        .over(ms(1000))
        .ease(ease::linear)
        .back()
        .over(ms(1000))
        .ease(ease::linear)]);
    let start = frame(&mut movie, 0);
    let middle = frame(&mut movie, 500);
    let plus = start.glyphs[1];
    let moved = middle
        .glyphs
        .iter()
        .find(|(_, g)| g.id == plus.1.id)
        .unwrap();
    assert!(moved.0.as_coeffs()[4] > plus.0.as_coeffs()[4]);
    assert_eq!(moved.1.color.components[3], 0.5);
    assert_eq!(frame(&mut movie, 1500), middle);
    assert_eq!(frame(&mut movie, 2000), start);
}

fn crossfade(edit: Replacement) -> Animation {
    all([
        edit.outgoing().fade_out(),
        edit.reflow(),
        edit.incoming().fade_in(),
    ])
}

#[test]
fn reusable_custom_presets_inherit_timing_and_keep_independent_state()
{
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("x+x"));
    let replace = eq
        .replace_all_with("x", "y", crossfade)
        .over(ms(200))
        .ease(ease::linear);
    let mut movie = scene.compile([
        replace.clone(),
        eq.set_latex("x+x"),
        replace,
    ]);
    let first = frame(&mut movie, 50);
    assert_eq!(first.glyphs.len(), 5);
    let alpha = first
        .glyphs
        .iter()
        .map(|(_, g)| g.color.components[3])
        .collect::<Vec<_>>();
    assert_eq!(alpha, [0.25, 1., 0.25, 0.75, 0.75]);
    assert_eq!(first, frame(&mut movie, 250));
    assert_eq!(first, frame(&mut movie, 50));
}

#[test]
fn custom_morph_can_keep_the_old_operator_stationary() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex("a+b=c"));
    let mut movie = scene.compile([
        eq.morph_to_with("a=c-b", |edit| {
            all([
                edit.reflow(),
                edit.outgoing().fade_out(),
                edit.incoming().fade_in(),
            ])
        })
        .over(ms(1000)),
        eq.append_with("+z", |edit| {
            chain([
                edit.reflow().over(ms(200)),
                edit.incoming().fade_in().over(ms(100)),
            ])
        }),
    ]);
    let start = frame(&mut movie, 0);
    let middle = frame(&mut movie, 500);
    let plus = start.glyphs[1];
    let moved = middle
        .glyphs
        .iter()
        .find(|(_, g)| g.id == plus.1.id)
        .unwrap();
    assert_eq!(moved.0, plus.0);
    assert_eq!(frame(&mut movie, 1150).glyphs.len(), 5);
    assert_eq!(frame(&mut movie, 1300).glyphs.len(), 7);
}

#[test]
fn moving_a_part_keeps_the_equations_animated_fill() {
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let eq = scene.add(Math::latex(["a", "+", "b"]).fill(BLUE));
    let mut movie = scene.compile([all([
        eq.part(0).position_y().to(10.),
        eq.fill().to(YELLOW),
    ])]);
    for time in [100, 0, 50] {
        let f = frame(&mut movie, time);
        assert_eq!(f.glyphs.len(), 3);
        assert!(
            f.glyphs.iter().all(|(_, g)| g.color == movie[eq].fill)
        );
    }
}

#[test]
fn delayed_selection_fill_starts_from_the_inherited_colour() {
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let eq = scene.add(Math::latex(["a", "+", "b"]).fill(BLUE));
    let mut movie = scene
        .compile([eq.fill().to(YELLOW), eq.part(0).fill().to(BLUE)]);
    for time in [50, 100, 200, 50] {
        let f = frame(&mut movie, time);
        let expected =
            if time == 200 { BLUE } else { movie[eq].fill };
        assert_eq!(
            f.glyphs[0].1.color.to_rgba8(),
            expected.to_rgba8(),
            "{time}"
        );
    }
}

#[test]
fn bound_part_can_drive_its_own_title_without_an_inheritance_cycle() {
    let mut scene = Scene::new();
    let eq = scene.add(Math::latex(["a", "+", "b"]).fill(BLUE));
    let part = eq.part(0);
    let color = scenery_motiongfx::signal(YELLOW);
    scene.bind(eq.fill(), part.fill(), std::convert::identity);
    scene.bind(part.fill(), &color, std::convert::identity);
    let mut movie = scene.compile([]);
    movie.sample(ms(0));
    assert_eq!(movie[eq.fill()], YELLOW);
}
