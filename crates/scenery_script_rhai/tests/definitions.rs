//! `scenery.d.rhai`, which tells editors what scripts can use.
use std::path::Path;
use std::{env, fs};

use scenery_expr::Type as Expr;
use scenery_script::{
    ObjectType, Signature, Type, eases, function, functions,
};

/// Set to write the file instead of checking it.
const UPDATE: &str = "UPDATE_DEFINITIONS";

const HEADER: &str = "\
module static;

// What Scenery adds to Rhai, for editors. Made from the list of functions in
// `scenery_script`, so don't edit it: change the list, then run
// `UPDATE_DEFINITIONS=1 cargo test -p scenery_script_rhai --test definitions`.
";

/// The types that aren't one type of object. Each has a name, as Rhai's
/// language server shows a choice, such as `int | float`, as unknown.
const VALUES: [(&str, &str); 13] = [
    (
        "Value",
        "A number, bool, text, point or colour, or a calculation that \
         gives one.",
    ),
    ("Number", "A number, or a calculation that gives one."),
    (
        "FixedNumber",
        "A number that can't follow a signal or a property.",
    ),
    ("Numbers", "A number, or a list of them."),
    ("Bool", "`true`, `false` or a comparison."),
    ("Text", "A text, or what `fmt` gives."),
    (
        "Point",
        "A point, as `[x, y]`, or a calculation that gives one.",
    ),
    ("Color", "A colour, as `rgb(225, 50, 56)`."),
    (
        "Animation",
        "A change, or several, as `radius.to(4)` or `chain([..])`.",
    ),
    (
        "Duration",
        "How long something takes, as `s(2)` or `ms(100)`.",
    ),
    ("Ease", "The curve a change follows, as `ease::linear`."),
    ("Function", "A function of the script, as `|x| x * 2`."),
    ("Object", "An object to draw: a circle, line or text."),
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
        "fn print(value: ?) -> ();",
    ),
    (
        "Print a value to the terminal as code would write it.",
        "fn debug(value: ?) -> ();",
    ),
];

/// The operators, and the functions that do the same.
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

fn type_name(value_type: Type) -> String {
    match value_type {
        Type::Nothing => "()".into(),
        Type::Number => "FixedNumber".into(),
        Type::Numbers => "[FixedNumber]".into(),
        Type::Text => "String".into(),
        Type::Input(Expr::Number) => "Number".into(),
        Type::Input(Expr::Bool) => "Bool".into(),
        Type::Input(Expr::Text) => "Text".into(),
        Type::Input(Expr::Vector) => "Point".into(),
        Type::Input(Expr::Color) => "Color".into(),
        Type::Inputs => "Numbers".into(),
        Type::Object(object) => object.name().into(),
        Type::Objects => "[Object]".into(),
        Type::Animation => "Animation".into(),
        Type::Animations => "[Animation]".into(),
        Type::Duration => "Duration".into(),
        Type::Ease => "Ease".into(),
        Type::Any => "Value".into(),
        Type::Callback => "Function".into(),
        other => panic!("no name for {other}"),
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
    let returns = type_name(signature.returns());
    format!("fn {name}({}) -> {returns};", parameters.join(", "))
}

/// What an operator takes and gives.
fn operator(symbol: &str, signature: &Signature) -> String {
    let takes: Vec<_> = signature
        .parameters()
        .iter()
        .map(|parameter| type_name(parameter.takes()))
        .collect();
    let returns = type_name(signature.returns());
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

fn definitions() -> String {
    let mut entries = Vec::new();
    let mut add = |doc: &str, declaration: String| {
        entries.push(format!("/// {doc}\n{declaration}\n"));
    };
    for (name, doc) in VALUES {
        add(doc, format!("type {name} = ...;"));
    }
    for object in ObjectType::ALL {
        let name = object.name();
        add(object.doc(), format!("type {name} = ...;"));
        for property in object.properties() {
            let gives = type_name(Type::Input(property.value_type()));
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
        add(
            &format!("The {axis} of a point."),
            format!("fn get {axis}(point: Point) -> Number;"),
        );
    }
    for function in functions() {
        for signature in function.signatures() {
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

    let operators = OPERATORS.iter().flat_map(|(symbol, name)| {
        function(name)
            .expect("every operator's function is listed")
            .signatures()
            .iter()
            // `scene + object` isn't how one is added.
            .filter(|signature| {
                signature.parameters()[0].takes()
                    != Type::Object(ObjectType::Scene)
            })
            .map(move |signature| operator(symbol, signature) + "\n")
    });
    entries.extend(operators);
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
