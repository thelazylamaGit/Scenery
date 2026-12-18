use motiongfx::prelude::{ease, ms, s};
use scenery_motiongfx::Animate;
use scenery_motiongfx::canvas::{
    Scene, SelectionError, SelectionTargetError, Text, colors,
};
use scenery_motiongfx::{
    AnimationErrorKind, CompileError, all, flow,
};

#[test]
fn occurrence_and_range_queries_reuse_registered_paint_state() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("Shoes & Cats & Dogs"));
    let first = title.select("&");
    let second = title.select_nth("&", 1);
    let same_second = title.select_range(13..14);
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([
        first.fill().to(colors::BLUE),
        second.opacity().to(0.0),
        same_second.opacity().to(1.0),
        // A separately constructed equivalent query also finds the same state.
        title.select_nth("&", 1).fill().to(colors::RED),
    ]);
    assert_eq!(compiled[title].selections().len(), 2);
    for (time, opacity) in
        [(2000, 0.0), (2500, 0.5), (3000, 1.0), (1500, 0.5)]
    {
        compiled.sample(ms(time));
        let selections = compiled[title].selections();
        assert_eq!(selections[0].range().range(), 6..7);
        assert_eq!(selections[1].range().range(), 13..14);
        assert_eq!(selections[1].opacity, opacity);
    }
}

#[test]
fn only_used_queries_resolve_and_errors_keep_both_locations() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("hello"));
    let _unused: scenery_motiongfx::canvas::Animation =
        title.select("ignored").opacity().to(0.);
    let query_line = line!() + 1;
    let missing = title.select("missing");
    let change_line = line!() + 1;
    let change = missing.opacity().to(0.);
    let Err(CompileError::Animation(errors)) =
        scene.try_compile([change])
    else {
        panic!("expected a missing selection");
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].location.line(), change_line);
    let AnimationErrorKind::Target(error) = &errors[0].kind else {
        panic!("expected a target error");
    };
    assert!(
        error
            .to_string()
            .contains(&format!("{}:{query_line}:", file!()))
    );
}

#[test]
fn bindings_share_animated_ranges_and_register_binding_only_queries()
{
    let mut scene = Scene::new();
    let title = scene.add(Text::new("ab"));
    scene.bind_deferred(move |bindings| {
        let a =
            bindings.resolve(title.select_range(0..1).opacity())?;
        let b = bindings.resolve(title.select("b").opacity())?;
        bindings.bind(b, a, |v| 1. - v);
        Ok(())
    });
    scene.defaults(ms(100), ease::linear);
    let mut movie =
        scene.compile([title.select("a").opacity().to(0.)]);
    for (t, opacity) in [(100, 1.), (0, 0.), (50, 0.5)] {
        movie.sample(ms(t));
        let ranges = movie[title].selections();
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[1].opacity, opacity);
    }
}

#[test]
fn deferred_aliases_participate_in_binding_validation() {
    use scenery_motiongfx::BindingError;
    for cycle in [true, false] {
        let mut scene = Scene::new();
        let title = scene.add(Text::new("ab"));
        scene.bind_deferred(move |bindings| {
            let a = bindings.resolve(title.select("a").opacity())?;
            let source = bindings.resolve(
                title.select(if cycle { "a" } else { "b" }).opacity(),
            )?;
            bindings.bind(a, source, |v| v);
            Ok(())
        });
        let steps = (!cycle)
            .then(|| title.select_range(0..1).opacity().to(0.));
        let Err(CompileError::Binding(error)) =
            scene.try_compile(steps)
        else {
            panic!("expected a binding error")
        };
        if cycle {
            assert!(matches!(error, BindingError::Cycle));
        } else {
            assert!(matches!(
                error,
                BindingError::AnimatedDestination(_)
            ));
        }
    }
}

#[test]
fn missing_binding_query_keeps_both_locations() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("ab"));
    let query_line = line!() + 1;
    let missing = title.select("missing");
    let binding_line = line!() + 1;
    scene.bind_deferred(move |bindings| {
        let _ = bindings.resolve(missing.opacity())?;
        Ok(())
    });
    let Err(CompileError::Animation(errors)) = scene.try_compile([])
    else {
        panic!("expected a missing selection");
    };
    assert_eq!(errors[0].location.line(), binding_line);
    let AnimationErrorKind::Target(error) = &errors[0].kind else {
        panic!("expected a target error")
    };
    assert!(
        error
            .to_string()
            .contains(&format!("{}:{query_line}:", file!()))
    );
}

#[test]
fn invalid_used_queries_return_helpful_preparation_errors() {
    for query in ["missing", ""] {
        let mut scene = Scene::new();
        let title = scene.add(Text::new("hello"));
        let result = scene.try_compile([title
            .select(query)
            .fill()
            .to(colors::RED)]);
        match result {
            Err(error @ CompileError::Animation(_)) => {
                let message = error.to_string();
                assert!(message.contains(query));
                assert!(message.contains("hello"));
                assert!(
                    message.contains("canvas_text_selections.rs")
                );
            }
            _ => panic!("expected selection preparation error"),
        }
    }
    // The typed cause survives: here a range splitting a UTF-8 character.
    let mut scene = Scene::new();
    let title = scene.add(Text::new("café"));
    let Err(CompileError::Animation(errors)) = scene
        .try_compile([title.select_range(3..4).opacity().to(0.0)])
    else {
        panic!("expected an animation error");
    };
    let AnimationErrorKind::Target(error) = &errors[0].kind else {
        panic!("expected a target error");
    };
    let error = error
        .downcast_ref::<SelectionTargetError>()
        .expect("a text selection error");
    assert_eq!(error.cause(), Some(&SelectionError::InvalidRange));
}

#[test]
fn deferred_selection_springs_use_core_sampling() {
    use scenery_motiongfx::Spring;
    let settings: Spring = Spring::timed(ms(500)).bounce(0.3).into();
    let curve = settings.prepare().unwrap();
    let mut scene = Scene::new();
    let title = scene.add(Text::new("hello"));
    let mut compiled = scene.compile([title
        .select("hello")
        .opacity()
        .to(0.0)
        .spring(settings)]);
    for time in [ms(250), ms(500), ms(0)] {
        compiled.sample(time);
        let opacity = compiled[title].selections()[0].opacity;
        assert!(
            (opacity - (1.0 - curve.sample(time).position)).abs()
                < 1e-6
        );
    }
}

#[test]
fn letters_and_words_split_the_starting_content() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("Café, don't 👋!"));
    let letters = title.letters(&scene);
    let words = title.words(&scene);
    let mut compiled = scene.compile([
        all(letters.iter().map(|letter| letter.opacity().to(0.0))),
        all(words.iter().map(|word| word.opacity().to(0.0))),
    ]);
    compiled.sample(s(1));
    let ranges: Vec<_> = compiled[title]
        .selections()
        .iter()
        .map(|selection| selection.range().range())
        .collect();
    let content = "Café, don't 👋!";
    let parts: Vec<_> =
        ranges.iter().map(|r| &content[r.clone()]).collect();
    // Whitespace is no letter; an emoji or accented letter is one.
    assert_eq!(
        parts,
        [
            "C", "a", "f", "é", ",", "d", "o", "n", "'", "t", "👋",
            "!", "Café", "don't"
        ]
    );
}

#[test]
fn letters_move_on_their_own_and_return_on_backward_seeks() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("ab"));
    let letters = title.letters(&scene);
    scene.defaults(s(1), ease::linear);
    let mut compiled = scene.compile([flow(
        s(1),
        letters.iter().map(|letter| {
            all([
                letter.position_y().offset(10.0),
                letter.scale().to(2.0),
                letter.rotation().to(1.0),
            ])
        }),
    )]);
    for (time, a, b) in [
        (ms(500), 5.0, 0.0),
        (s(2), 10.0, 10.0),
        (ms(1500), 10.0, 5.0),
    ] {
        compiled.sample(time);
        let selections = compiled[title].selections();
        assert_eq!(selections[0].transform.position.y, a);
        assert_eq!(selections[1].transform.position.y, b);
    }
    compiled.sample(s(0));
    let first = &compiled[title].selections()[0].transform;
    assert_eq!((first.scale, first.rotation), (1.0, 0.0));
}
