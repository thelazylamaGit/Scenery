//! What a script's author is told: every mistake is an error with its
//! place, and none freezes a value or ends the process.
use scenery_script::{Error, Unrecorded};
use scenery_script_rhai::run;

/// Run `lines` after two that make a scene and a signal, `r`. Gives the
/// error's line and column, counted from the first of `lines`, and its
/// message.
fn mistake(lines: &str) -> (usize, usize, String) {
    let source = format!(
        "let scene = scene();\nlet r = signal(3.0);\n{lines}\n\
         scene.compile([r.to(4.0).over(s(1))]);"
    );
    match run("test.rhai", &source) {
        Ok(_) => panic!("no error from:\n{lines}"),
        Err(error) => {
            assert_eq!(error.file, "test.rhai");
            let (line, column) = error
                .position
                .unwrap_or_else(|| panic!("no position: {error}"));
            assert!(line > 2, "{error} from:\n{lines}");
            (line - 2, column, error.message)
        }
    }
}

#[track_caller]
fn check(lines: &str, line: usize, message: &str) {
    let (found_line, _, found) = mistake(lines);
    assert_eq!((found_line, &*found), (line, message), "\n{lines}");
}

#[track_caller]
fn unrecorded(what: Unrecorded, scripts: &[&str]) {
    for lines in scripts {
        // Each mistake is on its script's last line.
        check(lines, lines.lines().count(), &what.to_string());
    }
}

#[test]
fn a_condition_that_changes_is_an_error() {
    unrecorded(
        Unrecorded::Condition,
        &[
            "if r > 3.0 { print(1); }",
            "let a = if r == 3 { 1 } else { 2 };",
            "let a = r > 3.0 && true;",
            "let a = true && r > 3.0;",
            "let a = r > 3.0 || true;",
            "let a = !(r > 3.0);",
            "while r > 3.0 { }",
            "do { } while r > 3.0;",
            "if r { }",
            "if r { print(1); }",
            "fn big(r) { r > 3.0 }\nif big(r) { }",
            "let a = r.map(|x|\nif x > 3.0 { 1 } else { 2 });",
        ],
    );
}

#[test]
fn a_comparison_whose_answer_is_lost_is_an_error() {
    unrecorded(
        Unrecorded::UnusedComparison,
        &[
            "r > 3.0;",
            "let a = [1, 2].filter(|x| r > x);",
            "let a = [1, 2].some(|x| r > x);",
            "let a = [1, 2].all(|x| r > x);",
            "let a = [1, 2].index_of(r);",
            "let a = [1, 2].contains(r);",
            "let a = r in [1, 2];",
            "let a = [r] == [3];",
            "let a = [r, r].dedup();",
            "let a = [r, r * 2]; a.sort(|a, b| a > b);",
            // The first mistake matters more than what it led to.
            "let a = [1].filter(|x| r > x)[5];",
        ],
    );
}

#[test]
fn a_loop_that_changes_is_an_error() {
    unrecorded(
        Unrecorded::Loop,
        &[
            "for i in 0..r { }",
            "for i in 0..=r { }",
            "for i in range(0, r) { }",
        ],
    );
    check(
        "for i in r { }",
        1,
        "`for` needs a list or a range, such as 0..10, that doesn't \
         change while the scene plays",
    );
}

#[test]
fn an_index_that_changes_is_an_error() {
    unrecorded(
        Unrecorded::Index,
        &[
            "let a = [1, 2];\nlet b = a[r];",
            "let a = [1, 2];\na[r] = 1;",
        ],
    );
}

#[test]
fn text_that_would_never_change_is_an_error() {
    unrecorded(
        Unrecorded::Text,
        &[
            "let a = `r = ${r}`;",
            "let a = `r = ${[r]}`;",
            "let a = \"r = \" + r;",
            "let a = r + \"px\";",
            "let a = \"r = \"; a += r;",
            "let a = \"r = \"; a.append(r);",
            "let a = r.to_string();",
            "let a = [r].to_string();",
            "let a = #{ r: r }.to_string();",
            "let a = r.to_debug();",
            "print(r);",
            "debug(r);",
            "let a = [\"a\", \"b\"].map(|x| `${x}${r}`);",
        ],
    );
}

#[test]
fn an_operation_with_no_expression_is_an_error() {
    unrecorded(
        Unrecorded::Operation,
        &["let a = r % 2.0;", "let a = r ** 2.0;", "let a = r[0];"],
    );
    // One of Rhai's may be misspelled instead, so it is named.
    for (lines, name) in [
        ("let a = sqrt(r);", "sqrt"),
        ("let a = r.floor();", "floor"),
        ("let a = max(r, 1.0);", "max"),
        ("scene.add(circel(r * 2.0));", "circel"),
    ] {
        let what = Unrecorded::Operation;
        let message =
            format!("`{name}` isn't a scene function, and {what}");
        check(lines, 1, &message);
    }
    check(
        "let a = #{ r: r }.to_json();",
        1,
        "`to_json` can't be used in a scene",
    );
}

#[test]
fn misuse_of_the_api_has_its_place() {
    check(
        "\nlet c = circle(1.0)\n    .font_size(32);",
        3,
        "a circle has no `font_size`",
    );
    check(
        "let a = circle();",
        1,
        "`circle` takes 1 argument, but was given 0",
    );
    check(
        "let a = circle(\"big\");",
        1,
        "`radius` of `circle` takes a number or an expression of one, \
         not a text",
    );
    check(
        "let a = circle(#{ radius: 1 });",
        1,
        "`circle` can't take this map",
    );
    check(
        "let same = rgb(1, 2, 3) == rgb(1, 2, 3);",
        1,
        "`eq` doesn't take (colour, colour)",
    );
    check(
        "let a = (r * 2).to(3);",
        1,
        "only a signal, or a property of an object in the scene, can \
         be animated; what is calculated from one follows it by itself",
    );
    check(
        "scene.compile([\n    r.to(1),\n    r.to(2).over(1),\n]);",
        3,
        "`duration` of `over` takes a duration, as s(2) or ms(100), \
         not a number",
    );
    let (line, _, message) = mistake("wait(s(1)).over(s(2));");
    assert_eq!(line, 1);
    assert_eq!(
        message,
        "a wait has only its own duration, as wait(s(2))"
    );
    check(
        "scene.compile([all([r.to(1), r.to(2)])]);",
        1,
        "two animations change the same signal or property at the same \
         time: run them one after another with chain([..]), or add \
         .interrupt() to the later one to take over from the earlier one",
    );
}

#[test]
fn a_mistake_in_a_spring_has_its_place() {
    check(
        "let a = 1;\nlet spring = Spring::timed(ms(500))\n    .bounce(2);",
        3,
        "`bounce` needs a bounce from -1 to 1",
    );
    check(
        "\nlet a = Spring::timed(500);",
        2,
        "`duration` of `timed` takes a duration, as s(2) or ms(100), \
         not a number",
    );
    check(
        "r.to(1).spring(0.5);",
        1,
        "`spring` of `spring` takes a spring, as \
         Spring::timed(ms(500)) or presets::SNAPPY, not a number",
    );
    check(
        "\nlet a = Spring::timed();",
        2,
        "`timed` takes 1 argument, but was given 0",
    );
    check(
        "\nlet a = Spring::soft(1);",
        2,
        "Function not found: Spring::soft (i64)",
    );
    check(
        "let a = r.to(1);\nall([a]).spring(presets::SNAPPY);",
        2,
        "a group or a delayed animation can't spring: use spring(..) \
         on each animation before that",
    );
}

#[test]
fn misuse_of_a_property_has_its_place() {
    let added = "let dot = scene.add(circle(5));\n";
    for (line, message) in [
        ("dot\n.radiuss;", "a circle has no `radiuss`"),
        (
            "\ndot.radius = 5;",
            "a property can't be assigned: set it before \
             `scene.add(..)`, or animate it, as dot.radius.to(5)",
        ),
        ("\ndot.radius.x;", "a number has no `x`"),
        ("\ndot.position.z;", "a point has no `z`"),
        (
            "\nif dot.radius > 3 { }",
            &Unrecorded::Condition.to_string(),
        ),
    ] {
        check(&format!("{added}{line}"), 3, message);
    }
}

#[test]
fn a_mistake_inside_a_closure_has_the_closures_line() {
    check(
        "let a = r.map(|x| {\n    let y = x * 2;\n    y + \"px\"\n});",
        3,
        &Unrecorded::Text.to_string(),
    );
    check(
        "let a = r.map(|x| x.map(|y|\n    y.nothing()));",
        2,
        &format!(
            "`nothing` isn't a scene function, and {}",
            Unrecorded::Operation
        ),
    );
}

#[test]
fn rhais_own_errors_have_their_place() {
    let (line, _, message) = mistake("let a = 1;\nlet = 2;");
    assert_eq!(line, 2);
    assert!(message.contains("name of a variable"), "{message}");

    let (line, _, message) = mistake("\nlet a = nothing;");
    assert_eq!(line, 2);
    assert_eq!(message, "Variable not found: nothing");

    check(
        "switch r { 3 => 1, _ => 2 }",
        1,
        "`switch` can't be used: use if, or select(condition, a, b) \
         for a value that changes while the scene plays",
    );
    check("throw \"no\";", 1, "Runtime error: no");
}

#[test]
fn a_script_must_compile_its_scene() {
    let error = run("empty.rhai", "").expect_err("no scene");
    assert_eq!(error.position, None);
    assert_eq!(
        error.to_string(),
        format!("empty.rhai: {}", Error::NotCompiled)
    );
}

#[test]
fn unused_comparisons_in_variables_are_fine() {
    let source = "let scene = scene(); let r = signal(3.0);
        let big = r > 3.0;
        let answer = r > 3.0;
        scene.add(circle(select(big, 1, 2)));
        scene.compile([r.to(4.0).over(s(1))]);";
    assert!(run("test.rhai", source).is_ok());
}

/// Check that `script`, which would hang or end the process without a
/// limit, is stopped.
#[track_caller]
fn stopped(script: &str, message: &str) {
    check(script, 1, message);
}
const LONG: &str = "the script was stopped for running too long: it may \
                    have a loop that never ends";
const MANY: &str = "too many animations inside one another";

#[test]
fn endless_loops_are_stopped() {
    stopped("loop { }", LONG);
    stopped("fn f() { f() } f();", "Stack overflow");
}

#[test]
fn endless_sums_are_stopped() {
    let deep = Error::TooDeep.to_string();
    stopped("let a = r; loop { a = a * a; }", &deep);
    stopped("let a = r; loop { a = a.map(|x| x + 1); }", &deep);
    let drawn = "let a = r; loop { a += r; scene.add(circle(a)); }";
    stopped(drawn, &deep);
}

#[test]
fn endless_scenes_are_stopped() {
    stopped("loop { scene.add(circle(r)); }", LONG);
    stopped("let a = r.to(1); loop { a = chain([a]); }", MANY);
    stopped("let a = r.to(1); loop { a = all([a, a]); }", MANY);
    let interrupts =
        "let a = r.to(1); loop { a = chain([a]).interrupt(); }";
    stopped(interrupts, MANY);
    stopped("let a = r.to(1); loop { a = a.back(); }", MANY);
    let delays = "let a = r.to(1); loop { a = a.delay(s(1)); }";
    stopped(delays, MANY);
}

#[test]
fn endless_lists_are_stopped() {
    let large = "Size of array/BLOB too large";
    stopped("let a = []; loop { a = [a]; }", large);
    stopped("let a = []; loop { a = [a, a]; }", large);
}

#[test]
fn endless_maps_texts_and_closures_are_stopped() {
    let map = "Size of object map too large";
    stopped("let a = 1; loop { a = #{ a: a }; }", map);
    let text = "Length of string too large";
    stopped("let a = \"a\"; loop { a += a; }", text);
    let nest = "let a = || 1; loop { let b = a; a = || b.call(); }";
    stopped(nest, LONG);
    // Uses the most stack of any script found.
    let nest = "let a = 1; loop { let b = #{ a: #{ a: #{ a: \
                #{ a: #{ a: #{ a: a } } } } } }; a = || b; }";
    stopped(nest, LONG);
}

#[test]
fn a_script_cannot_wait_or_read_other_files() {
    check("sleep(1000);", 1, "`sleep` can't be used in a scene");
    check("import \"other\" as other;", 1, "Module not found: other");
    // Copies of a curried function grow without a limit.
    assert_eq!(mistake("let a = [1].curry(1);").0, 1);
    assert_eq!(mistake("eval(\"1\");").0, 1);
}
