//! What works but likely isn't meant is a warning with its place.
use scenery_script::Warning;
use scenery_script_rhai::run_with_warnings;

/// The warnings of a scene of `animation`, each with its line, counted
/// from the first of `animation`.
fn warnings(animation: &str) -> Vec<(usize, Warning)> {
    let source = format!(
        "let scene = scene(); let r = signal(1); let q = signal(1);
const POP = presets::SNAPPY;
let animation = {animation};
scene.compile([animation]);"
    );
    let (_, warnings) = run_with_warnings("test.rhai", &source)
        .unwrap_or_else(|error| panic!("{error} in {animation}"));
    warnings
        .into_iter()
        .map(|warning| {
            let (line, _) = warning.position.expect("it has a place");
            (line - 2, warning.warning)
        })
        .collect()
}

#[test]
fn timing_a_group_that_ignores_it_is_a_warning() {
    use Warning::{UnusedDuration as Over, UnusedEase as Ease};
    for (animation, expected) in [
        ("all([r.to(2).spring(POP)]).over(s(1))", vec![Over]),
        ("all([r.to(2).over(s(2))]).over(s(1))", vec![Over]),
        ("chain([wait(s(1))]).over(s(1))", vec![Over]),
        ("r.to(2).over(s(1)).delay(s(1)).over(s(2))", vec![Over]),
        (
            "all([r.to(2).ease(ease::linear)]).ease(ease::linear)",
            vec![Ease],
        ),
        (
            "all([r.to(2).spring(POP)]).over(s(1)).ease(ease::linear)",
            vec![Over, Ease],
        ),
        // The group inside has set it.
        ("all([all([r.to(2)]).over(s(1))]).over(s(2))", vec![Over]),
        // The change and its return each have.
        (
            "all([r.to(2).over(s(1)).back().spring(POP)]).over(s(2))",
            vec![Over],
        ),
    ] {
        let expected: Vec<_> = expected
            .into_iter()
            .map(|warning| (1, warning))
            .collect();
        assert_eq!(warnings(animation), expected, "{animation}");
    }
}

#[test]
fn timing_that_something_uses_is_not() {
    for animation in [
        "r.to(2).over(s(1)).ease(ease::linear)",
        // Replaced, as a caller of a function may.
        "r.to(2).over(s(1)).over(s(2))",
        "all([r.to(2)]).over(s(1)).over(s(2))",
        "chain([r.to(2), r.to(3).spring(POP)]).over(s(1))",
        "all([r.to(2).ease(ease::linear)]).over(s(1))",
        "all([r.to(2).over(s(1))]).ease(ease::linear)",
        "all([all([r.to(2)]).ease(ease::linear)]).over(s(1))",
        "r.to(2).delay(s(1)).over(s(2))",
        // The list may be made from data.
        "all([]).over(s(1))",
        "r.to(2).interrupt().over(s(2))",
        // The return, or the change before it.
        "r.to(2).spring(POP).back().over(s(1))",
        "all([r.to(2).spring(POP).back()]).over(s(1))",
        "all([r.to(2).back().spring(POP)]).over(s(1))",
    ] {
        assert_eq!(warnings(animation), [], "{animation}");
    }
}

/// Whether timing is used is worked out apart from what uses it, so check
/// that a scene changes exactly when there is no warning.
#[test]
fn a_warning_means_the_scene_is_the_same_without_it() {
    let parts = ["r.to(2)", "q.to(3)"].map(|change| {
        [
            change.to_owned(),
            format!("{change}.over(ms(300))"),
            format!("{change}.spring(POP)"),
            format!("{change}.back()"),
            format!("{change}.back().over(ms(300))"),
            format!("{change}.over(ms(300)).back()"),
            format!("{change}.spring(POP).back().over(ms(300))"),
            format!("{change}.delay(ms(300))"),
            format!("all([{change}]).over(ms(300))"),
            "wait(ms(300))".to_owned(),
            "wait(ms(300)).back()".to_owned(),
            "chain([wait(ms(300))]).back()".to_owned(),
        ]
    });
    let length = |animation: &str| {
        let source = format!(
            "let scene = scene(); let r = signal(1);
             let q = signal(1); const POP = presets::SNAPPY;
             scene.compile([{animation}]);"
        );
        let (scene, warnings) = run_with_warnings("a.rhai", &source)
            .unwrap_or_else(|error| panic!("{error} in {animation}"));
        (scene.duration(), warnings.len())
    };
    for first in &parts[0] {
        for second in &parts[1] {
            let group = format!("chain([{first}, {second}])");
            let (without, _) = length(&group);
            let timed = format!("{group}.over(ms(7000))");
            let (with, warnings) = length(&timed);
            assert_eq!(with == without, warnings == 1, "{timed}");
        }
    }
}

#[test]
fn a_line_that_runs_many_times_warns_once() {
    let source = "let scene = scene(); let r = signal(1);
        fn pop(x) { chain([x.to(2).spring(presets::SNAPPY)]) }
        scene.compile([1, 2, 3].map(|n| pop(r).over(s(1))));";
    let (_, warnings) =
        run_with_warnings("test.rhai", source).expect("it runs");
    let shown: Vec<_> =
        warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        shown,
        [
            "test.rhai:3:48: warning: over(..) does nothing here: every \
          change inside sets its own duration, as a spring does"
        ]
    );
}

/// A function can be given what sets its own timing and what doesn't.
#[test]
fn a_line_that_is_useful_once_does_not_warn() {
    for order in ["[spring, plain]", "[plain, spring]"] {
        let source = format!(
            "let scene = scene(); let r = signal(1);
             fn together(list) {{ all(list).over(s(1)) }}
             let spring = r.to(2).spring(presets::SNAPPY);
             let plain = r.to(3);
             scene.compile({order}.map(|one| together([one])));"
        );
        let (_, warnings) =
            run_with_warnings("test.rhai", &source).expect("it runs");
        assert_eq!(warnings, [], "{order}");
    }
}
