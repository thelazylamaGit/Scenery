//! Expressions as inputs: what they read, and that they paint what
//! closures do.
#![cfg(feature = "expr")]
mod support;

use std::f64::consts::{FRAC_PI_3, PI};
use std::sync::Arc;

use motiongfx::prelude::{ease, ms, s};
use scenery_expr::{InputId, Type};
use scenery_motiongfx::canvas::prelude::*;
use scenery_motiongfx::expr::{
    Expr, InputError, format, lerp, select, vector,
};
use scenery_motiongfx::{BindingError, CompileError};
use support::{INK, RED, SCALE, assert_same_frames, with_closures};

fn with_expressions() -> CompiledScene {
    let mut scene = Scene::new();
    let signal = signal(3.0);
    let radius = &signal.expr();
    let area = PI * radius * radius;
    let text_style = TextStyle::new()
        .font_size(32.0)
        .align(TextAlign::Center)
        .tabular_numbers(true);

    scene.add(Circle::new(radius * SCALE).fill(RED));
    scene.add(
        Line::new((0.0, 0.0), vector(radius * SCALE, 0.0))
            .line_dash([20.0, 20.0])
            .start_tip(Tip::rounded_triangle(24.0, FRAC_PI_3, 2.0))
            .end_tip(Tip::rounded_triangle(24.0, FRAC_PI_3, 2.0))
            .end_offset(8.0)
            .stroke(INK, 8.0),
    );
    scene.add(
        Text::new(format("r = {:.2}", [radius.clone()]))
            .style(&text_style)
            .position(vector(radius * SCALE / 2.0, -20.0))
            .fill(INK),
    );
    scene.add(
        Text::new(format("A = {:.2}", [area]))
            .style(&text_style)
            .position(vector(0.0, -radius * SCALE - 20.0))
            .fill(RED),
    );

    scene.defaults(s(2), ease::cubic::ease_in_out);
    scene.compile([
        signal.to(4.0),
        wait(ms(100)),
        signal.to(3.0),
        wait(s(1)),
    ])
}

#[test]
fn expressions_paint_the_same_frames_as_closures() {
    assert_same_frames(with_expressions(), with_closures());
}

#[test]
fn expressions_read_every_kind_of_source() {
    let mut scene = Scene::new();
    let x = signal(0.0);
    let on = Signal::discrete(false);
    let tint = signal(RED);
    let name = Signal::<Arc<str>>::discrete("a".into());
    let place = signal(Point::new(1.0, 2.0));

    let doubled = scene.expr(x.map(|x| x * 2.0));
    let seconds =
        scene.expr(computed(scene.time(), |time| time.as_secs_f64()));
    let first = scene.add(Circle::new(doubled + seconds));
    // Follows a property that itself follows an expression.
    let edge = scene.expr(first.radius());
    let second = scene.add(
        Circle::new(select(on.expr(), edge, 1.0))
            .position(place.expr() * 2.0)
            .fill(lerp(tint.expr(), tint.expr(), 0.5)),
    );
    let label =
        scene.add(Text::new(select(on.expr(), name.expr(), "off")));

    let mut compiled = scene.compile([all([
        x.to(10.0),
        on.to(true),
        name.to("b"),
        place.to((3.0, 4.0)),
    ])
    .over(s(1))
    .ease(ease::linear)]);
    // Forwards, then back.
    for (time, radius, other, place, text) in [
        (0, 0.0, 1.0, (2.0, 4.0), "off"),
        (500, 10.5, 1.0, (4.0, 6.0), "off"),
        (1000, 21.0, 21.0, (6.0, 8.0), "b"),
        (500, 10.5, 1.0, (4.0, 6.0), "off"),
        (0, 0.0, 1.0, (2.0, 4.0), "off"),
    ] {
        compiled.sample(ms(time));
        assert_eq!(compiled[first.radius()], radius, "at {time}");
        assert_eq!(compiled[second.radius()], other, "at {time}");
        assert_eq!(compiled[second.position()], place.into());
        assert_eq!(&*compiled[label.content()], text, "at {time}");
        assert_eq!(compiled[second.fill()], RED);
    }
}

#[test]
fn colours_blend_as_signals_do() {
    let mut scene = Scene::new();
    let t = signal(0.0);
    let (start, end) = (RED.with_alpha(0.9), INK.with_alpha(0.1));
    let tint = signal(start);
    let from = signal(start).expr();
    let followed = scene.add(Circle::new(1.0).fill(lerp(
        from,
        signal(end).expr(),
        t.expr(),
    )));
    let animated = scene.add(Circle::new(1.0).fill(&tint));
    let mut compiled =
        scene.compile([all([t.to(1.0), tint.to(end)])
            .over(s(1))
            .ease(ease::linear)]);
    for time in [0, 250, 500, 1000] {
        compiled.sample(ms(time));
        assert_eq!(
            compiled[followed.fill()],
            compiled[animated.fill()],
            "at {time}"
        );
    }
}

#[test]
fn an_expression_that_reads_nothing_is_a_fixed_value() {
    let input: Input<scenery_2d::World, f64> =
        (Expr::from(2.0) * 3.0).into();
    assert_eq!(input.as_fixed(), Some(&6.0));
}

/// Why a scene with a circle of this radius can't compile.
fn mistake(radius: Expr) -> InputError {
    let mut scene = Scene::new();
    scene.add(Circle::new(radius));
    match scene.try_compile([]) {
        Err(CompileError::Binding(BindingError::Expression(
            error,
        ))) => error,
        other => panic!("compiled to {other:?}"),
    }
}

#[test]
fn mistakes_are_reported_when_the_scene_compiles() {
    let x = signal(1.0).expr();
    assert!(matches!(
        mistake(&x + "text"),
        InputError::Expression(_)
    ));
    assert_eq!(
        mistake(x.gt(3.0)).to_string(),
        "a field that holds a number can't follow an expression that \
         gives a bool"
    );
    let loose =
        scenery_expr::Input::new(InputId(u64::MAX), Type::Number);
    assert_eq!(
        mistake(loose.into()),
        InputError::Unconnected(InputId(u64::MAX))
    );
}

#[test]
fn a_property_of_another_scene_is_reported() {
    let mut other = Scene::new();
    other.add(Circle::new(1.0));
    let second = other.add(Circle::new(1.0));
    let mut scene = Scene::new();
    let radius = other.expr(second.radius());
    scene.add(Circle::new(1.0).opacity(radius));
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::MissingProperty(_)))
    ));
}
