//! Every function a script can call.
use std::f64::consts::PI;
use std::sync::LazyLock;
use std::time::Duration;

use scenery_expr::{Expr, Type as ExprType, format, lerp, select};
use scenery_motiongfx::Spring;
use scenery_motiongfx::canvas::{Color, TextAlign, Tip};

use crate::animation::Axis;
use crate::function::{Args, Cx, Function, Type};
use crate::object::{Kind, Property};
use crate::{
    Animation, Error, Object, ObjectType, Unrecorded, Value, Warning,
};

const NUMBER: Type = Type::Expr(ExprType::Number);
const POINT: Type = Type::Expr(ExprType::Vector);
const COLOR: Type = Type::Expr(ExprType::Color);
const TEXT: Type = Type::Expr(ExprType::Text);
const BOOL: Type = Type::Expr(ExprType::Bool);
const FIXED_NUMBER: Type = Type::Fixed(ExprType::Number);
const FIXED_TEXT: Type = Type::Fixed(ExprType::Text);

const SCENE: Type = Type::Object(ObjectType::Scene);
const TIP: Type = Type::Object(ObjectType::Tip);
const DRAWN: &[ObjectType] = ObjectType::DRAWN;
const FILLED: &[ObjectType] =
    &[ObjectType::Circle, ObjectType::Text, ObjectType::TextStyle];
const FADED: &[ObjectType] = &[
    ObjectType::Circle,
    ObjectType::Line,
    ObjectType::Text,
    ObjectType::TextStyle,
];
const LINE: &[ObjectType] = &[ObjectType::Line];
const TEXTS: &[ObjectType] =
    &[ObjectType::Text, ObjectType::TextStyle];

/// Every type a value, and so a signal, can have.
const VALUES: [ExprType; 5] = [
    ExprType::Number,
    ExprType::Vector,
    ExprType::Color,
    ExprType::Text,
    ExprType::Bool,
];
/// Every type a property of an object in the scene can have.
const PROPERTIES: [ExprType; 4] = [
    ExprType::Number,
    ExprType::Vector,
    ExprType::Color,
    ExprType::Text,
];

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
        functions.extend(spring_functions());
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
    use Type::{Animations, Any, Ease, Nothing};
    vec![
        Function::new(
            "scene",
            "The scene to add objects to. A script makes one.",
            &[],
            SCENE,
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
                ("scene", SCENE),
                ("duration", Type::Duration),
                ("ease", Ease),
            ],
            Nothing,
            |cx, args| {
                args.object()?;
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
            &[("scene", SCENE), ("animations", Animations)],
            Nothing,
            |cx, args| {
                args.object()?;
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
        )
        .used_with(VALUES, |value| {
            ([("initial", Type::Fixed(value))], Type::Signal(value))
        }),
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
    use Type::Object;
    vec![
        Function::new(
            "circle",
            "A circle, centred on its position.",
            &[("radius", NUMBER)],
            Object(ObjectType::Circle),
            |_, args| {
                let radius = args.expr()?;
                Ok(new(Kind::Circle { radius }))
            },
        ),
        Function::new(
            "line",
            "A straight line between two points. Give it a stroke.",
            &[("start", POINT), ("end", POINT)],
            Object(ObjectType::Line),
            |_, args| {
                let (start, end) = (args.expr()?, args.expr()?);
                Ok(new(Kind::Line { start, end }))
            },
        ),
        Function::new(
            "text",
            "Text, with its top at its position.",
            &[("content", TEXT)],
            Object(ObjectType::Text),
            |_, args| {
                let content = args.expr()?;
                Ok(new(Kind::Text { content }))
            },
        ),
        Function::new(
            "text_style",
            "Settings for texts to share through `style`.",
            &[],
            Object(ObjectType::TextStyle),
            |_, _| Ok(new(Kind::TextStyle)),
        ),
        Function::new(
            "rounded_triangle",
            "An arrowhead for a line's end, `size` long, opening at \
             `angle` radians, with corners rounded by `radius`.",
            &[
                ("size", FIXED_NUMBER),
                ("angle", FIXED_NUMBER),
                ("radius", FIXED_NUMBER),
            ],
            TIP,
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
            &[
                ("red", FIXED_NUMBER),
                ("green", FIXED_NUMBER),
                ("blue", FIXED_NUMBER),
            ],
            Type::Fixed(ExprType::Color),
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
        None => unreachable!("`object` checked its type"),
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

/// A function that gives an object like the one it is called on, with
/// something set.
fn setter(
    name: &'static str,
    doc: &'static str,
    on: &'static [ObjectType],
    sets: &[(&'static str, Type)],
    run: fn(&Cx<'_>, &mut Args<'_>) -> Result<Value, Error>,
) -> Function {
    let parameters = |object| {
        let mut parameters = vec![("object", object)];
        parameters.extend_from_slice(sets);
        parameters
    };
    let any = Type::OneOf(on);
    Function::new(name, doc, &parameters(any), any, run)
        .used_with(on.iter().copied().map(Type::Object), |object| {
            (parameters(object), object)
        })
}

fn property_functions() -> Vec<Function> {
    use Type::Numbers;
    macro_rules! expr {
        ($name:literal, $doc:literal, $on:expr, $takes:expr, $property:ident) => {
            setter($name, $doc, $on, &[($name, $takes)], |_, args| {
                set(args, |args| {
                    Ok(Property::$property(args.expr()?))
                })
            })
        };
    }
    vec![
        Function::new(
            "property",
            "The property `name` of an object in the scene, or `x` or `y` \
             of a point. An object's can be animated with `to`, and what \
             is calculated from it follows it.",
            &[("of", Type::ObjectOrPoint), ("name", FIXED_TEXT)],
            Type::Any,
            property,
        )
        .used_with(DRAWN.iter().copied().map(Type::Object), |of| {
            ([("of", of), ("name", FIXED_TEXT)], Type::Any)
        })
        .used_as(
            &[
                ("of", Type::Property(ExprType::Vector)),
                ("name", FIXED_TEXT),
            ],
            Type::Property(ExprType::Number),
        )
        .used_as(&[("of", POINT), ("name", FIXED_TEXT)], NUMBER),
        expr!(
            "position",
            "Set where the object is, with y up.",
            DRAWN,
            POINT,
            Position
        ),
        expr!(
            "scale",
            "Set how large the object is; 1 is its own size.",
            DRAWN,
            NUMBER,
            Scale
        ),
        expr!(
            "rotation",
            "Set how far the object is turned, in radians \
             counterclockwise.",
            DRAWN,
            NUMBER,
            Rotation
        ),
        expr!(
            "opacity",
            "Set how visible the object is, from 0 to 1.",
            FADED,
            NUMBER,
            Opacity
        ),
        expr!(
            "fill",
            "Set the colour inside.",
            FILLED,
            COLOR,
            Fill
        ),
        expr!(
            "reveal",
            "Set how much of a line is drawn, from 0 to 1.",
            LINE,
            NUMBER,
            Reveal
        ),
        expr!(
            "end_offset",
            "Set how far before its end a line stops.",
            LINE,
            NUMBER,
            EndOffset
        ),
        expr!(
            "font_size",
            "Set the text's size.",
            TEXTS,
            NUMBER,
            FontSize
        ),
        expr!(
            "tabular_numbers",
            "Set whether every digit is as wide, so that changing numbers \
             don't shake.",
            TEXTS,
            BOOL,
            TabularNumbers
        ),
        setter(
            "stroke",
            "Set the outline's colour and width.",
            DRAWN,
            &[("color", COLOR), ("width", NUMBER)],
            |_, args| {
                set(args, |args| {
                    let (color, width) =
                        (args.expr()?, args.expr()?);
                    Ok(Property::Stroke { color, width })
                })
            },
        ),
        setter(
            "line_dash",
            "Set the lengths of the dashes and gaps, in turn.",
            LINE,
            &[("lengths", Numbers)],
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
        setter(
            "start_tip",
            "Draw a tip at the line's start.",
            LINE,
            &[("tip", TIP)],
            |_, args| {
                set(args, |args| Ok(Property::StartTip(tip(args)?)))
            },
        ),
        setter(
            "end_tip",
            "Draw a tip at the line's end.",
            LINE,
            &[("tip", TIP)],
            |_, args| {
                set(args, |args| Ok(Property::EndTip(tip(args)?)))
            },
        ),
        setter(
            "align",
            "Set which side of the text its position is on: \"left\", \
             \"center\" or \"right\".",
            TEXTS,
            &[("side", FIXED_TEXT)],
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
        setter(
            "style",
            "Set everything set on a style. What is set later wins.",
            &[ObjectType::Text],
            &[("style", Type::Object(ObjectType::TextStyle))],
            |_, args| {
                let (object, style) =
                    (args.object()?, args.object()?);
                Ok(Value::Object(object.with_style(style)?))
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
            &[("seconds", FIXED_NUMBER)],
            Time,
            |_, args| seconds(args, 1.0),
        ),
        Function::new(
            "ms",
            "This many milliseconds.",
            &[("milliseconds", FIXED_NUMBER)],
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
        )
        .used_with(VALUES, |value| {
            let target = Type::Signal(value);
            ([("target", target), ("value", Type::Fixed(value))], Anim)
        })
        .used_with(PROPERTIES, |value| {
            let target = Type::Property(value);
            ([("target", target), ("value", Type::Fixed(value))], Anim)
        }),
        Function::new(
            "over",
            "Set how long an animation takes; for a group, how long each \
             change inside takes unless it sets its own.",
            &[("animation", Anim), ("duration", Time)],
            Anim,
            |cx, args| {
                let animation = args.animation()?;
                let used = animation.uses_duration();
                let animation = animation.over(args.duration()?)?;
                cx.check(Warning::UnusedDuration, used);
                Ok(Value::Animation(animation))
            },
        ),
        Function::new(
            "ease",
            "Set the curve an animation follows.",
            &[("animation", Anim), ("ease", Type::Ease)],
            Anim,
            |cx, args| {
                let animation = args.animation()?;
                let used = animation.uses_ease();
                let animation = animation.ease(args.ease()?)?;
                cx.check(Warning::UnusedEase, used);
                Ok(Value::Animation(animation))
            },
        ),
        Function::new(
            "interrupt",
            "Let an animation, or each change in a group, take over from \
             an earlier one of the same signal or property that is still \
             running, starting from the value it has reached.",
            &[("animation", Anim)],
            Anim,
            |_, args| {
                Ok(Value::Animation(args.animation()?.interrupt()))
            },
        ),
        Function::new(
            "back",
            "After an animation, return all it changes to how it was. \
             Timing set after this is for the return.",
            &[("animation", Anim)],
            Anim,
            |_, args| {
                Ok(Value::Animation(args.animation()?.back()?))
            },
        ),
        Function::new(
            "delay",
            "Start an animation this much later.",
            &[("animation", Anim), ("duration", Time)],
            Anim,
            |_, args| {
                let animation = args.animation()?;
                Ok(Value::Animation(
                    animation.delay(args.duration()?)?,
                ))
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

fn spring_functions() -> Vec<Function> {
    vec![
        Function::new(
            "spring",
            "Move with a spring, which decides how long an animation \
             takes and the curve it follows.",
            &[
                ("animation", Type::Animation),
                ("spring", Type::Spring),
            ],
            Type::Animation,
            |_, args| {
                let animation = args.animation()?;
                Ok(Value::Animation(
                    animation.spring(args.spring()?)?,
                ))
            },
        ),
        Function::new(
            "timed",
            "A spring that settles in exactly this long. It overshoots \
             a little unless `bounce` is set.",
            &[("duration", Type::Duration)],
            Type::Spring,
            |_, args| {
                let spring = Spring::timed(args.duration()?);
                checked(
                    args,
                    spring,
                    "a time above 0, up to an hour",
                )
            },
        )
        .within("Spring"),
        Function::new(
            "physical",
            "A spring as fast as its stiffness makes it, such as 158 to \
             swing in half a second. It overshoots a little unless \
             `bounce` is set.",
            &[("stiffness", FIXED_NUMBER)],
            Type::Spring,
            |_, args| {
                let spring = Spring::physical(args.number()?);
                checked(
                    args,
                    spring,
                    "a stiffness above 0, that settles within an hour",
                )
            },
        )
        .within("Spring"),
        Function::new(
            "bounce",
            "Set how much a spring overshoots, from 0 for not at all to \
             1 for the most. Below 0, down to -1, it settles more slowly.",
            &[("spring", Type::Spring), ("bounce", FIXED_NUMBER)],
            Type::Spring,
            |_, args| {
                let spring = args.spring()?;
                let bounce = args.number()?;
                let spring: Spring = match spring {
                    Spring::Physical(spring) => {
                        spring.bounce(bounce).into()
                    }
                    Spring::Timed(spring) => {
                        spring.bounce(bounce).into()
                    }
                };
                checked(args, spring, "a bounce from -1 to 1")
            },
        ),
    ]
}

/// `spring`, or an error saying what the function needs if its settings
/// can't be used. Checked where they are set, as `compile` would only find
/// them at the end of the script.
fn checked(
    args: &Args<'_>,
    spring: impl Into<Spring>,
    needs: &'static str,
) -> Result<Value, Error> {
    let spring = spring.into();
    match spring.prepare() {
        Ok(_) => Ok(Value::Spring(spring)),
        Err(_) => args.needs(needs),
    }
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
        if object.object_type() != ObjectType::Scene {
            return args.needs("a scene, or two values, to add to");
        }
        let objects = args.unchecked();
        add_objects(cx, args, &objects)?;
        return Ok(objects);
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

/// Add an object, or every one in a list, to the scene.
fn add_objects(
    cx: &Cx<'_>,
    args: &Args<'_>,
    objects: &Value,
) -> Result<(), Error> {
    match objects {
        Value::Object(object) => cx.script.add(object),
        Value::List(objects) => objects
            .iter()
            .try_for_each(|objects| add_objects(cx, args, objects)),
        _ => args.needs("an object, or a list of them, to add"),
    }
}

fn operations() -> Vec<Function> {
    use Type::{Any, Exprs};
    macro_rules! operation {
        ($name:literal, $doc:literal, [$($operand:ident),+], [$([$($takes:ident),+] => $returns:ident),+ $(,)?], $run:expr) => {
            {
                const NAMES: &[&str] = &[$(stringify!($operand)),+];
                Function::new(
                    $name,
                    $doc,
                    &[$((stringify!($operand), Any)),+],
                    Any,
                    |_, args| operate(args, |[$($operand),+]| $run),
                )
                $(.used_as(
                    &NAMES.iter().copied().zip([$($takes),+]).collect::<Vec<_>>(),
                    $returns,
                ))+
            }
        };
    }
    vec![
        Function::new(
            "add",
            "Add an object or a list of them to the scene, giving back \
             the same, or two numbers or points together.",
            &[("a", Type::Addend), ("b", Type::Addend)],
            Any,
            add,
        )
        .used_with(DRAWN.iter().copied().map(Type::Object), |object| {
            ([("scene", SCENE), ("object", object)], object)
        })
        .used_as(
            &[("scene", SCENE), ("objects", Type::Objects)],
            Type::Objects,
        )
        .used_with([NUMBER, POINT], |value| {
            ([("a", value), ("b", value)], value)
        }),
        operation!(
            "sub",
            "`a - b`.",
            [a, b],
            [
                [NUMBER, NUMBER] => NUMBER,
                [POINT, POINT] => POINT,
            ],
            a - b
        ),
        operation!(
            "mul",
            "`a * b`; a point can be scaled.",
            [a, b],
            [
                [NUMBER, NUMBER] => NUMBER,
                [POINT, NUMBER] => POINT,
                [NUMBER, POINT] => POINT,
            ],
            a * b
        ),
        operation!(
            "div",
            "`a / b`.",
            [a, b],
            [
                [NUMBER, NUMBER] => NUMBER,
                [POINT, NUMBER] => POINT,
            ],
            a / b
        ),
        operation!(
            "neg",
            "`-a`.",
            [a],
            [
                [NUMBER] => NUMBER,
                [POINT] => POINT,
            ],
            -a
        ),
        operation!(
            "sin",
            "The sine of an angle in radians.",
            [angle],
            [[NUMBER] => NUMBER],
            angle.sin()
        ),
        operation!(
            "cos",
            "The cosine of an angle in radians.",
            [angle],
            [[NUMBER] => NUMBER],
            angle.cos()
        ),
        operation!(
            "lt",
            "Whether `a < b`.",
            [a, b],
            [[NUMBER, NUMBER] => BOOL],
            a.lt(b)
        ),
        operation!(
            "le",
            "Whether `a <= b`.",
            [a, b],
            [[NUMBER, NUMBER] => BOOL],
            a.le(b)
        ),
        operation!(
            "gt",
            "Whether `a > b`.",
            [a, b],
            [[NUMBER, NUMBER] => BOOL],
            a.gt(b)
        ),
        operation!(
            "ge",
            "Whether `a >= b`.",
            [a, b],
            [[NUMBER, NUMBER] => BOOL],
            a.ge(b)
        ),
        operation!(
            "eq",
            "Whether two numbers or bools are equal.",
            [a, b],
            [
                [NUMBER, NUMBER] => BOOL,
                [BOOL, BOOL] => BOOL,
            ],
            a.eq(b)
        ),
        operation!(
            "ne",
            "Whether two numbers or bools differ.",
            [a, b],
            [
                [NUMBER, NUMBER] => BOOL,
                [BOOL, BOOL] => BOOL,
            ],
            a.ne(b)
        ),
        operation!(
            "and",
            "Whether both are true.",
            [a, b],
            [[BOOL, BOOL] => BOOL],
            select(a, b, false)
        ),
        operation!(
            "or",
            "Whether either is true.",
            [a, b],
            [[BOOL, BOOL] => BOOL],
            select(a, true, b)
        ),
        operation!(
            "select",
            "`a` while `condition` is true, otherwise `b`: an `if` that is \
             asked again on every frame.",
            [condition, a, b],
            [
                [BOOL, NUMBER, NUMBER] => NUMBER,
                [BOOL, POINT, POINT] => POINT,
                [BOOL, COLOR, COLOR] => COLOR,
                [BOOL, TEXT, TEXT] => TEXT,
                [BOOL, BOOL, BOOL] => BOOL,
            ],
            select(condition, a, b)
        ),
        operation!(
            "lerp",
            "The number, point or colour `t` of the way from `a` to `b`.",
            [a, b, t],
            [
                [NUMBER, NUMBER, NUMBER] => NUMBER,
                [POINT, POINT, NUMBER] => POINT,
                [COLOR, COLOR, NUMBER] => COLOR,
            ],
            lerp(a, b, t)
        ),
        Function::new(
            "fmt",
            "A text with each number in place of a `{}`, or of a `{:.2}` \
             for two decimals. Several numbers go in a list.",
            &[("template", FIXED_TEXT), ("numbers", Exprs)],
            TEXT,
            |_, args| {
                let template = args.text()?;
                let numbers = args.exprs()?;
                calculate(&numbers, |numbers| {
                    format(&template, numbers.iter().cloned())
                })
            },
        ),
    ]
}
