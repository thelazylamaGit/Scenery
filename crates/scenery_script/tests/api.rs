//! The scripting API called through `Value` alone, with no language.
use std::f64::consts::PI;

use scenery_motiongfx::canvas::CompiledScene;
use scenery_script::{
    Callback, Error, Language, ObjectType, Script, Type, Unrecorded,
    Value, Warning, function, functions,
};

#[path = "../../scenery_motiongfx/tests/support/mod.rs"]
mod support;

type Native = fn(&Script, Value) -> Result<Value, Error>;

/// Calls Rust functions in place of a script's own.
struct Neutral<'a>(&'a Script);

impl Language for Neutral<'_> {
    fn call(
        &self,
        callback: &Callback,
        mut arguments: Vec<Value>,
    ) -> Result<Value, Error> {
        let function =
            callback.get::<Native>().expect("a test's function");
        function(self.0, arguments.remove(0))
    }
    fn warn(&self, _: Warning) {}
    fn fine(&self, _: Warning) {}
}

fn call(
    script: &Script,
    name: &str,
    arguments: impl Into<Vec<Value>>,
) -> Result<Value, Error> {
    let function = function(name)
        .unwrap_or_else(|| panic!("no function `{name}`"));
    script.call(function, arguments.into(), &Neutral(script))
}

fn n(number: impl Into<f64>) -> Value {
    Value::Number(number.into())
}
fn text(text: &str) -> Value {
    Value::Text(text.into())
}
fn list(values: impl Into<Vec<Value>>) -> Value {
    Value::List(values.into())
}

/// The message of the error `name` gives.
fn message(
    script: &Script,
    name: &str,
    arguments: impl Into<Vec<Value>>,
) -> String {
    match call(script, name, arguments) {
        Ok(value) => panic!("`{name}` gave {value:?}"),
        Err(error) => error.to_string(),
    }
}

fn ease() -> Value {
    let cubic = scenery_script::eases()
        .find(|ease| {
            ease.family == Some("cubic") && ease.name == "ease_in_out"
        })
        .expect("cubic is an ease");
    Value::Ease(cubic.curve)
}

fn spring(script: &Script) -> Value {
    let time = call(script, "ms", [n(500)]).expect("a duration");
    call(script, "timed", [time]).expect("a spring")
}

/// The example `radius_area`.
fn radius_area(script: &Script) -> Result<CompiledScene, Error> {
    let call = |name, arguments| call(script, name, arguments);
    let red = call("rgb", vec![n(225), n(50), n(56)])?;
    let ink = call("rgb", vec![n(36), n(36), n(36)])?;

    let scene = call("scene", vec![])?;
    let radius = call("signal", vec![n(3)])?;
    let area = call("mul", vec![n(PI), radius.clone()])?;
    let area = call("mul", vec![area, radius.clone()])?;
    let scaled = call("mul", vec![radius.clone(), n(100)])?;
    let below = |y| call("sub", vec![y, n(20)]);

    let style = call("text_style", vec![])?;
    let style = call("font_size", vec![style, n(32)])?;
    let style = call("align", vec![style, text("center")])?;
    let style =
        call("tabular_numbers", vec![style, Value::Bool(true)])?;

    let circle = call("circle", vec![scaled.clone()])?;
    let circle = call("fill", vec![circle, red.clone()])?;
    call("add", vec![scene.clone(), circle])?;

    let tip =
        call("rounded_triangle", vec![n(24), n(PI / 3.0), n(2)])?;
    let end = list([scaled.clone(), n(0)]);
    let line = call("line", vec![list([n(0), n(0)]), end])?;
    let line = call("line_dash", vec![line, list([n(20), n(20)])])?;
    let line = call("start_tip", vec![line, tip.clone()])?;
    let line = call("end_tip", vec![line, tip])?;
    let line = call("end_offset", vec![line, n(8)])?;
    let line = call("stroke", vec![line, ink.clone(), n(8)])?;
    call("add", vec![scene.clone(), line])?;

    let label = |template, number, at, color| {
        let content = call("fmt", vec![text(template), number])?;
        let label = call("text", vec![content])?;
        let label = call("style", vec![label, style.clone()])?;
        let label = call("position", vec![label, at])?;
        let label = call("fill", vec![label, color])?;
        call("add", vec![scene.clone(), label])
    };
    let middle = call("div", vec![scaled.clone(), n(2)])?;
    let middle = list([middle, n(-20)]);
    label("r = {:.2}", radius.clone(), middle, ink)?;
    let bottom = below(call("neg", vec![scaled])?)?;
    label("A = {:.2}", area, list([n(0), bottom]), red)?;

    let two = call("s", vec![n(2)])?;
    call("defaults", vec![scene.clone(), two, ease()])?;
    let pause = |milliseconds| {
        call("wait", vec![call("ms", vec![n(milliseconds)])?])
    };
    let animations = list([
        call("to", vec![radius.clone(), n(4)])?,
        pause(100)?,
        call("to", vec![radius, n(3)])?,
        pause(1000)?,
    ]);
    call("compile", vec![scene, animations])?;
    script.finish()
}

#[test]
fn radius_area_paints_the_same_frames_as_rust() {
    let scene = radius_area(&Script::new()).expect("it compiles");
    support::assert_same_frames(scene, support::with_closures());
}

#[test]
fn a_scene_outlives_its_script_and_moves_between_threads() {
    let scene = std::thread::spawn(|| {
        radius_area(&Script::new()).expect("it compiles")
    });
    let scene = scene.join().expect("the script ran");
    support::assert_same_frames(scene, support::with_closures());
}

#[test]
fn every_function_checks_its_arguments_as_declared() {
    let script = Script::new();
    let signal = call(&script, "signal", [n(1)]).expect("a signal");
    let samples = [
        n(1),
        Value::Bool(true),
        text("a"),
        list([n(1), n(2)]),
        call(&script, "rgb", [n(1), n(2), n(3)]).expect("a colour"),
        call(&script, "circle", [n(1)]).expect("a circle"),
        call(&script, "to", [signal, n(2)]).expect("a change"),
        call(&script, "s", [n(1)]).expect("a duration"),
        ease(),
        spring(&script),
        Value::Nothing,
    ];
    let accepts = |takes: Type, sample: usize| {
        use scenery_expr::Type as Expr;
        match takes {
            Type::Fixed(Expr::Number) | Type::Expr(Expr::Number) => {
                sample == 0
            }
            Type::Expr(Expr::Bool) => sample == 1,
            Type::Fixed(Expr::Text) | Type::Expr(Expr::Text) => {
                sample == 2
            }
            Type::Numbers | Type::Expr(Expr::Vector) => sample == 3,
            Type::Expr(Expr::Color) => sample == 4,
            Type::Any => sample <= 4,
            Type::Exprs => sample == 0 || sample == 3,
            Type::Addend | Type::ObjectOrPoint => sample <= 5,
            Type::OneOf(_) => sample == 5,
            // None takes a circle.
            Type::Object(_) => false,
            Type::Animation => sample == 6,
            Type::Animations | Type::Callback => false,
            Type::Duration => sample == 7,
            Type::Ease => sample == 8,
            Type::Spring => sample == 9,
            other => panic!("no sample of {other}"),
        }
    };
    let mut names = std::collections::HashSet::new();
    for function in functions() {
        let name = function.name();
        assert!(names.insert(name), "two functions called `{name}`");
        assert!(function.doc().ends_with('.'), "`{name}` has docs");

        let parameters = function.parameters();
        let extra = vec![Value::Nothing; parameters.len() + 1];
        assert!(
            matches!(
                call(&script, name, extra),
                Err(Error::Count { .. })
            ),
            "`{name}` counts its arguments"
        );
        // Arguments are checked in order, so vary the first.
        let Some(first) = parameters.first() else {
            continue;
        };
        for (index, sample) in samples.iter().enumerate() {
            let mut arguments =
                vec![Value::Nothing; parameters.len()];
            arguments[0] = sample.clone();
            let refused = matches!(
                call(&script, name, arguments),
                Err(Error::Argument { parameter, .. })
                    if parameter == first.name()
            );
            assert_eq!(
                refused,
                !accepts(first.takes(), index),
                "`{name}` given {sample:?}"
            );
        }
    }
}

/// Whether `value` is what a function that gives `returns` gives.
fn is(value: &Value, returns: Type) -> bool {
    use scenery_expr::Type as Expr;
    match (returns, value) {
        (Type::Expr(expected), Value::Expr(expr)) => {
            expr.value_type() == Ok(expected)
        }
        (Type::Fixed(expected), Value::Expr(expr)) => {
            expr.value_type() == Ok(expected) && expr.is_constant()
        }
        (
            Type::Signal(expected) | Type::Property(expected),
            Value::Expr(expr),
        ) => {
            expr.value_type() == Ok(expected)
                && expr.as_input().is_some()
        }
        (Type::Expr(Expr::Number), Value::Number(_))
        | (Type::Expr(Expr::Bool), Value::Bool(_))
        | (Type::Expr(Expr::Text), Value::Text(_))
        | (Type::Expr(Expr::Vector), Value::List(_)) => true,
        (Type::Any, value) => !matches!(value, Value::Nothing),
        (Type::Object(expected), Value::Object(object)) => {
            object.object_type() == expected
        }
        (Type::Nothing, Value::Nothing)
        | (Type::Objects, Value::List(_))
        | (Type::Animation, Value::Animation(_))
        | (Type::Duration, Value::Duration(_))
        | (Type::Spring, Value::Spring(_)) => true,
        _ => false,
    }
}

/// Something that `function` takes for a parameter of type `takes`.
fn sample(script: &Script, function: &str, takes: Type) -> Value {
    use scenery_expr::Type as Expr;
    let call = |name, arguments: Vec<Value>| {
        call(script, name, arguments).expect("a sample")
    };
    let circle = || call("circle", vec![n(1)]);
    match takes {
        Type::Exprs | Type::Any | Type::Expr(Expr::Number) => n(1),
        Type::Expr(Expr::Bool) => Value::Bool(true),
        Type::Expr(Expr::Text) => text("a"),
        Type::Expr(Expr::Color) => {
            call("rgb", vec![n(1), n(2), n(3)])
        }
        Type::Numbers | Type::Expr(Expr::Vector) => {
            list([n(1), n(2)])
        }
        Type::Signal(value) => {
            let initial = sample(script, "", Type::Expr(value));
            call("signal", vec![initial])
        }
        Type::Property(value) => {
            let (object, name) = match value {
                Expr::Number => (circle(), "radius"),
                Expr::Vector => (circle(), "position"),
                Expr::Color => (circle(), "fill"),
                Expr::Text => {
                    (call("text", vec![text("a")]), "content")
                }
                Expr::Bool => panic!("no property is a bool"),
            };
            let scene = call("scene", vec![]);
            call("add", vec![scene, object.clone()]);
            call("property", vec![object, text(name)])
        }
        Type::Fixed(Expr::Text) => text(match function {
            "align" => "left",
            "fmt" => "{}",
            _ => "scale",
        }),
        Type::Fixed(value) => sample(script, "", Type::Expr(value)),
        Type::Object(ObjectType::Scene) => call("scene", vec![]),
        Type::Object(ObjectType::Circle) => circle(),
        Type::Object(ObjectType::Line) => {
            let points = vec![list([n(0), n(0)]), list([n(1), n(1)])];
            call("line", points)
        }
        Type::Object(ObjectType::Text) => {
            call("text", vec![text("a")])
        }
        Type::Object(ObjectType::TextStyle) => {
            call("text_style", vec![])
        }
        Type::Object(ObjectType::Tip) => {
            call("rounded_triangle", vec![n(1), n(1), n(0)])
        }
        Type::Objects => list([circle(), circle()]),
        Type::Duration => call("s", vec![n(1)]),
        Type::Animation => {
            let signal = call("signal", vec![n(1)]);
            call("to", vec![signal, n(2)])
        }
        Type::Animations => {
            let signal = call("signal", vec![n(1)]);
            list([call("to", vec![signal, n(2)])])
        }
        Type::Ease => ease(),
        Type::Spring => spring(script),
        Type::Callback => {
            let same: Native = |_, value| Ok(value);
            Value::Callback(Callback::new(same))
        }
        other => panic!("no sample of {other}"),
    }
}

#[test]
fn every_signature_can_be_called_and_gives_what_it_says() {
    for function in functions() {
        let name = function.name();
        for signature in function.signatures() {
            let script = Script::new();
            let parameters = signature.parameters();
            assert_eq!(parameters.len(), function.parameters().len());
            let mut arguments: Vec<Value> = parameters
                .iter()
                .map(|parameter| {
                    sample(&script, name, parameter.takes())
                })
                .collect();
            // These need more than their first argument's type.
            match (name, parameters[..].first().map(|p| p.takes())) {
                ("property", Some(Type::Object(_))) => {
                    let scene =
                        call(&script, "scene", []).expect("a scene");
                    call(
                        &script,
                        "add",
                        [scene, arguments[0].clone()],
                    )
                    .expect("it is added");
                }
                ("property", _) => arguments[1] = text("x"),
                _ => {}
            }
            let shown = format!("{name}({arguments:?})");
            match call(&script, name, arguments) {
                Ok(value) => assert!(
                    is(&value, signature.returns()),
                    "{shown} gave {value:?}, not {}",
                    signature.returns()
                ),
                Err(error) => panic!("{shown}: {error}"),
            }
        }
    }
}

#[test]
fn what_must_be_fixed_cannot_follow_a_signal() {
    for function in functions() {
        for signature in function.signatures() {
            let parameters = signature.parameters();
            for (index, parameter) in parameters.iter().enumerate() {
                let Type::Fixed(value) = parameter.takes() else {
                    continue;
                };
                let script = Script::new();
                let mut arguments: Vec<Value> = parameters
                    .iter()
                    .map(|parameter| {
                        sample(
                            &script,
                            function.name(),
                            parameter.takes(),
                        )
                    })
                    .collect();
                arguments[index] =
                    sample(&script, "", Type::Signal(value));
                let shown =
                    format!("{}({arguments:?})", function.name());
                assert!(
                    call(&script, function.name(), arguments)
                        .is_err(),
                    "{shown}"
                );
            }
        }
    }
}

#[test]
fn every_property_is_of_its_type_and_can_be_animated() {
    for object_type in ObjectType::ALL {
        for property in object_type.properties() {
            let script = Script::new();
            let object =
                sample(&script, "", Type::Object(object_type));
            let scene = call(&script, "scene", []).expect("a scene");
            call(&script, "add", [scene, object.clone()])
                .expect("it is added");

            let name = property.name();
            let value =
                call(&script, "property", [object, text(name)])
                    .unwrap_or_else(|error| panic!("{error}"));
            let value_type = property.value_type();
            assert!(
                is(&value, Type::Property(value_type)),
                "`{name}`"
            );
            let target = sample(&script, "", Type::Expr(value_type));
            let change = call(&script, "to", [value, target]);
            assert!(change.is_ok(), "`{name}`: {change:?}");
        }
    }
}

#[test]
fn fixed_values_stay_plain_and_signals_make_expressions() {
    let script = Script::new();
    let sum = call(&script, "add", [n(1), n(2)]).expect("a sum");
    assert!(matches!(sum, Value::Number(3.0)));
    let more = call(&script, "gt", [n(1), n(2)]).expect("an answer");
    assert!(matches!(more, Value::Bool(false)));
    let point = [list([n(1), n(2)]), n(3)];
    let scaled = call(&script, "mul", point).expect("a point");
    assert_eq!(format!("{scaled:?}"), "a list of 2");
    let label = call(&script, "fmt", [text("{:.1}"), n(1)]);
    assert!(
        matches!(label, Ok(Value::Text(text)) if &*text == "1.0")
    );

    let x = call(&script, "signal", [n(1)]).expect("a signal");
    for name in ["add", "gt"] {
        let result = call(&script, name, [x.clone(), n(2)]);
        assert!(matches!(result, Ok(Value::Expr(_))), "{name}");
    }
}

#[test]
fn map_calls_its_function_once_with_the_expression() {
    let script = Script::new();
    let x = call(&script, "signal", [n(1)]).expect("a signal");
    // The function calls the script again, so no lock may be held.
    let double: Native = |script, x| call(script, "mul", [x, n(2)]);
    let double = Value::Callback(Callback::new(double));
    let result = call(&script, "map", [x.clone(), double]);
    assert!(matches!(result, Ok(Value::Expr(_))));

    let nothing: Native = |_, _| Ok(Value::Nothing);
    let nothing = Value::Callback(Callback::new(nothing));
    assert_eq!(
        message(&script, "map", [x, nothing]),
        "`map` needs a function that gives a number, bool, text, \
         point or colour"
    );
}

/// Every property a drawn object has, with a value to animate it to.
fn properties(
    script: &Script,
    kind: &str,
) -> Vec<(&'static str, Value)> {
    let red = call(script, "rgb", [n(255), n(0), n(0)]).expect("red");
    let point = list([n(3), n(4)]);
    let mut properties = vec![
        ("position", point.clone()),
        ("scale", n(0.5)),
        ("rotation", n(1)),
        ("opacity", n(0.5)),
        ("stroke_color", red.clone()),
        ("stroke_width", n(2)),
    ];
    properties.extend(match kind {
        "circle" => vec![("radius", n(5)), ("fill", red)],
        "line" => vec![
            ("start", point),
            ("end", list([n(9), n(9)])),
            ("end_offset", n(1)),
            ("reveal", n(0.5)),
        ],
        _ => vec![
            ("content", text("b")),
            ("font_size", n(9)),
            ("fill", red),
        ],
    });
    properties
}

#[test]
fn every_property_can_be_animated_and_followed() {
    let make = |script: &Script, kind: &str| {
        let arguments = match kind {
            "circle" => vec![n(1)],
            "line" => vec![list([n(0), n(0)]), list([n(1), n(1)])],
            _ => vec![text("a")],
        };
        let object = call(script, kind, arguments).expect(kind);
        let red = call(script, "rgb", [n(1), n(2), n(3)]).expect("a");
        call(script, "stroke", [object, red, n(1)]).expect("stroke")
    };
    for kind in ["circle", "line", "text"] {
        for (name, target) in properties(&Script::new(), kind) {
            let script = Script::new();
            let call = |name, arguments: Vec<Value>| {
                call(&script, name, arguments).expect(name)
            };
            let scene = call("scene", vec![]);
            let object = make(&script, kind);
            let object = call("add", vec![scene.clone(), object]);
            let read =
                || call("property", vec![object.clone(), text(name)]);
            // A bigger circle to follow what is a number.
            if matches!(target, Value::Number(_)) {
                let radius = call("mul", vec![read(), n(10)]);
                let circle = call("circle", vec![radius]);
                call("add", vec![scene.clone(), circle]);
            }
            let change = call("to", vec![read(), target]);
            let second = call("s", vec![n(1)]);
            let change = call("over", vec![change, second]);
            call("compile", vec![scene, list([change])]);
            let compiled = script.finish().expect("it compiled");
            let frames = support::frames(compiled);
            assert!(
                frames.iter().any(|frame| *frame != frames[0]),
                "`{name}` of a {kind} changes what is drawn"
            );
        }
    }
}

#[test]
fn part_of_a_position_can_be_animated() {
    let script = Script::new();
    let call = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let scene = call("scene", vec![]);
    let dot = call("circle", vec![n(1)]);
    let dot = call("add", vec![scene.clone(), dot]);
    let second = call("s", vec![n(1)]);
    let position =
        || call("property", vec![dot.clone(), text("position")]);
    let moves = [("x", 5), ("y", 7)].map(|(name, target)| {
        let part = call("property", vec![position(), text(name)]);
        let change = call("to", vec![part, n(target)]);
        call("over", vec![change, second.clone()])
    });
    call(
        "compile",
        vec![scene, list([call("all", vec![list(moves)])])],
    );
    let compiled = script.finish().expect("it compiled");
    let frames = support::frames(compiled);
    assert!(frames.iter().any(|frame| *frame != frames[0]));
}

#[test]
fn any_lets_what_follows_start_when_the_shortest_ends() {
    let script = Script::new();
    let call = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let change = |seconds| {
        let x = call("signal", vec![n(0)]);
        let change = call("to", vec![x, n(1)]);
        call("over", vec![change, call("s", vec![n(seconds)])])
    };
    let together = call("any", vec![list([change(1), change(3)])]);
    let scene = call("scene", vec![]);
    call("compile", vec![scene, list([together, change(5)])]);
    let compiled = script.finish().expect("it compiled");
    assert_eq!(compiled.duration().as_secs_f64(), 6.0);
}

#[test]
fn an_object_is_set_before_it_is_added_and_animated_after() {
    let script = Script::new();
    let make = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let scene = make("scene", vec![]);
    let circle = make("circle", vec![n(1)]);
    // Setting a property makes another object, which isn't added.
    let added = make("scale", vec![circle.clone(), n(1)]);
    make("add", vec![scene.clone(), added.clone()]);
    let radius = || text("radius");
    let cases = [
        (
            message(&script, "property", [circle.clone(), radius()]),
            "a circle has properties to animate or follow, such as \
             `radius`, only once it is in the scene: add it first with \
             `scene.add(..)`",
        ),
        (
            message(
                &script,
                "property",
                [added.clone(), text("end")],
            ),
            "a circle has no `end`",
        ),
        (
            message(&script, "scale", [added.clone(), n(2)]),
            "a circle can't be set or added again once it is in the \
             scene: set it before `scene.add(..)`, or animate a \
             property, as dot.position.to([0, 10])",
        ),
    ];
    for (found, expected) in cases {
        assert_eq!(found, expected);
    }
    assert!(matches!(
        call(&script, "add", [scene.clone(), added]),
        Err(Error::AlreadyAdded("a circle"))
    ));

    // It follows a signal, so what it follows is animated instead.
    let x = make("signal", vec![n(1)]);
    let follower = make("circle", vec![x]);
    let follower = make("add", vec![scene.clone(), follower]);
    let follower = make("property", vec![follower, radius()]);
    let change = make("to", vec![follower, n(2)]);
    assert_eq!(
        message(&script, "compile", [scene, list([change])]),
        "a property that follows a signal or another property is also \
         animated: animate what it follows, or give it a fixed value to \
         start from"
    );
}

#[test]
fn add_takes_a_list_and_gives_it_back() {
    let script = Script::new();
    let scene = call(&script, "scene", []).expect("a scene");
    let circle =
        |radius| call(&script, "circle", [n(radius)]).expect("one");
    let add =
        |objects| call(&script, "add", [scene.clone(), objects]);
    let radius = |object: &Value| {
        call(&script, "property", [object.clone(), text("radius")])
    };

    let [a, b, c] = [1, 2, 3].map(circle);
    let nested = list([a.clone(), list([b.clone(), c.clone()])]);
    let Ok(Value::List(added)) = add(nested) else {
        panic!("a list gives a list")
    };
    assert_eq!(added.len(), 2);
    // What was added and what is given back are the same objects.
    for object in [&a, &b, &c, &added[0]] {
        assert!(radius(object).is_ok());
    }

    let twice = circle(4);
    assert!(matches!(
        add(list([twice.clone(), twice])),
        Err(Error::AlreadyAdded("a circle"))
    ));
    assert_eq!(
        add(list([n(1), n(2)])).expect_err("no object").to_string(),
        "`add` needs an object, or a list of them, to add"
    );
}

#[test]
fn a_second_duration_replaces_the_first() {
    let script = Script::new();
    let call = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let scene = call("scene", vec![]);
    let x = call("signal", vec![n(0)]);
    let change = call("to", vec![x, n(1)]);
    let change = call("over", vec![change, call("s", vec![n(1)])]);
    let change = call("over", vec![change, call("s", vec![n(3)])]);
    call("compile", vec![scene, list([change])]);
    let compiled = script.finish().expect("it compiled");
    assert_eq!(compiled.duration().as_secs_f64(), 3.0);
}

/// The first is a mistake in one setting, the rest in how it is used.
#[test]
fn springs_that_cannot_be_used_are_errors() {
    let script = Script::new();
    let make = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let to = |from: Value, to| {
        make("to", vec![make("signal", vec![from]), to])
    };
    let spring = spring(&script);
    let second = make("s", vec![n(1)]);
    let change = to(n(0), n(1));
    let refused = |name, arguments| message(&script, name, arguments);

    let bounce = "`bounce` needs a bounce from -1 to 1";
    for value in [1.5, -1.5] {
        assert_eq!(
            refused("bounce", vec![spring.clone(), n(value)]),
            bounce
        );
    }
    let stiffness = "`physical` needs a stiffness above 0, that \
                     settles within an hour";
    for value in [0.0, -1.0, 1e-300, 1e300] {
        assert_eq!(refused("physical", vec![n(value)]), stiffness);
    }
    for seconds in [0, 3601] {
        let time = make("s", vec![n(seconds)]);
        assert_eq!(
            refused("timed", vec![time]),
            "`timed` needs a time above 0, up to an hour"
        );
    }

    let on = |animation| {
        refused("spring", vec![animation, spring.clone()])
    };
    let combined = "a spring sets its own duration and curve, so it \
                    can't be combined with over(..) or ease(..)";
    let over = vec![change.clone(), second.clone()];
    assert_eq!(on(make("over", over)), combined);
    let springing =
        make("spring", vec![change.clone(), spring.clone()]);
    assert_eq!(refused("ease", vec![springing, ease()]), combined);
    assert_eq!(
        on(make("all", vec![list([change])])),
        "a group or a delayed animation can't spring: use \
         spring(..) on each animation before that"
    );
    for discrete in [
        to(text("a"), text("b")),
        to(Value::Bool(false), Value::Bool(true)),
    ] {
        assert_eq!(
            on(discrete),
            "this changes all at once, with nothing between to \
             spring through: use over(..)"
        );
    }
    assert_eq!(
        on(make("wait", vec![second])),
        "a wait has only its own duration, as wait(s(2))"
    );
}

#[test]
fn misuse_is_an_error_that_says_what_to_do() {
    let script = Script::new();
    let make = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let message = |name, arguments| message(&script, name, arguments);

    let scene = make("scene", vec![]);
    let x = make("signal", vec![n(1)]);
    let second = make("s", vec![n(1)]);
    let circle = make("circle", vec![n(1)]);
    let change = make("to", vec![x.clone(), n(2)]);

    let cases = [
        (
            message("circle", vec![]),
            "`circle` takes 1 argument, but was given 0",
        ),
        (
            message("circle", vec![text("a")]),
            "`radius` of `circle` takes a number or an expression of \
             one, not a text",
        ),
        (
            message("circle", vec![n(f64::NAN)]),
            "`circle` needs finite numbers",
        ),
        (
            message("rgb", vec![x.clone(), n(0), n(0)]),
            "`red` of `rgb` must be fixed: it can't follow a value \
             that changes while the scene plays",
        ),
        (
            message("rgb", vec![n(256), n(0), n(0)]),
            "`rgb` needs whole numbers from 0 to 255",
        ),
        (
            message("font_size", vec![circle.clone(), n(1)]),
            "a circle has no `font_size`",
        ),
        (
            message("add", vec![scene.clone(), scene.clone()]),
            "a scene can't be added to a scene",
        ),
        (
            message("add", vec![circle.clone(), scene.clone()]),
            "`add` needs a scene, or two values, to add to",
        ),
        (
            message("add", vec![text("r = "), x.clone()]),
            "a value that changes while the scene plays can't be \
             turned into text, which would never change: use \
             fmt(\"r = {:.2}\", r)",
        ),
        (
            message("to", vec![make("neg", vec![x.clone()]), n(1)]),
            "only a signal, or a property of an object in the scene, \
             can be animated; what is calculated from one follows it by \
             itself",
        ),
        (
            message("to", vec![x.clone(), Value::Bool(true)]),
            "`to` needs a value of the type that it changes",
        ),
        (
            message("s", vec![n(-1)]),
            "`s` needs a time from 0 to a day",
        ),
        (
            message(
                "line_dash",
                vec![
                    make(
                        "line",
                        vec![list([n(0), n(0)]), list([n(1), n(1)])],
                    ),
                    list([n(0), n(0)]),
                ],
            ),
            "`line_dash` needs lengths of 0 or more, that add up to \
             at least 0.01",
        ),
        (
            message("scene", vec![]),
            "a script makes one scene, but this is the second",
        ),
        (
            message(
                "compile",
                vec![
                    scene.clone(),
                    list([make(
                        "all",
                        vec![list([change.clone(), change])],
                    )]),
                ],
            ),
            "two animations change the same signal or property at the \
             same time: run them one after another with chain([..]), or \
             add .interrupt() to the later one to take over from the \
             earlier one",
        ),
        (
            script.finish().expect_err("no scene").to_string(),
            "the script made no animation: end it with \
             `scene.compile([..])`",
        ),
        (
            message("add", vec![scene, circle]),
            "the scene is already compiled: `scene.compile(..)` \
             comes last, once",
        ),
    ];
    for (found, expected) in cases {
        assert_eq!(found, expected);
    }

    let wait = make("wait", vec![second.clone()]);
    assert!(matches!(
        call(&script, "over", [wait.clone(), second]),
        Err(Error::Timing(_))
    ));
    assert!(matches!(
        call(&script, "ease", [wait, ease()]),
        Err(Error::Timing(_))
    ));
    assert!(matches!(
        call(&script, "sin", [text("a")]),
        Err(Error::Expression(_))
    ));
    assert!(matches!(
        call(&script, "add", [text("a"), x]),
        Err(Error::Unrecorded(Unrecorded::Text))
    ));
}

/// `back` can return a text with other changes, which only compiling finds.
#[test]
fn a_text_cannot_spring_back() {
    let script = Script::new();
    let make = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let scene = make("scene", vec![]);
    let to = |from: Value, to| {
        make("to", vec![make("signal", vec![from]), to])
    };
    let both = list([to(n(0), n(1)), to(text("a"), text("b"))]);
    let back = make("back", vec![make("all", vec![both])]);
    let back = make("spring", vec![back, spring(&script)]);
    assert_eq!(
        message(&script, "compile", vec![scene, list([back])]),
        "this changes all at once, with nothing between to spring \
         through: use over(..)"
    );
}

#[test]
fn animations_cannot_grow_without_end() {
    let script = Script::new();
    let second = call(&script, "s", [n(1)]).expect("a duration");
    let wait = call(&script, "wait", [second]).expect("a wait");
    // Doubling fills memory; nesting fills the stack.
    for copies in [2, 1] {
        let mut animation = wait.clone();
        let error = (0..1000)
            .find_map(|_| {
                let parts = vec![animation.clone(); copies];
                match call(&script, "chain", [list(parts)]) {
                    Ok(longer) => {
                        animation = longer;
                        None
                    }
                    Err(error) => Some(error),
                }
            })
            .expect("a limit");
        assert!(matches!(error, Error::TooManyAnimations));
    }
}

#[test]
fn calculations_cannot_nest_without_end() {
    let script = Script::new();
    let call =
        |name, arguments: Vec<Value>| call(&script, name, arguments);
    let x = call("signal", vec![n(1)]).expect("a signal");
    let mut sum = x.clone();
    let error = (0..10_000).find_map(|_| {
        match call("add", vec![sum.clone(), x.clone()]) {
            Ok(longer) => {
                sum = longer;
                None
            }
            Err(error) => Some(error),
        }
    });
    assert!(matches!(error, Some(Error::TooDeep)));

    // Fixed colours stay values, so they can be blended any number of
    // times.
    let color = |red| call("rgb", vec![n(red), n(0), n(0)]);
    let (mut from, to) =
        (color(0).expect("a colour"), color(255).expect("a colour"));
    for _ in 0..5_000 {
        from = call("lerp", vec![from, to.clone(), n(0.1)])
            .expect("a colour");
    }
}

/// A calculation can reach infinity or no number at all while playing.
#[test]
fn painting_survives_values_without_a_size() {
    let script = Script::new();
    let make = |name, arguments: Vec<Value>| {
        call(&script, name, arguments).expect(name)
    };
    let scene = make("scene", vec![]);
    let x = make("signal", vec![n(1)]);
    let infinite = make("div", vec![n(1), x.clone()]);
    let nan = make("mul", vec![infinite.clone(), x.clone()]);
    let red = make("rgb", vec![n(255), n(0), n(0)]);
    for odd in [infinite, nan] {
        let circle = make("circle", vec![odd.clone()]);
        let circle = make("fill", vec![circle, red.clone()]);
        let at = list([odd.clone(), n(0)]);
        let circle = make("position", vec![circle, at.clone()]);
        make("add", vec![scene.clone(), circle]);

        let line = make("line", vec![list([n(0), n(0)]), at.clone()]);
        let line =
            make("stroke", vec![line, red.clone(), odd.clone()]);
        let line = make("end_offset", vec![line, odd.clone()]);
        let tip = make("rounded_triangle", vec![n(24), n(1), n(2)]);
        let line = make("end_tip", vec![line, tip]);
        make("add", vec![scene.clone(), line]);

        let label = make("fmt", vec![text("{}"), odd.clone()]);
        let label = make("text", vec![label]);
        let label = make("font_size", vec![label, odd]);
        let label = make("fill", vec![label, red.clone()]);
        make("add", vec![scene.clone(), label]);
    }
    let still = make("circle", vec![n(1)]);
    let still = make("fill", vec![still, red]);
    make("add", vec![scene.clone(), still]);
    let change = make("to", vec![x, n(0)]);
    let change = make("over", vec![change, make("s", vec![n(1)])]);
    make("compile", vec![scene, list([change])]);
    support::frames(script.finish().expect("it compiled"));
}
