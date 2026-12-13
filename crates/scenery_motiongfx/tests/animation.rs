//! `Animation` values compiled through `Scene::compile`: group timing against
//! hand-computed schedules (including backward seeks), the timing rules,
//! and error reporting. No renderer needed.

use motiongfx::prelude::*;
use scenery_motiongfx::Animate;
use scenery_motiongfx::{
    Animation, AnimationError, AnimationErrorKind, CompileError,
    Property, Scene, Signal, Spring, World, all, any, chain, event,
    flow, marker, signal, spring::presets, wait,
};
use std::time::Duration;

#[derive(Clone, Default, Debug, PartialEq)]
struct Item {
    x: f64,
    y: f64,
    caption: String,
}

#[derive(Default)]
struct Items(Vec<Item>);

impl SubjectSource<usize, Item> for World<Items> {
    fn get_source(&self, id: usize) -> Option<&Item> {
        self.model().0.get(id)
    }
    fn apply_source<R>(
        &mut self,
        id: usize,
        f: impl FnOnce(&mut Item) -> R,
    ) -> Option<R> {
        self.model_mut().0.get_mut(id).map(f)
    }
}

fn x(id: usize) -> Property<usize, Item, f64> {
    Property::new(id, path!(Item.x))
}
fn y(id: usize) -> Property<usize, Item, f64> {
    Property::new(id, path!(Item.y))
}
fn caption() -> Property<usize, Item, String> {
    Property::discrete(0, path!(Item.caption))
}

/// Three items, linear easing and 100 ms default timing.
fn scene() -> Scene<Items> {
    let mut scene =
        Scene::with_model(Items(vec![Item::default(); 3]));
    scene.defaults(ms(100), ease::linear);
    scene
}

fn item(
    animation: &mut scenery_motiongfx::CompiledScene<Items>,
    time: u64,
    id: usize,
) -> Item {
    animation.sample(ms(time));
    animation.model().0[id].clone()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{actual} != {expected}"
    );
}

#[test]
fn debug_shows_the_tree_and_where_each_change_was_written() {
    let progress = signal(0.0);
    let line = line!() + 2;
    let animation: Animation<Items> =
        chain([progress.to(1.0), wait(s(1)), marker("end")]);
    let debug = format!("{animation:?}");
    let step = format!("Chain([Step({}:{line}:", file!());
    assert!(debug.starts_with(&step), "{debug}");
    assert!(
        debug.ends_with("), Wait(1s), Marker(\"end\")])"),
        "{debug}"
    );
}

#[test]
fn groups_follow_core_ordering_forwards_and_backwards() {
    let animation = scene().compile([
        caption().set("Start"),
        x(0).offset(10.0), // 0..100: 0 -> 10
        wait(ms(50)),      // 100..150
        all([
            x(0).offset(20.0).over(ms(300)), // 150..450: 10 -> 30
            chain([
                y(0).to(10.0),                   // 150..250: 0 -> 10
                y(0).offset(10.0).over(ms(200)), // 250..450: 10 -> 20
            ]),
        ]),
        flow(ms(50), [x(1).offset(10.0), x(2).offset(10.0)]), // 450.., 500..
        caption().set("Done"), // at 600
        wait(ms(50)),          // until 650
    ]);
    let mut animation = animation;
    assert_eq!(animation.duration(), ms(650));

    // Forward, then backward and out of order.
    for time in [50, 300, 525, 650, 300, 50, 525] {
        let first = item(&mut animation, time, 0);
        let model = &animation.model().0;
        match time {
            50 => {
                close(first.x, 5.0);
                close(first.y, 0.0);
                assert_eq!(first.caption, "Start");
            }
            300 => {
                close(first.x, 20.0);
                close(first.y, 12.5);
            }
            525 => {
                close(first.x, 30.0);
                close(first.y, 20.0);
                close(model[1].x, 7.5);
                close(model[2].x, 2.5);
                assert_eq!(first.caption, "Start");
            }
            650 => {
                close(model[1].x, 10.0);
                close(model[2].x, 10.0);
                assert_eq!(first.caption, "Done");
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn own_timing_wins_over_scene_defaults_set_at_any_point() {
    let mut scene = scene();
    // Built before `defaults` changes: defaults are read at compile.
    let steps = [x(0).to(10.0), x(0).to(20.0).over(ms(100))];
    scene.defaults(ms(200), ease::linear);
    let mut animation = scene.compile(steps);

    assert_eq!(animation.duration(), ms(300));
    close(item(&mut animation, 100, 0).x, 5.0);
    close(item(&mut animation, 250, 0).x, 15.0);
}

#[test]
fn own_ease_wins_over_the_scene_default() {
    let mut animation = scene().compile([x(0)
        .to(10.0)
        .ease(|t| if t < 1.0 { 0.0 } else { 1.0 })]);
    close(item(&mut animation, 50, 0).x, 0.0);
    close(item(&mut animation, 100, 0).x, 10.0);
}

#[test]
fn delay_starts_later_and_counts_towards_the_group() {
    let mut animation = scene().compile([
        all([x(0).to(10.0), y(0).to(10.0).delay(ms(50))]),
        chain([x(1).to(10.0)]).delay(ms(100)),
    ]);
    // all: max(100, 50 + 100) = 150; then 100 delay + 100.
    assert_eq!(animation.duration(), ms(350));
    close(item(&mut animation, 50, 0).y, 0.0);
    close(item(&mut animation, 100, 0).y, 5.0);
    close(item(&mut animation, 200, 1).x, 0.0);
    close(item(&mut animation, 300, 1).x, 5.0);
}

#[test]
fn wait_inside_all_does_not_delay_siblings() {
    let mut animation =
        scene().compile([all([wait(ms(300)), x(0).to(10.0)])]);
    assert_eq!(animation.duration(), ms(300));
    close(item(&mut animation, 50, 0).x, 5.0);
}

#[test]
fn any_ends_with_the_shortest_while_the_rest_keep_running() {
    let mut animation = scene().compile([
        any([x(0).to(10.0).over(ms(400)), y(0).to(10.0)]),
        marker("after"),
        x(1).to(10.0),
    ]);
    assert_eq!(animation.marker("after"), Some(ms(100)));
    close(item(&mut animation, 150, 1).x, 5.0);
    close(item(&mut animation, 200, 0).x, 5.0);
    close(item(&mut animation, 400, 0).x, 10.0);
    // Backward seek restores the start.
    close(item(&mut animation, 0, 0).x, 0.0);
}

#[test]
fn wait_inside_any_caps_the_group() {
    let animation = scene().compile([
        any([wait(ms(50)), x(0).to(10.0)]),
        marker("after"),
    ]);
    assert_eq!(animation.marker("after"), Some(ms(50)));
    // The running change still plays to its end.
    assert_eq!(animation.duration(), ms(100));
}

#[test]
fn clones_are_separate_passes_starting_where_the_last_ended() {
    let step = x(0).offset(10.0);
    let pulse: Animation<Items> = chain([step.clone(), step]);
    let mut animation = scene().compile([pulse.clone(), pulse]);
    assert_eq!(animation.duration(), ms(400));
    close(item(&mut animation, 100, 0).x, 10.0);
    close(item(&mut animation, 400, 0).x, 40.0);
}

#[test]
fn instant_changes_ignore_default_durations() {
    let mut animation = scene().compile([
        caption().set("A"),
        x(0).set(5.0),
        x(0).to(15.0),
    ]);
    assert_eq!(animation.duration(), ms(100));
    let first = item(&mut animation, 50, 0);
    assert_eq!(first.caption, "A");
    close(first.x, 10.0);
}

#[test]
fn instant_changes_skip_the_ease_and_restore_on_backward_seeks() {
    // Ends at half way, so applying it at the exact instant would show.
    fn half(t: f32) -> f32 {
        t * 0.5
    }
    let mut scene = scene();
    scene.defaults(ms(100), half);
    let mut animation =
        scene.compile([wait(ms(100)), x(0).set(10.0)]);
    close(item(&mut animation, 100, 0).x, 10.0);
    close(item(&mut animation, 50, 0).x, 0.0);
    close(item(&mut animation, 100, 0).x, 10.0);
}

#[test]
fn an_interrupting_change_takes_over_from_where_the_running_one_is() {
    // x heads 0 -> 10 over [0, 400]; at 100 (2.5) it turns back to 0
    // over [100, 300]. Defaults are linear.
    let turn_back = x(0).to(0.0).over(ms(200)).delay(ms(100));
    for animation in [
        all([
            x(0).to(10.0).over(ms(400)),
            turn_back.clone().interrupt(),
        ]),
        // Marking the whole group marks the change inside it.
        all([x(0).to(10.0).over(ms(400)), turn_back]).interrupt(),
    ] {
        let mut animation = scene().compile([animation]);
        assert_eq!(animation.duration(), ms(400));
        close(item(&mut animation, 50, 0).x, 1.25);
        close(item(&mut animation, 200, 0).x, 1.25);
        close(item(&mut animation, 350, 0).x, 0.0);
        close(item(&mut animation, 50, 0).x, 1.25);
    }
}

#[test]
fn a_retriggered_pulse_takes_over_mid_fade() {
    // Each pulse rises to 10 over 100 ms, then falls to 0. The second
    // starts at 50 (x = 5), cutting the first's rise and replacing its
    // fall, which would start while the second rises.
    let pulse = |at| {
        chain([x(0).to(10.0), x(0).to(0.0)])
            .delay(ms(at))
            .interrupt()
    };
    let mut animation = scene().compile([all([pulse(0), pulse(50)])]);
    close(item(&mut animation, 100, 0).x, 7.5);
    close(item(&mut animation, 150, 0).x, 10.0);
    close(item(&mut animation, 200, 0).x, 5.0);
    close(item(&mut animation, 25, 0).x, 2.5);

    // Retriggered exactly as the first starts falling: the second still
    // takes over, since it started later, and rises from the top.
    let mut animation =
        scene().compile([all([pulse(0), pulse(100)])]);
    close(item(&mut animation, 150, 0).x, 10.0);
    close(item(&mut animation, 250, 0).x, 5.0);
}

#[test]
fn interrupting_changes_starting_together_still_overlap() {
    let result = scene().try_compile([all([
        x(0).to(10.0),
        x(0).to(20.0).interrupt(),
    ])]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected an overlap error");
    };
    assert!(
        matches!(
            errors[..],
            [AnimationError {
                kind: AnimationErrorKind::Overlap { .. },
                ..
            }]
        ),
        "{errors:?}"
    );
}

#[test]
fn signals_register_when_compiled_and_can_spring() {
    let progress = signal(0.0_f64);
    let label = Signal::discrete(String::new());
    let spring: Spring = Spring::timed(ms(500)).bounce(0.6).into();
    let mut animation = scene().compile([
        label.set("go".to_string()),
        progress.to(1.0).spring(spring),
    ]);
    assert_eq!(animation.duration(), ms(500));

    let mut peak = 0.0_f64;
    for time in 0..=500 {
        animation.sample(ms(time));
        peak = peak
            .max(*animation.world().signal_value(&progress).unwrap());
    }
    assert!(peak > 1.0, "a bouncy spring overshoots its target");
    close(*animation.world().signal_value(&progress).unwrap(), 1.0);
    assert_eq!(animation.world().signal_value(&label).unwrap(), "go");
}

#[test]
fn every_problem_is_reported_with_its_location() {
    let line = line!();
    let result = scene().try_compile([
        caption().to("b".to_string()).spring(presets::SNAPPY),
        x(0).to(1.0).spring(Spring::physical(-1.0)),
    ]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected animation errors");
    };
    assert!(matches!(
        errors[..],
        [
            AnimationError {
                kind: AnimationErrorKind::DiscreteSpring,
                ..
            },
            AnimationError {
                kind: AnimationErrorKind::Spring(_),
                ..
            },
        ]
    ));
    for (offset, error) in (2..).zip(&errors) {
        assert!(error.location.file().ends_with("animation.rs"));
        assert_eq!(error.location.line(), line + offset);
    }
    let message = CompileError::Animation(errors).to_string();
    assert_eq!(message.lines().count(), 2);
    assert!(message.contains("animation.rs:"));
}

#[test]
fn group_timing_is_the_default_for_the_changes_inside() {
    // The first change takes the group's 400 ms; the second keeps its own.
    let mut animation = scene().compile([chain([
        x(0).to(10.0),
        x(0).to(20.0).over(ms(100)),
    ])
    .over(ms(400))]);
    assert_eq!(animation.duration(), ms(500));
    close(item(&mut animation, 200, 0).x, 5.0);
    close(item(&mut animation, 450, 0).x, 15.0);
}

#[test]
fn an_inner_group_timing_wins_over_an_outer_one() {
    let mut animation = scene().compile([all([
        x(0).to(10.0),
        all([x(1).to(10.0)]).over(ms(200)),
    ])
    .over(ms(400))]);
    assert_eq!(animation.duration(), ms(400));
    close(item(&mut animation, 100, 0).x, 2.5);
    close(item(&mut animation, 100, 1).x, 5.0);
}

#[test]
fn group_ease_is_the_default_for_the_changes_inside() {
    let step = |t: f32| if t < 1.0 { 0.0 } else { 1.0 };
    let mut animation = scene().compile([all([
        x(0).to(10.0),
        x(1).to(10.0).ease(ease::linear),
    ])
    .ease(step)]);
    close(item(&mut animation, 50, 0).x, 0.0);
    close(item(&mut animation, 50, 1).x, 5.0);
}

#[test]
fn group_timing_reaches_through_interrupt() {
    let animation = scene()
        .compile([all([x(0).to(10.0)]).interrupt().over(ms(400))]);
    assert_eq!(animation.duration(), ms(400));
}

#[test]
#[should_panic(expected = "have no timing of")]
fn timing_on_a_wait_panics_where_it_is_written() {
    let _ = wait::<Items>(ms(10)).ease(ease::linear);
}

#[test]
#[should_panic(expected = "a spring sets its own timing")]
fn tween_timing_after_a_spring_panics() {
    let _: Animation<Items> =
        x(0).to(1.0).spring(Spring::physical(170.0)).over(ms(1));
}

#[test]
#[should_panic(expected = "a spring sets its own timing")]
fn a_spring_after_tween_timing_panics() {
    let _: Animation<Items> = x(0)
        .to(1.0)
        .ease(ease::linear)
        .spring(Spring::physical(170.0));
}

#[test]
#[should_panic(expected = "a spring sets its own timing")]
fn a_spring_after_an_instant_set_panics() {
    let _: Animation<Items> =
        x(0).set(1.0).spring(Spring::physical(170.0));
}

#[test]
#[should_panic(expected = "animation.rs:")]
fn compile_panics_with_the_location() {
    scene().compile([caption()
        .to("b".to_string())
        .spring(Spring::physical(170.0))]);
}

/// Every animation stores only what its case needs; this catches a
/// field or inline payload that would grow every animation in a tree.
#[test]
fn animations_stay_small() {
    assert!(
        std::mem::size_of::<Animation<Items>>() <= 48,
        "Animation is {} bytes",
        std::mem::size_of::<Animation<Items>>()
    );
}

#[test]
fn empty_compiles_to_zero_length() {
    let animation = scene().compile(Vec::<Animation<Items>>::new());
    assert_eq!(animation.duration(), Duration::ZERO);
}

#[test]
fn markers_name_times_in_chains_groups_and_flows() {
    let animation = scene().compile([
        marker("start"),
        x(0).to(1.0),                       // 0..100
        marker("after_x"),                  // 100
        all([y(0).to(1.0), marker("all")]), // group start: 100
        flow(
            ms(50),
            [
                marker("first_slot"),  // next child starts at 200
                x(1).to(1.0),          // 200..300
                marker("second_slot"), // next child starts at 250
                x(2).to(1.0),          // 250..350
                marker("flow_end"), // no child follows: group end, 350
            ],
        ),
        chain([marker("delayed")]).delay(ms(25)), // 375
    ]);
    let times = |name| animation.marker(name).unwrap();
    assert_eq!(times("start"), ms(0));
    assert_eq!(times("after_x"), ms(100));
    assert_eq!(times("all"), ms(100));
    assert_eq!(times("first_slot"), ms(200));
    assert_eq!(times("second_slot"), ms(250));
    assert_eq!(times("flow_end"), ms(350));
    assert_eq!(times("delayed"), ms(375));
    assert_eq!(animation.marker("missing"), None);
    assert_eq!(animation.duration(), ms(375));
    // Sorted by time, ties in authoring order.
    let names = animation
        .markers()
        .iter()
        .map(|(name, _)| name.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "start",
            "after_x",
            "all",
            "first_slot",
            "second_slot",
            "flow_end",
            "delayed"
        ]
    );
}

#[test]
fn markers_take_no_time_or_slot() {
    let with = scene().compile([flow(
        ms(50),
        [x(0).to(1.0), marker("between"), x(1).to(1.0)],
    )]);
    let without =
        scene().compile([flow(ms(50), [x(0).to(1.0), x(1).to(1.0)])]);
    assert_eq!(with.duration(), without.duration());
    assert_eq!(with.marker("between"), Some(ms(50)));
}

#[test]
fn duplicate_marker_names_report_both_locations() {
    let line = line!();
    let repeated: Animation<Items> = marker("loop");
    let result = scene().try_compile([
        marker("loop"),
        x(0).to(1.0),
        repeated.clone(),
        repeated,
    ]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected duplicate marker errors");
    };
    assert_eq!(errors.len(), 2);
    for error in &errors {
        let AnimationErrorKind::DuplicateMarker { name, first } =
            &error.kind
        else {
            panic!("expected a duplicate marker, got {error}");
        };
        assert_eq!(name, "loop");
        assert_eq!(first.line(), line + 3);
        assert_eq!(error.location.line(), line + 1);
    }
    assert!(errors[0].to_string().contains("already used at"));
}

#[test]
fn overlapping_changes_to_one_property_report_both_lines() {
    let line = line!();
    let result = scene().try_compile([
        all([x(0).to(1.0), y(0).to(1.0), x(0).to(2.0)]),
        // Touching end to start is not an overlap.
        x(1).to(1.0),
        x(1).to(2.0),
        flow(ms(50), [x(2).to(1.0), x(2).to(2.0)]),
    ]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected overlap errors");
    };
    let mut found: Vec<_> = errors
        .iter()
        .map(|error| {
            let AnimationErrorKind::Overlap { field, later } =
                error.kind
            else {
                panic!("expected an overlap, got {error}");
            };
            assert!(field.ends_with('x'), "{field}");
            (error.location.line() - line, later.line() - line)
        })
        .collect();
    found.sort();
    // The all([..]) on line +2, and the flow on line +6.
    assert_eq!(found, [(2, 2), (6, 6)]);
    assert!(
        errors[0].to_string().contains("overlaps a later one at")
    );
}

#[test]
#[should_panic(expected = "have no timing of")]
fn timing_on_a_marker_panics() {
    let _ = marker::<Items>("loop").over(ms(10));
}

/// An event payload for the tests below.
#[derive(Debug, PartialEq)]
struct Beep(u32);

fn beeps(
    animation: &scenery_motiongfx::CompiledScene<Items>,
) -> Vec<(u32, Duration, Duration)> {
    animation
        .events::<Beep>()
        .map(|event| (event.payload.0, event.start, event.length))
        .collect()
}

#[test]
fn events_take_their_length_and_start_where_they_are_placed() {
    let animation = scene().compile([
        event(Beep(0), ms(40)), // 0..40
        all([
            x(0).to(1.0),           // 40..140
            event(Beep(1), ms(60)), // 40..100
        ]),
        flow(
            ms(10),
            [event(Beep(2), ms(5)), event(Beep(3), ms(5))], // 140, 150
        ),
        event(Beep(4), ms(50)).over(ms(20)).delay(ms(5)), // 160..180
        // An `any` ends with its shortest child; the longer event keeps
        // its own length.
        any([wait(ms(10)), event(Beep(5), ms(100))]), // 180..280
        x(1).to(1.0), // starts when the `any` ends, at 190
    ]);
    assert_eq!(
        beeps(&animation),
        [
            (0, ms(0), ms(40)),
            (1, ms(40), ms(60)),
            (2, ms(140), ms(5)),
            (3, ms(150), ms(5)),
            (4, ms(160), ms(20)),
            (5, ms(180), ms(100)),
        ]
    );
    // The playhead reaches the last event's end.
    assert_eq!(animation.duration(), ms(290));
}

#[test]
fn reused_and_interrupting_events_each_fire() {
    let beep: Animation<Items> = event(Beep(7), ms(30));
    let animation = scene().compile([
        all([
            x(0).to(1.0).over(ms(200)), // cut at 50 by the change below
            beep.clone(),               // 0
            // Interruption cuts the running `x` change, never an event.
            all([x(0).to(0.0), beep.clone()])
                .delay(ms(50))
                .interrupt(), // 50
        ]),
        beep, // after the group's 200 ms
    ]);
    let starts: Vec<_> = beeps(&animation)
        .into_iter()
        .map(|(_, start, _)| start)
        .collect();
    assert_eq!(starts, [ms(0), ms(50), ms(200)]);
}

#[test]
fn events_are_read_by_payload_type_and_ignored_by_markers() {
    let animation = scene().compile([
        event(Beep(1), ms(10)),
        marker("between"),
        event("caption", ms(10)),
    ]);
    assert_eq!(beeps(&animation), [(1, ms(0), ms(10))]);
    let captions: Vec<_> =
        animation.events::<&str>().map(|e| *e.payload).collect();
    assert_eq!(captions, ["caption"]);
    assert_eq!(animation.marker("between"), Some(ms(10)));
    assert_eq!(animation.markers().len(), 1);
}

#[test]
#[should_panic(expected = "set its length with .over")]
fn easing_an_event_panics() {
    let _ = event::<Items, _>(Beep(0), ms(10)).ease(ease::linear);
}

/// `x` of item 0 at each `(ms, x)` in turn, after compiling `animation`.
fn check_x(animation: Animation<Items>, expected: &[(u64, f64)]) {
    let mut compiled = scene().compile([animation]);
    for &(time, x) in expected {
        assert_eq!(item(&mut compiled, time, 0).x, x, "at {time} ms");
    }
}

#[test]
fn back_returns_after_the_animation() {
    check_x(
        x(0).to(10.0).back(),
        &[(100, 10.0), (150, 5.0), (200, 0.0), (50, 5.0)],
    );
}

#[test]
fn back_returns_every_property_of_a_group_together() {
    let mut compiled = scene().compile([chain([
        x(0).to(10.0),
        y(0).to(4.0).over(ms(200)),
    ])
    .back()]);
    let returned = item(&mut compiled, 500, 0);
    assert_eq!((returned.x, returned.y), (0.0, 0.0));
    // Both return together once the chain ends at 300 ms.
    let halfway = item(&mut compiled, 350, 0);
    assert_eq!((halfway.x, halfway.y), (5.0, 2.0));
}

#[test]
fn timing_after_back_applies_to_the_return() {
    check_x(
        x(0).to(10.0).back().over(ms(400)).ease(ease::linear),
        &[(100, 10.0), (300, 5.0), (500, 0.0)],
    );
}

#[test]
fn wait_holds_before_returning() {
    check_x(
        x(0).to(10.0).wait(ms(100)).back(),
        &[(150, 10.0), (250, 5.0), (300, 0.0)],
    );
}

#[test]
fn a_property_changed_twice_returns_once() {
    check_x(
        chain([x(0).to(5.0), x(0).to(10.0)]).back(),
        &[(200, 10.0), (300, 0.0)],
    );
}

#[test]
fn a_back_inside_another_returns_before_the_outer_one() {
    let mut compiled = scene().compile([chain([
        x(0).to(10.0).back(),
        y(0).to(4.0),
    ])
    .back()]);
    // The inner return brings x back by 200 ms, before y moves.
    assert_eq!(item(&mut compiled, 150, 0).x, 5.0);
    assert_eq!(item(&mut compiled, 300, 0).y, 4.0);
    // The outer return takes y back, and leaves x where it settled.
    let halfway = item(&mut compiled, 350, 0);
    assert_eq!((halfway.x, halfway.y), (0.0, 2.0));
    let returned = item(&mut compiled, 400, 0);
    assert_eq!((returned.x, returned.y), (0.0, 0.0));
}

#[test]
fn interrupt_works_before_or_after_back() {
    // A second flash retriggers halfway through the first's change
    // (x = 5), heads for 10 again, then returns to 0, not to 5.
    let flash = |interrupt_first: bool| {
        let change = x(0).to(10.0);
        if interrupt_first {
            change.interrupt().back()
        } else {
            change.back().interrupt()
        }
    };
    for interrupt_first in [true, false] {
        check_x(
            all([
                flash(interrupt_first),
                flash(interrupt_first).delay(ms(50)),
            ]),
            &[(150, 10.0), (250, 0.0), (75, 6.25)],
        );
    }
}

#[test]
fn back_on_a_wait_or_marker_changes_nothing() {
    check_x(
        chain([wait(ms(100)).back(), x(0).to(10.0)]),
        &[(200, 10.0)],
    );
    check_x(
        chain([marker("m").back(), x(0).to(10.0)]),
        &[(100, 10.0)],
    );
}

#[test]
fn signals_return_too() {
    let progress = signal(0.0_f64);
    let mut compiled = scene().compile([progress.to(1.0).back()]);
    compiled.sample(ms(100));
    assert_eq!(
        *compiled.world().signal_value(&progress).unwrap(),
        1.0
    );
    compiled.sample(ms(200));
    assert_eq!(
        *compiled.world().signal_value(&progress).unwrap(),
        0.0
    );
}

#[test]
fn back_returns_a_whole_once_not_its_parts() {
    // Returning both the whole item and its `x` would change aliasing
    // fields at the same instant, which `compile` rejects.
    let whole = Property::discrete(0, path!(Item));
    let target = Item {
        x: 10.0,
        y: 4.0,
        caption: "set".into(),
    };
    for whole_first in [true, false] {
        let set = whole.set(target.clone());
        let changes = if whole_first {
            chain([set, x(0).to(20.0)])
        } else {
            chain([x(0).to(20.0), set])
        };
        let mut compiled = scene().compile([changes.back()]);
        assert_eq!(item(&mut compiled, 1000, 0), Item::default());
    }
}

/// A geometric change of `x` along a path prepared from its start and
/// end, which needs a positive start; its return prepares likewise.
struct Grow {
    id: usize,
    to: f64,
}

#[derive(Debug)]
struct NonPositiveStart;
impl std::fmt::Display for NonPositiveStart {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str("a geometric path needs a positive start")
    }
}
impl std::error::Error for NonPositiveStart {}

fn geometric(
    &start: &f64,
    &end: &f64,
) -> Result<impl Fn(f32) -> f64 + use<>, NonPositiveStart> {
    if start <= 0.0 {
        return Err(NonPositiveStart);
    }
    let ratio = end / start;
    Ok(move |t: f32| start * ratio.powf(f64::from(t)))
}

impl scenery_motiongfx::Step<Items> for Grow {
    fn lower(
        &self,
        context: &mut scenery_motiongfx::CompileContext<'_, Items>,
        timing: &scenery_motiongfx::Timing,
    ) -> TrackFragment {
        let to = self.to;
        scenery_motiongfx::lower_prepared_change(
            context,
            x(self.id),
            move |_: &f64| to,
            geometric,
            timing,
        )
    }
}

#[test]
fn prepared_changes_and_their_returns_follow_their_own_paths() {
    let grow = Animation::from_step(Grow { id: 0, to: 100.0 });
    let mut animation =
        scene().compile([chain([x(0).to(1.0), grow.back()])]);

    // Out from 1 to 100 over [100, 200], back over [200, 300].
    close(item(&mut animation, 150, 0).x, 10.0);
    close(item(&mut animation, 250, 0).x, 10.0);
    close(item(&mut animation, 300, 0).x, 1.0);
    close(item(&mut animation, 125, 0).x, 10f64.sqrt());
}

#[test]
fn a_failed_preparation_is_reported_where_the_change_was_written() {
    let line = line!() + 1;
    let grow = Animation::from_step(Grow { id: 0, to: 100.0 });
    let result = scene().try_compile([grow]);
    let Err(CompileError::Animation(errors)) = result else {
        panic!("expected a preparation error");
    };
    let [
        AnimationError {
            location,
            kind: AnimationErrorKind::Target(error),
        },
    ] = &errors[..]
    else {
        panic!("{errors:?}");
    };
    assert_eq!(location.line(), line);
    assert_eq!(
        error.to_string(),
        "a geometric path needs a positive start"
    );
}
