//! Every function a script can call.
use std::f64::consts::PI;
use std::sync::LazyLock;
use std::time::Duration;

use scenery_expr::{Expr, Type as ExprType, format, lerp, select};
use scenery_motiongfx::canvas::{Color, TextAlign, Tip};

use crate::animation::Axis;
use crate::function::{Args, Cx, Function, Type};
use crate::object::{Kind, Property};
use crate::{Animation, Error, Object, Unrecorded, Value};

const NUMBER: Type = Type::Input(ExprType::Number);
const POINT: Type = Type::Input(ExprType::Vector);
const COLOR: Type = Type::Input(ExprType::Color);
const TEXT: Type = Type::Input(ExprType::Text);
const BOOL: Type = Type::Input(ExprType::Bool);

/// The longest duration a script can write, in seconds: a day. Longer ones
/// are mistakes, and enough of them would overflow a duration.
const LONGEST: f64 = 86_400.0;
/// The shortest a dash pattern can be before it repeats, in canvas units.
/// Shorter ones would draw millions of dashes.
const SHORTEST_DASH: f64 = 0.01;
/// The most operations inside one another. Every object that follows an
/// expression keeps its own copy, so a loop that keeps adding to one would
/// otherwise take time and memory by the square of its length.
const MAX_DEPTH: u32 = 1_000;

/// Every function a script can call, for a language to register.
pub fn functions() -> &'static [Function] {
    static FUNCTIONS: LazyLock<Vec<Function>> = LazyLock::new(|| {
        let mut functions = scene_functions();
        functions.extend(object_functions());
        functions.extend(property_functions());
        functions.extend(animation_functions());
        functions.extend(operations());
        functions
    });
    &FUNCTIONS
}

/// The function called `name`.
#[must_use]
pub fn function(name: &str) -> Option<&'static Function> {
    functions().iter().find(|function| function.name() == name)
}

fn scene_functions() -> Vec<Function> {
    use Type::{Animations, Any, Ease, Nothing, Object as Obj};
    vec![
        Function::new(
            "scene",
            "The scene to add objects to. A script makes one.",
            &[],
            Obj,
            |cx, _| {
                cx.script.start_scene()?;
                Ok(Value::Object(Object::new(Kind::Scene)))
            },
        ),
        Function::new(
            "defaults",
            "Set the duration and ease of every change that doesn't set \
             its own.",
            &[
                ("scene", Obj),
                ("duration", Type::Duration),
                ("ease", Ease),
            ],
            Nothing,
            |cx, args| {
                scene(args)?;
                let (duration, ease) =
                    (args.duration()?, args.ease()?);
                cx.script.with_scene(|scene| {
                    scene.defaults(duration, ease);
                })?;
                Ok(Value::Nothing)
            },
        ),
        Function::new(
            "compile",
            "Finish the scene with its animations, which run one after \
             another. The last thing a script does.",
            &[("scene", Obj), ("animations", Animations)],
            Nothing,
            |cx, args| {
                scene(args)?;
                cx.script.compile(args.animations()?)?;
                Ok(Value::Nothing)
            },
        ),
        Function::new(
            "signal",
            "A value to animate with `to`, starting at `initial`. What is \
             calculated from it follows it.",
            &[("initial", Any)],
            Any,
            |cx, args| {
                let initial = fixed(args)?;
                Ok(Value::Expr(cx.script.signal(initial)))
            },
        ),
        Function::new(
            "map",
            "What `function` makes of `value`. It is called once, with \
             the expression itself.",
            &[("value", Any), ("function", Type::Callback)],
            Any,
            |cx, args| {
                let value = args.any()?;
                let function = args.callback()?;
                let result =
                    cx.language.call(&function, vec![value])?;
                if result.to_expr().is_some() {
                    Ok(result)
                } else {
                    args.needs(
                        "a function that gives a number, bool, text, \
                         point or colour",
                    )
                }
            },
        ),
    ]
}

/// Take the scene a method is called on.
fn scene(args: &mut Args<'_>) -> Result<(), Error> {
    if args.object()?.is_scene() {
        Ok(())
    } else {
        args.needs("the scene, as scene() gives")
    }
}

/// Take a value that doesn't follow a signal.
fn fixed(args: &mut Args<'_>) -> Result<scenery_expr::Value, Error> {
    use scenery_expr::Value as Fixed;
    let value = args.any()?.to_expr();
    match value.as_ref().and_then(Value::fixed) {
        Some(Fixed::Number(number)) if !number.is_finite() => {
            args.needs("a finite number")
        }
        Some(value) => Ok(value),
        None => args.needs(
            "a fixed value: it can't follow one that changes while the \
             scene plays",
        ),
    }
}

fn object_functions() -> Vec<Function> {
    use Type::{Number, Object as Obj};
    vec![
        Function::new(
            "circle",
            "A circle, centred on its position.",
            &[("radius", NUMBER)],
            Obj,
            |_, args| {
                let radius = args.input()?;
                Ok(new(Kind::Circle { radius }))
            },
        ),
        Function::new(
            "line",
            "A straight line between two points. Give it a stroke.",
            &[("start", POINT), ("end", POINT)],
            Obj,
            |_, args| {
                let (start, end) = (args.input()?, args.input()?);
                Ok(new(Kind::Line { start, end }))
            },
        ),
        Function::new(
            "text",
            "Text, with its top at its position.",
            &[("content", TEXT)],
            Obj,
            |_, args| {
                let content = args.input()?;
                Ok(new(Kind::Text { content }))
            },
        ),
        Function::new(
            "text_style",
            "Settings for texts to share through `style`.",
            &[],
            Obj,
            |_, _| Ok(new(Kind::TextStyle)),
        ),
        Function::new(
            "rounded_triangle",
            "An arrowhead for a line's end, `size` long, opening at \
             `angle` radians, with corners rounded by `radius`.",
            &[
                ("size", Number),
                ("angle", Number),
                ("radius", Number),
            ],
            Obj,
            |_, args| {
                let size = args.number()?;
                let angle = args.number()?;
                let radius = args.number()?;
                if size < 0.0 || radius < 0.0 {
                    return args
                        .needs("a size and radius of 0 or more");
                }
                if !(angle > 0.0 && angle < PI) {
                    return args.needs("an angle between 0 and pi");
                }
                let tip = Tip::rounded_triangle(size, angle, radius);
                Ok(new(Kind::Tip(tip)))
            },
        ),
        Function::new(
            "rgb",
            "A colour from its red, green and blue, each a whole number \
             from 0 to 255.",
            &[("red", Number), ("green", Number), ("blue", Number)],
            COLOR,
            |_, args| {
                let mut part = || {
                    let part = args.number()?;
                    if part.fract() == 0.0
                        && (0.0..=255.0).contains(&part)
                    {
                        Ok(part as u8)
                    } else {
                        args.needs("whole numbers from 0 to 255")
                    }
                };
                let color =
                    Color::from_rgb8(part()?, part()?, part()?);
                let color =
                    scenery_expr::Value::Color(color.components);
                Ok(Value::Expr(color.into()))
            },
        ),
    ]
}

fn new(kind: Kind) -> Value {
    Value::Object(Object::new(kind))
}

/// Set one property on the object a method is called on.
fn set(
    args: &mut Args<'_>,
    property: impl FnOnce(&mut Args<'_>) -> Result<Property, Error>,
) -> Result<Value, Error> {
    let object = args.object()?;
    let property = property(args)?;
    Ok(Value::Object(object.with(property)?))
}

fn tip(args: &mut Args<'_>) -> Result<Tip, Error> {
    match args.object()?.as_tip() {
        Some(tip) => Ok(tip),
        None => args.needs("a tip, as rounded_triangle(..) gives"),
    }
}

fn property(
    cx: &Cx<'_>,
    args: &mut Args<'_>,
) -> Result<Value, Error> {
    let (of, name) = (args.addend()?, args.text()?);
    if let Value::Object(object) = of {
        let property = cx.script.property(&object, &name)?;
        return Ok(Value::Expr(property));
    }
    let is_point = of
        .to_expr()
        .is_some_and(|of| of.value_type() == Ok(ExprType::Vector));
    let axis = match &*name {
        "x" if is_point => Axis::X,
        "y" if is_point => Axis::Y,
        _ => {
            return Err(Error::Property {
                object: of.kind(),
                property: name,
            });
        }
    };
    if let Value::Expr(point) = &of
        && let Some(part) = cx.script.part(point, axis)?
    {
        return Ok(Value::Expr(part));
    }
    calculate(&[of], |point| match axis {
        Axis::X => point[0].x(),
        Axis::Y => point[0].y(),
    })
}

fn property_functions() -> Vec<Function> {
    use Type::{Numbers, Object as Obj, Text};
    macro_rules! input {
        ($name:literal, $doc:literal, $takes:expr, $property:ident) => {
            Function::new(
                $name,
                $doc,
                &[("object", Obj), ($name, $takes)],
                Obj,
                |_, args| {
                    set(args, |args| {
                        Ok(Property::$property(args.input()?))
                    })
                },
            )
        };
    }
    vec![
        Function::new(
            "property",
            "The property `name` of an object in the scene, or `x` or `y` \
             of a point. An object's can be animated with `to`, and what \
             is calculated from it follows it.",
            &[("of", Type::ObjectOrPoint), ("name", Text)],
            Type::Any,
            property,
        ),
        input!(
            "position",
            "Set where the object is, with y up.",
            POINT,
            Position
        ),
        input!(
            "scale",
            "Set how large the object is; 1 is its own size.",
            NUMBER,
            Scale
        ),
        input!(
            "rotation",
            "Set how far the object is turned, in radians \
             counterclockwise.",
            NUMBER,
            Rotation
        ),
        input!(
            "opacity",
            "Set how visible the object is, from 0 to 1.",
            NUMBER,
            Opacity
        ),
        input!("fill", "Set the colour inside.", COLOR, Fill),
        input!(
            "reveal",
            "Set how much of a line is drawn, from 0 to 1.",
            NUMBER,
            Reveal
        ),
        input!(
            "end_offset",
            "Set how far before its end a line stops.",
            NUMBER,
            EndOffset
        ),
        input!("font_size", "Set the text's size.", NUMBER, FontSize),
        input!(
            "tabular_numbers",
            "Set whether every digit is as wide, so that changing numbers \
             don't shake.",
            BOOL,
            TabularNumbers
        ),
        Function::new(
            "stroke",
            "Set the outline's colour and width.",
            &[("object", Obj), ("color", COLOR), ("width", NUMBER)],
            Obj,
            |_, args| {
                set(args, |args| {
                    let (color, width) =
                        (args.input()?, args.input()?);
                    Ok(Property::Stroke { color, width })
                })
            },
        ),
        Function::new(
            "line_dash",
            "Set the lengths of the dashes and gaps, in turn.",
            &[("object", Obj), ("lengths", Numbers)],
            Obj,
            |_, args| {
                set(args, |args| {
                    let lengths = args.numbers()?;
                    let valid = lengths.iter().all(|length| {
                        *length >= 0.0 && length.is_finite()
                    });
                    let total: f64 = lengths.iter().sum();
                    if !valid
                        || !lengths.is_empty()
                            && total < SHORTEST_DASH
                    {
                        return args.needs(
                            "lengths of 0 or more, that add up to at \
                             least 0.01",
                        );
                    }
                    Ok(Property::LineDash(lengths))
                })
            },
        ),
        Function::new(
            "start_tip",
            "Draw a tip at the line's start.",
            &[("object", Obj), ("tip", Obj)],
            Obj,
            |_, args| {
                set(args, |args| Ok(Property::StartTip(tip(args)?)))
            },
        ),
        Function::new(
            "end_tip",
            "Draw a tip at the line's end.",
            &[("object", Obj), ("tip", Obj)],
            Obj,
            |_, args| {
                set(args, |args| Ok(Property::EndTip(tip(args)?)))
            },
        ),
        Function::new(
            "align",
            "Set which side of the text its position is on: \"left\", \
             \"center\" or \"right\".",
            &[("object", Obj), ("side", Text)],
            Obj,
            |_, args| {
                set(args, |args| {
                    Ok(Property::Align(match &*args.text()? {
                        "left" => TextAlign::Left,
                        "center" => TextAlign::Center,
                        "right" => TextAlign::Right,
                        _ => {
                            return args.needs(
                                "\"left\", \"center\" or \"right\"",
                            );
                        }
                    }))
                })
            },
        ),
        Function::new(
            "style",
            "Set everything set on a style. What is set later wins.",
            &[("object", Obj), ("style", Obj)],
            Obj,
            |_, args| {
                let (object, style) =
                    (args.object()?, args.object()?);
                match object.with_style(style) {
                    Some(object) => Ok(Value::Object(object?)),
                    None => {
                        args.needs("a style, as text_style() gives")
                    }
                }
            },
        ),
    ]
}

fn animation_functions() -> Vec<Function> {
    use Type::{
        Animation as Anim, Animations, Any, Duration as Time,
    };
    vec![
        Function::new(
            "s",
            "This many seconds.",
            &[("seconds", Type::Number)],
            Time,
            |_, args| seconds(args, 1.0),
        ),
        Function::new(
            "ms",
            "This many milliseconds.",
            &[("milliseconds", Type::Number)],
            Time,
            |_, args| seconds(args, 1000.0),
        ),
        Function::new(
            "to",
            "Change a signal, or a property of an object in the scene, \
             to a value over time.",
            &[("target", Any), ("value", Any)],
            Anim,
            |cx, args| {
                let Value::Expr(expr) = args.any()? else {
                    return Err(Error::NotAnimatable);
                };
                let animatable = cx
                    .script
                    .animatable(&expr)
                    .ok_or(Error::NotAnimatable)?;
                match animatable.to(fixed(args)?) {
                    Some(change) => Ok(Value::Animation(change)),
                    None => args
                        .needs("a value of the type that it changes"),
                }
            },
        ),
        Function::new(
            "over",
            "Set how long an animation takes; for a group, how long each \
             change inside takes unless it sets its own.",
            &[("animation", Anim), ("duration", Time)],
            Anim,
            |_, args| {
                let animation = args.animation()?;
                Ok(Value::Animation(
                    animation.over(args.duration()?)?,
                ))
            },
        ),
        Function::new(
            "ease",
            "Set the curve an animation follows.",
            &[("animation", Anim), ("ease", Type::Ease)],
            Anim,
            |_, args| {
                let animation = args.animation()?;
                Ok(Value::Animation(animation.ease(args.ease()?)?))
            },
        ),
        Function::new(
            "wait",
            "A pause.",
            &[("duration", Time)],
            Anim,
            |_, args| {
                Ok(Value::Animation(Animation::wait(
                    args.duration()?,
                )))
            },
        ),
        Function::new(
            "chain",
            "Run animations one after another.",
            &[("animations", Animations)],
            Anim,
            |_, args| {
                Ok(Value::Animation(Animation::chain(
                    args.animations()?,
                )?))
            },
        ),
        Function::new(
            "all",
            "Start animations together.",
            &[("animations", Animations)],
            Anim,
            |_, args| {
                Ok(Value::Animation(Animation::all(
                    args.animations()?,
                )?))
            },
        ),
        Function::new(
            "any",
            "Start animations together. What comes next starts when the \
             shortest ends, while the others finish.",
            &[("animations", Animations)],
            Anim,
            |_, args| {
                Ok(Value::Animation(Animation::any(
                    args.animations()?,
                )?))
            },
        ),
        Function::new(
            "flow",
            "Start animations `interval` apart.",
            &[("interval", Time), ("animations", Animations)],
            Anim,
            |_, args| {
                let interval = args.duration()?;
                Ok(Value::Animation(Animation::flow(
                    interval,
                    args.animations()?,
                )?))
            },
        ),
    ]
}

fn seconds(
    args: &mut Args<'_>,
    per_second: f64,
) -> Result<Value, Error> {
    let seconds = args.number()? / per_second;
    if !(0.0..=LONGEST).contains(&seconds) {
        return args.needs("a time from 0 to a day");
    }
    match Duration::try_from_secs_f64(seconds) {
        Ok(duration) => Ok(Value::Duration(duration)),
        Err(_) => args.needs("a time from 0 to a day"),
    }
}

/// The result of an operation on `values`: a fixed value if they all are,
/// otherwise an expression.
fn calculate(
    values: &[Value],
    operation: impl FnOnce(&[Expr]) -> Expr,
) -> Result<Value, Error> {
    let operands: Vec<Expr> =
        values.iter().filter_map(Value::to_expr).collect();
    let expr = operation(&operands);
    expr.value_type()?;
    if let Some(value) = Value::fixed(&expr) {
        return Ok(value.into());
    }
    if expr.depth() > MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    Ok(Value::Expr(expr))
}

/// Take `N` values of any type and [`calculate`] with them.
fn operate<const N: usize>(
    args: &mut Args<'_>,
    operation: impl FnOnce(&[Expr; N]) -> Expr,
) -> Result<Value, Error> {
    let mut values = Vec::with_capacity(N);
    for _ in 0..N {
        values.push(args.any()?);
    }
    calculate(&values, |operands| match operands.try_into() {
        Ok(operands) => operation(operands),
        Err(_) => unreachable!("`any` takes only what converts"),
    })
}

/// `add` also adds to the scene, as `scene.add(..)`; languages differ in
/// whether two functions can share a name.
fn add(cx: &Cx<'_>, args: &mut Args<'_>) -> Result<Value, Error> {
    let first = args.addend()?;
    if let Value::Object(object) = first {
        if !object.is_scene() {
            return args.needs("a scene, or two values, to add to");
        }
        let Value::Object(object) = args.addend()? else {
            return args.needs("an object to add to the scene");
        };
        return Ok(Value::Object(cx.script.add(object)?));
    }
    let values = [first, args.addend()?];
    if matches!(values[1], Value::Object(_)) {
        return args.needs("the scene first, to add an object to");
    }
    let is_text = |value: &Value| {
        value.to_expr().is_some_and(|expr| {
            expr.value_type() == Ok(ExprType::Text)
        })
    };
    if values.iter().any(is_text) {
        return Err(Unrecorded::Text.into());
    }
    calculate(&values, |operands| &operands[0] + &operands[1])
}

fn operations() -> Vec<Function> {
    use Type::{Any, Inputs, Text};
    macro_rules! operation {
        ($name:literal, $doc:literal, [$($operand:ident),+], $returns:expr, $run:expr) => {
            Function::new(
                $name,
                $doc,
                &[$((stringify!($operand), Any)),+],
                $returns,
                |_, args| operate(args, |[$($operand),+]| $run),
            )
        };
    }
    vec![
        Function::new(
            "add",
            "Add an object to the scene, giving it back to animate and \
             follow, or two numbers or points together.",
            &[("a", Type::Addend), ("b", Type::Addend)],
            Any,
            add,
        ),
        operation!("sub", "`a - b`.", [a, b], Any, a - b),
        operation!(
            "mul",
            "`a * b`; a point can be scaled.",
            [a, b],
            Any,
            a * b
        ),
        operation!("div", "`a / b`.", [a, b], Any, a / b),
        operation!("neg", "`-a`.", [a], Any, -a),
        operation!(
            "sin",
            "The sine of an angle in radians.",
            [angle],
            NUMBER,
            angle.sin()
        ),
        operation!(
            "cos",
            "The cosine of an angle in radians.",
            [angle],
            NUMBER,
            angle.cos()
        ),
        operation!("lt", "Whether `a < b`.", [a, b], BOOL, a.lt(b)),
        operation!("le", "Whether `a <= b`.", [a, b], BOOL, a.le(b)),
        operation!("gt", "Whether `a > b`.", [a, b], BOOL, a.gt(b)),
        operation!("ge", "Whether `a >= b`.", [a, b], BOOL, a.ge(b)),
        operation!(
            "eq",
            "Whether two numbers or bools are equal.",
            [a, b],
            BOOL,
            a.eq(b)
        ),
        operation!(
            "ne",
            "Whether two numbers or bools differ.",
            [a, b],
            BOOL,
            a.ne(b)
        ),
        operation!(
            "and",
            "Whether both are true.",
            [a, b],
            BOOL,
            select(a, b, false)
        ),
        operation!(
            "or",
            "Whether either is true.",
            [a, b],
            BOOL,
            select(a, true, b)
        ),
        operation!(
            "select",
            "`a` while `condition` is true, otherwise `b`: an `if` that is \
             asked again on every frame.",
            [condition, a, b],
            Any,
            select(condition, a, b)
        ),
        operation!(
            "lerp",
            "The number, point or colour `t` of the way from `a` to `b`.",
            [a, b, t],
            Any,
            lerp(a, b, t)
        ),
        Function::new(
            "fmt",
            "A text with each number in place of a `{}`, or of a `{:.2}` \
             for two decimals. Several numbers go in a list.",
            &[("template", Text), ("numbers", Inputs)],
            TEXT,
            |_, args| {
                let template = args.text()?;
                let numbers = args.inputs()?;
                calculate(&numbers, |numbers| {
                    format(&template, numbers.iter().cloned())
                })
            },
        ),
    ]
}
