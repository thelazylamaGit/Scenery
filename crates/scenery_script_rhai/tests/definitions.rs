//! `scenery.d.rhai`, which tells editors what scripts can use.
use std::collections::BTreeMap;
use std::path::Path;
use std::{env, fs};

use scenery_expr::Type as Expr;
use scenery_script::{
    ObjectType, Signature, Type, eases, function, functions, presets,
};

/// Set to write the file instead of checking it.
const UPDATE: &str = "UPDATE_DEFINITIONS";

const HEADER: &str = "\
module static;

// What Scenery adds to Rhai, for editors. Made from the list of functions in
// `scenery_script`, so don't edit it: change the list, then run
// `UPDATE_DEFINITIONS=1 cargo test -p scenery_script_rhai --test definitions`.
";

/// The types that aren't one type of object, with what each is. A plain name
/// is a plain value; what follows it says what more it can be.
const VALUES: [(&str, &str, &str); 25] = [
    ("Number", "int | float", "A number."),
    ("Point", "[Number]", "A point, as `[x, y]`."),
    ("Color", "...", "A colour, as `rgb(225, 50, 56)`."),
    (
        "NumberExpr",
        "Number | NumberSignal | NumberProperty",
        "A number, a signal or property that is one, or a \
         calculation from them, as `radius * 2`.",
    ),
    (
        "PointExpr",
        "[NumberExpr] | PointSignal | PointProperty",
        "A point, a signal or property that is one, or a \
         calculation from them, as `[radius, 0]`.",
    ),
    (
        "ColorExpr",
        "Color | ColorSignal | ColorProperty",
        "A colour, a signal or property that is one, or a \
         calculation from them, as `lerp(RED, BLUE, t)`.",
    ),
    (
        "StringExpr",
        "String | StringSignal | StringProperty",
        "A text, a signal or property that is one, or what `fmt` \
         gives.",
    ),
    (
        "BoolExpr",
        "bool | BoolSignal",
        "`true` or `false`, a signal that is one, or a comparison, \
         as `radius > 4`.",
    ),
    (
        "Expr",
        "NumberExpr | PointExpr | ColorExpr | StringExpr | BoolExpr",
        "A value of any type, a signal or property, or a \
         calculation from them.",
    ),
    (
        "Printable",
        "Number | bool | String | [?]",
        "What can be printed: not a signal, a property or a \
         calculation from them, as those change.",
    ),
    (
        "NumberSignal",
        "...",
        "A number to animate with `to`, as `signal(3)`.",
    ),
    (
        "PointSignal",
        "...",
        "A point to animate with `to`, as `signal([0, 50])`.",
    ),
    (
        "ColorSignal",
        "...",
        "A colour to animate with `to`, as `signal(RED)`.",
    ),
    (
        "StringSignal",
        "...",
        "A text to change with `to`, as `signal(\"a\")`.",
    ),
    (
        "BoolSignal",
        "...",
        "A bool to change with `to`, as `signal(true)`.",
    ),
    (
        "NumberProperty",
        "...",
        "A number of an object in the scene, to animate with `to`, \
         as `dot.radius`.",
    ),
    (
        "PointProperty",
        "...",
        "A point of an object in the scene, to animate with `to`, \
         as `dot.position`. So can its `x` and `y` be.",
    ),
    (
        "ColorProperty",
        "...",
        "A colour of an object in the scene, to animate with `to`, \
         as `dot.fill`.",
    ),
    (
        "StringProperty",
        "...",
        "A text of an object in the scene, to change with `to`, as \
         `label.content`.",
    ),
    (
        "Animation",
        "...",
        "A change, or several, as `radius.to(4)` or `chain([..])`.",
    ),
    (
        "Duration",
        "...",
        "How long something takes, as `s(2)` or `ms(100)`.",
    ),
    (
        "Ease",
        "...",
        "The curve a change follows, as `ease::linear`.",
    ),
    (
        "Spring",
        "...",
        "The spring a change follows, as `Spring::timed(ms(500))` or \
         `presets::SNAPPY`.",
    ),
    (
        "Function",
        "...",
        "A function of the script, as `|x| x * 2`.",
    ),
    (
        "Object",
        "Circle | Line | Text",
        "An object to draw: a circle, line or text.",
    ),
];

/// Rhai's own functions that aren't methods. An editor would underline them
/// as unknown; it doesn't look methods up.
const RHAI: [(&str, &str); 4] = [
    ("Half a turn in radians, 3.14159...", "fn PI() -> float;"),
    (
        "The base of natural logarithms, 2.71828...",
        "fn E() -> float;",
    ),
    (
        "Print a value to the terminal. One that changes is an error.",
        "fn print(value: Printable) -> ();",
    ),
    (
        "Print a value to the terminal as code would write it.",
        "fn debug(value: Printable) -> ();",
    ),
];

/// The operators, and the functions that do the same. Only the operators are
/// listed, as `r.lt(4)` would otherwise be suggested beside `r < 4`.
const OPERATORS: [(&str, &str); 11] = [
    ("+", "add"),
    ("-", "sub"),
    ("*", "mul"),
    ("/", "div"),
    ("-", "neg"),
    ("<", "lt"),
    ("<=", "le"),
    (">", "gt"),
    (">=", "ge"),
    ("==", "eq"),
    ("!=", "ne"),
];

/// Rhai's own arithmetic. Without it, `2 * 3` would seem to be a
/// `NumberExpr`, and so not to fit `s(2 * 3)`.
fn arithmetic() -> Vec<String> {
    let mut operators = Vec::new();
    for fixed in ["int", "float"] {
        operators.push(format!("op -({fixed}) -> {fixed};\n"));
    }
    for symbol in ["+", "-", "*", "/", "%"] {
        for (a, b, gives) in [
            ("int", "int", "int"),
            ("int", "float", "float"),
            ("float", "int", "float"),
            ("float", "float", "float"),
        ] {
            operators
                .push(format!("op {symbol}({a}, {b}) -> {gives};\n"));
        }
    }
    operators
}

fn value_name(value_type: Expr) -> &'static str {
    match value_type {
        Expr::Number => "Number",
        Expr::Bool => "Bool",
        Expr::Text => "String",
        Expr::Vector => "Point",
        Expr::Color => "Color",
    }
}

fn type_name(value_type: Type) -> String {
    match value_type {
        Type::Nothing => "()".into(),
        // Rhai's own name.
        Type::Fixed(Expr::Bool) => "bool".into(),
        Type::Fixed(value) => value_name(value).into(),
        Type::Numbers => "[Number]".into(),
        Type::Expr(value) => format!("{}Expr", value_name(value)),
        Type::Signal(value) => format!("{}Signal", value_name(value)),
        Type::Property(value) => {
            format!("{}Property", value_name(value))
        }
        Type::Exprs => "NumberExpr | [NumberExpr]".into(),
        Type::Object(object) => object.name().into(),
        Type::Objects => "[Object]".into(),
        Type::Animation => "Animation".into(),
        Type::Animations => "[Animation]".into(),
        Type::Duration => "Duration".into(),
        Type::Ease => "Ease".into(),
        Type::Spring => "Spring".into(),
        Type::Any => "Expr".into(),
        Type::Callback => "Function".into(),
        other => panic!("no name for {other}"),
    }
}

/// What a function gives. One that gives any type of value may give a signal
/// or a property, and only the call says which, so an editor shouldn't rule
/// anything out.
fn returned(signature: &Signature) -> String {
    match signature.returns() {
        Type::Any => "?".into(),
        returns => type_name(returns),
    }
}

/// A function's name and signature, without docs.
fn declaration(name: &str, signature: &Signature) -> String {
    let parameters: Vec<_> = signature
        .parameters()
        .iter()
        .map(|parameter| {
            let takes = type_name(parameter.takes());
            format!("{}: {takes}", parameter.name())
        })
        .collect();
    let returns = returned(signature);
    format!("fn {name}({}) -> {returns};", parameters.join(", "))
}

/// Whether this is `scene.add(object)`, which `+` doesn't do.
fn adds_to_scene(signature: &Signature) -> bool {
    signature.parameters()[0].takes()
        == Type::Object(ObjectType::Scene)
}

/// What an operator takes and gives.
fn operator(symbol: &str, signature: &Signature) -> String {
    let takes: Vec<_> = signature
        .parameters()
        .iter()
        .map(|parameter| type_name(parameter.takes()))
        .collect();
    let returns = returned(signature);
    format!("op {symbol}({}) -> {returns};", takes.join(", "))
}

fn ease_module() -> String {
    let mut module = String::from("module ease {\n");
    let mut open = None;
    for ease in eases() {
        if ease.family != open {
            if open.is_some() {
                module.push_str("    }\n");
            }
            if let Some(family) = ease.family {
                module.push_str(&format!("    module {family} {{\n"));
            }
            open = ease.family;
        }
        let indent = if open.is_some() { "    " } else { "" };
        module.push_str(&format!(
            "{indent}    const {}: Ease;\n",
            ease.name
        ));
    }
    if open.is_some() {
        module.push_str("    }\n");
    }
    module + "}"
}

/// The functions in modules, as `Spring::timed`.
fn function_modules() -> Vec<String> {
    let mut modules = BTreeMap::<_, String>::new();
    for function in functions() {
        let Some(module) = function.module() else {
            continue;
        };
        for signature in function.signatures() {
            modules.entry(module).or_default().push_str(&format!(
                "    /// {}\n    {}\n",
                function.doc(),
                declaration(function.name(), signature)
            ));
        }
    }
    modules
        .into_iter()
        .map(|(name, inside)| format!("module {name} {{\n{inside}}}"))
        .collect()
}

fn presets_module() -> String {
    let inside: String = presets()
        .map(|preset| {
            format!(
                "    /// {}\n    const {}: Spring;\n",
                preset.doc, preset.name
            )
        })
        .collect();
    format!("module presets {{\n{inside}}}")
}

fn definitions() -> String {
    let mut entries = Vec::new();
    let mut add = |doc: &str, declaration: String| {
        entries.push(format!("/// {doc}\n{declaration}\n"));
    };
    for (name, is, doc) in VALUES {
        add(doc, format!("type {name} = {is};"));
    }
    for object in ObjectType::ALL {
        let name = object.name();
        add(object.doc(), format!("type {name} = ...;"));
        for property in object.properties() {
            let gives =
                type_name(Type::Property(property.value_type()));
            add(
                property.doc(),
                format!(
                    "fn get {}(object: {name}) -> {gives};",
                    property.name()
                ),
            );
        }
    }
    for axis in ["x", "y"] {
        // Part of a property can be animated on its own; part of a signal
        // can't.
        for (point, part) in [
            ("PointProperty", "NumberProperty"),
            ("PointExpr", "NumberExpr"),
        ] {
            add(
                &format!("The {axis} of a point."),
                format!("fn get {axis}(point: {point}) -> {part};"),
            );
        }
    }
    for function in functions() {
        if function.module().is_some() {
            continue;
        }
        let is_operator = OPERATORS
            .iter()
            .any(|(_, name)| *name == function.name());
        for signature in function.signatures() {
            if is_operator && !adds_to_scene(signature) {
                continue;
            }
            add(
                function.doc(),
                declaration(function.name(), signature),
            );
        }
    }
    for (doc, declaration) in RHAI {
        add(doc, declaration.into());
    }
    add("The curves an animation can follow.", ease_module());
    add("Ready-made springs.", presets_module());
    for module in function_modules() {
        add("Springs to move with.", module);
    }

    let operators = OPERATORS.iter().flat_map(|(symbol, name)| {
        function(name)
            .expect("every operator's function is listed")
            .signatures()
            .iter()
            .filter(|signature| !adds_to_scene(signature))
            .map(move |signature| operator(symbol, signature) + "\n")
    });
    entries.extend(operators);
    entries.extend(arithmetic());
    format!("{HEADER}\n{}", entries.join("\n"))
}

#[test]
fn the_definitions_are_up_to_date() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("definitions/scenery.d.rhai");
    let definitions = definitions();
    if env::var_os(UPDATE).is_some() {
        fs::write(&path, &definitions).expect("the file is written");
    }
    let saved = fs::read_to_string(&path).unwrap_or_default();
    assert!(
        // Git may have changed the ends of lines.
        saved.replace("\r\n", "\n") == definitions,
        "scenery.d.rhai is out of date: run this with {UPDATE}=1"
    );
}

#[test]
fn rhai_has_the_functions_defined_for_it() {
    let script = "
        print(PI() + E());
        debug(1);
        let scene = scene();
        scene.compile([wait(s(1))]);
    ";
    let scene = scenery_script_rhai::run("bare.rhai", script);
    assert!(scene.is_ok(), "{:?}", scene.err());
}
