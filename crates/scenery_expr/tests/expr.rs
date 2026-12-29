//! What each operation works out and which types it takes, through the
//! public API.
use scenery_expr::{
    Expr, ExprError, Input, InputId, Program, Type, Value, format,
    lerp, select, vector,
};

fn input(id: u64, value_type: Type) -> Expr {
    Input::new(InputId(id), value_type).into()
}

/// The value of `expr` with each input `id` reading `values[id]`.
fn value(expr: &Expr, values: &[Value]) -> Value {
    let program = Program::compile(expr).expect("a valid expression");
    let ids: Vec<_> =
        program.inputs().map(|input| input.id().0).collect();
    let value = program
        .evaluate(|index| values.get(ids[index] as usize).cloned())
        .expect("every input has a value");
    assert_eq!(value.value_type(), program.value_type());
    assert_eq!(Ok(value.value_type()), expr.value_type());
    value
}

fn number(value: f64) -> Value {
    Value::Number(value)
}

const RED: Value = Value::Color([1.0, 0.0, 0.0, 1.0]);
const CLEAR: Value = Value::Color([0.0, 0.0, 1.0, 0.0]);

#[test]
fn arithmetic_on_numbers_and_points() {
    let x = &input(0, Type::Number);
    let p = &input(1, Type::Vector);
    let point = |x, y| Value::Vector([x, y]);
    for (expr, expected) in [
        (x + 1.5, number(4.5)),
        (1.5 + x, number(4.5)),
        (x - 1.0, number(2.0)),
        (1.0 - x, number(-2.0)),
        (x * x, number(9.0)),
        (x / 2.0, number(1.5)),
        (6.0 / x, number(2.0)),
        (-x, number(-3.0)),
        (x.sin(), number(3.0_f64.sin())),
        (x.cos(), number(3.0_f64.cos())),
        (p + (1.0, 2.0), point(2.0, 4.0)),
        (p - (1.0, 1.0), point(0.0, 1.0)),
        (p * x, point(3.0, 6.0)),
        (x * p, point(3.0, 6.0)),
        (p / 2.0, point(0.5, 1.0)),
        (-p, point(-1.0, -2.0)),
        (vector(x, x * 2.0), point(3.0, 6.0)),
        (p.x(), number(1.0)),
        (p.y(), number(2.0)),
        ((p * x).y() + 1.0, number(7.0)),
        (Expr::from((4.0, 5.0)).y(), number(5.0)),
        (lerp(x, 5.0, 0.25), number(3.5)),
        (lerp(p, (3.0, 4.0), 0.5), point(2.0, 3.0)),
    ] {
        let found = value(&expr, &[number(3.0), point(1.0, 2.0)]);
        assert_eq!(found, expected, "{expr:?}");
    }
}

#[test]
fn comparisons_choose() {
    let x = &input(0, Type::Number);
    for (expr, expected) in [
        (x.lt(3.0), false),
        (x.le(3.0), true),
        (x.gt(3.0), false),
        (x.ge(3.0), true),
        (x.eq(3.0), true),
        (x.ne(3.0), false),
        (x.lt(3.0).eq(false), true),
        (x.lt(3.0).ne(x.gt(3.0)), false),
        // How a script's `and` and `or` are made.
        (select(x.gt(1.0), x.lt(5.0), false), true),
        (select(x.gt(9.0), true, x.lt(2.0)), false),
    ] {
        let found = value(&expr, &[number(3.0)]);
        assert_eq!(found, Value::Bool(expected), "{expr:?}");
    }
    let sign = select(x.lt(0.0), "minus", "plus");
    assert_eq!(
        value(&sign, &[number(3.0)]),
        Value::Text("plus".into())
    );
    assert_eq!(
        value(&sign, &[number(-3.0)]),
        Value::Text("minus".into())
    );
    let nothing = f64::NAN;
    assert_eq!(
        value(&x.eq(x), &[number(nothing)]),
        Value::Bool(false)
    );
}

#[test]
fn colours_blend_multiplied_by_alpha() {
    let color = lerp(
        input(0, Type::Color),
        input(1, Type::Color),
        input(2, Type::Number),
    );
    let at = |t| value(&color, &[RED, CLEAR, number(t)]);
    assert_eq!(at(0.0), RED);
    // Red fades out without turning blue.
    assert_eq!(at(0.5), Value::Color([1.0, 0.0, 0.0, 0.5]));
    assert_eq!(at(1.0), Value::Color([0.0; 4]));
}

#[test]
fn format_writes_as_rust_does() {
    let x = &input(0, Type::Number);
    for x_value in [0.0, 1.0, -2.345, 1e21, f64::NAN, f64::INFINITY] {
        for (template, expected) in [
            ("{}", std::format!("{x_value}")),
            ("r = {:.2}!", std::format!("r = {x_value:.2}!")),
            ("{:.0} {{}}", std::format!("{x_value:.0} {{}}")),
        ] {
            let found = value(
                &format(template, [x.clone()]),
                &[number(x_value)],
            );
            assert_eq!(found, Value::Text(expected.into()));
        }
    }
    let both = format("{} of {:.1}", [x.clone(), x * 2.0]);
    assert_eq!(
        value(&both, &[number(2.0)]),
        Value::Text("2 of 4.0".into())
    );
}

#[test]
fn templates_that_cannot_be_used_say_why() {
    let error = |template, count| {
        format(template, vec![Expr::from(1.0); count])
            .value_type()
            .unwrap_err()
            .to_string()
    };
    for template in
        ["{", "}", "{x}", "{:.}", "{:.99}", "{:>4}", "{ }"]
    {
        assert!(error(template, 1).contains("brace"), "{template}");
    }
    assert_eq!(
        error("{} {}", 1),
        "\"{} {}\" has 2 placeholders, but was given 1 values"
    );
    assert!(error("none", 1).contains("0 placeholders"));
}

#[test]
fn operations_refuse_other_types() {
    let x = &input(0, Type::Number);
    let p = &input(1, Type::Vector);
    let color = &Expr::from(RED);
    let yes = &Expr::from(true);
    let text = &Expr::from("text");
    for (expr, operation) in [
        (x + p, "add"),
        (x + text, "add"),
        (p - x, "sub"),
        (p * p, "mul"),
        (color * 2.0, "mul"),
        (x / p, "div"),
        (-yes, "neg"),
        (p.sin(), "sin"),
        (yes.cos(), "cos"),
        (vector(p, x), "vector"),
        (x.x(), "x"),
        (color.y(), "y"),
        (lerp(x, p, 0.5), "lerp"),
        (lerp(yes, yes, 0.5), "lerp"),
        (lerp(x, x, yes), "lerp"),
        (select(x, 1.0, 2.0), "select"),
        (select(yes, 1.0, "b"), "select"),
        (x.lt(yes), "lt"),
        (yes.lt(yes), "lt"),
        (text.eq(text), "eq"),
        (format("{}", [p.clone()]), "format"),
    ] {
        let Err(ExprError::Operands {
            operation: found, ..
        }) = expr.value_type()
        else {
            panic!("{operation} took the wrong types")
        };
        assert_eq!(found, operation);
        // The first mistake is kept by what is built from it.
        let later = select(yes, expr.sin() * 2.0, 1.0);
        assert_eq!(later.value_type(), expr.value_type());
        assert!(Program::compile(&later).is_err());
    }
    assert_eq!(
        (x + text).value_type().unwrap_err().to_string(),
        "`add` doesn't take (number, text)"
    );
}

/// Every operation on numbers, nested in every way a small seeded
/// generator picks.
fn random(
    seed: &mut u64,
    depth: u32,
    leaf: &dyn Fn(u64) -> Expr,
) -> Expr {
    let mut next = |below: u64| {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*seed >> 33) % below
    };
    if depth == 0 {
        let constant = next(2) == 0;
        let which = next(4);
        return if constant {
            (which as f64 - 1.5).into()
        } else {
            leaf(which)
        };
    }
    let kind = next(10);
    let mut part = || random(seed, depth - 1, leaf);
    let (a, b) = (part(), part());
    match kind {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => a / b,
        4 => -a,
        5 => a.sin(),
        6 => b.cos(),
        7 => lerp(&a, b, part()),
        8 => select(a.lt(&b), part(), a),
        _ => select(select(a.ge(&b), true, b.eq(0.5)), b, part()),
    }
}

#[test]
fn simplifying_gives_the_same_values() {
    let values = [0.3, -2.0, 0.0, 7.5];
    for start in 0..500 {
        let sampled =
            random(&mut { start }, 5, &|id| input(id, Type::Number));
        // The same expression, all of it worked out while compiling.
        let fixed = random(&mut { start }, 5, &|id| {
            values[id as usize].into()
        });
        let program = Program::compile(&fixed).unwrap();
        assert_eq!(program.inputs().len(), 0);
        let (Value::Number(sampled), Value::Number(fixed)) = (
            value(&sampled, &values.map(number)),
            value(&fixed, &[]),
        ) else {
            panic!("numbers stay numbers")
        };
        assert!(
            sampled == fixed || sampled.is_nan() && fixed.is_nan(),
            "{start}: {sampled} and {fixed}"
        );
    }
}

#[test]
fn an_expression_of_any_depth_compiles_and_drops() {
    let x = input(0, Type::Number);
    let mut sum = x.clone();
    for _ in 0..200_000 {
        sum = sum + &x;
    }
    assert_eq!(value(&sum, &[number(1.0)]), number(200_001.0));
    // Doubled sixty times, but only sixty operations.
    let mut double = x;
    for _ in 0..60 {
        double = &double + &double;
    }
    assert_eq!(value(&double, &[number(1.0)]), number(60_f64.exp2()));
}

#[test]
fn a_missing_or_wrongly_typed_input_gives_nothing() {
    let program =
        Program::compile(&(input(0, Type::Number) * 2.0)).unwrap();
    assert_eq!(program.evaluate(|_| None), None);
    assert_eq!(program.evaluate(|_| Some(Value::Bool(true))), None);
}

#[test]
fn an_expression_knows_what_it_reads_and_how_deep_it_is() {
    let x = Expr::from(Input::new(InputId(0), Type::Number));
    let fixed = Expr::from(2.0) * 3.0;
    assert!(fixed.is_constant() && !x.is_constant());
    assert!(!(&x * &fixed).is_constant());
    assert_eq!((x.depth(), (&x * &fixed + 1.0).depth()), (0, 3));

    // A choice already made reads only what it chose.
    assert!(select(false, &x, 1.0).is_constant());
    assert!(!select(true, &x, 1.0).is_constant());
    assert!(select(true, &x, "text").value_type().is_err());
}
