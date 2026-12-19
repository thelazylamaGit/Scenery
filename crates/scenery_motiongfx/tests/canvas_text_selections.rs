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
fn reversed_splits_keep_graphemes_and_repeated_words_distinct() {
    let mut scene = Scene::new();
    let (title, words, letters) = scene.add(
        Text::new("e\u{301} e\u{301} 👩‍🚀")
            .with_words()
            .with_letters(),
    );
    assert_eq!((words.len(), letters.len()), (2, 3));
    let movie = scene.compile([
        words[1].opacity().to(0.),
        letters[1].scale().to(2.),
        letters[2].opacity().to(0.),
    ]);
    let parts = movie[title].selections();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].range().range(), 4..7);
    assert_eq!(parts[1].range().range(), 8..19);
}

#[test]
fn ascii_letters_skip_whitespace_and_keep_punctuation_and_offsets() {
    let mut scene = Scene::new();
    let (text, letters) =
        scene.add(Text::new("a\r\n\u{b}\t !").with_letters());
    assert_eq!(letters.len(), 2);
    let movie = scene.compile([all(letters
        .iter()
        .map(|letter| letter.opacity().to(0.)))]);
    let selections = movie[text].selections();
    assert_eq!(selections[0].range().range(), 0..1);
    assert_eq!(selections[1].range().range(), 6..7);
}

#[test]
fn unused_parts_do_not_register_paint() {
    let mut scene = Scene::new();
    let (title, letters) =
        scene.add(Text::new("a".repeat(1000)).with_letters());
    let (empty, words) = scene.add(Text::new(" ! ").with_words());
    assert!(words.is_empty());
    let movie = scene.compile([letters[999].opacity().to(0.)]);
    assert_eq!(movie[title].selections().len(), 1);
    assert!(movie[empty].selections().is_empty());
}

#[test]
#[should_panic(expected = "splitting text requires fixed content")]
fn split_rejects_bound_content() {
    let mut scene = Scene::new();
    let content = scenery_motiongfx::Signal::discrete(
        std::sync::Arc::<str>::from("dynamic"),
    );
    scene.add(Text::new(&content).with_words());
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
    let (title, letters, words) = scene.add(
        Text::new("Café, don't 👋!").with_letters().with_words(),
    );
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
    let (title, letters) = scene.add(Text::new("ab").with_letters());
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

#[test]
fn a_letter_starts_from_its_word_and_releases_on_rewind() {
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let text = scene.add(Text::new("ab").fill(colors::WHITE));
    let word = text.select("ab");
    let letter = text.select("b");
    let mut movie = scene.compile([
        word.fill().to(colors::BLUE),
        letter.fill().to_with(|base| {
            assert_eq!(base.to_rgba8(), colors::BLUE.to_rgba8());
            colors::RED
        }),
        letter.fill().to(colors::WHITE),
    ]);
    for time in [200, 50, 100, 300, 0] {
        movie.sample(ms(time));
        let fill = movie[text].selections()[1].fill;
        match time {
            50 | 0 => assert!(fill.is_none()),
            100 => assert_eq!(
                fill.unwrap().to_rgba8(),
                colors::BLUE.to_rgba8()
            ),
            200 => assert_eq!(
                fill.unwrap().to_rgba8(),
                colors::RED.to_rgba8()
            ),
            _ => assert_eq!(
                fill.unwrap().to_rgba8(),
                colors::WHITE.to_rgba8()
            ),
        }
    }
}

#[test]
fn fill_entrances_hold_and_instant_changes_release_on_rewind() {
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let text = scene.add(Text::new("ab").fill(colors::WHITE));
    let mut movie = scene.compile([
        text.fill().to(colors::BLUE),
        all([
            text.select("a").fill().from(colors::RED),
            text.select("b").fill().set(colors::WHITE),
        ]),
    ]);
    for time in [0, 200, 50, 100, 0] {
        movie.sample(ms(time));
        let parts = movie[text].selections();
        let entrance = if time == 200 {
            colors::BLUE
        } else {
            colors::RED
        };
        assert_eq!(
            parts[0].fill.unwrap().to_rgba8(),
            entrance.to_rgba8()
        );
        assert_eq!(
            parts[1].fill.map(|f| f.to_rgba8()),
            (time >= 100).then(|| colors::WHITE.to_rgba8())
        );
    }
}

#[test]
fn a_delayed_override_captures_a_reactive_fill_only_once() {
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let color = scenery_motiongfx::signal(colors::WHITE);
    let text = scene.add(Text::new("one two").fill(&color));
    let calls =
        std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = calls.clone();
    let mut movie = scene.compile([
        color.to(colors::BLUE),
        text.select("one").fill().to_with(move |start| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(start.to_rgba8(), colors::BLUE.to_rgba8());
            colors::RED
        }),
    ]);
    for time in [200, 0, 150, 50] {
        movie.sample(ms(time));
        assert_eq!(
            movie[text].selections()[0].fill.is_some(),
            time >= 100
        );
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn split_parts_drive_builders_and_receive_bindings_without_animations()
 {
    use scenery_motiongfx::canvas::Circle;
    let mut scene = Scene::new();
    let (title, words, letters) = scene.add(
        Text::new("one two")
            .fill(colors::BLUE)
            .with_words()
            .with_letters(),
    );
    let mark = scene.add(
        Circle::new(2.)
            .fill(letters[0].fill())
            .opacity(words[0].opacity().map(|a| a * 0.5)),
    );
    let amount = scenery_motiongfx::signal(0.8);
    let color = scenery_motiongfx::signal(colors::RED);
    scene.bind(words[0].opacity(), &amount, std::convert::identity);
    scene.bind(words[0].fill(), &color, std::convert::identity);
    let mut movie = scene.compile([]);
    movie.sample(ms(0));
    assert_eq!(movie[title].selections().len(), 2);
    assert_eq!(movie[mark.opacity()], 0.4);
    assert_eq!(movie[mark.fill()], colors::RED);
}

#[test]
fn reading_a_letter_before_its_word_preserves_paint_order_and_seeks()
{
    use scenery_motiongfx::canvas::Circle;
    let mut scene = Scene::new();
    scene.defaults(ms(100), ease::linear);
    let title = scene.add(Text::new("ab").fill(colors::WHITE));
    let letter = title.select("a");
    let marker = scene.add(Circle::new(2.).fill(letter.fill()));
    let mut movie = scene.compile([
        title.fill().to(colors::BLUE),
        title.select("ab").fill().to(colors::RED),
        title.select_range(0..1).fill().to(colors::YELLOW),
    ]);
    assert_eq!(movie[title].selections().len(), 2);
    for (time, color) in [
        (300, colors::YELLOW),
        (100, colors::BLUE),
        (200, colors::RED),
        (0, colors::WHITE),
        (300, colors::YELLOW),
    ] {
        movie.sample(ms(time));
        assert_eq!(
            movie[marker.fill()].to_rgba8(),
            color.to_rgba8(),
            "at {time}"
        );
    }
}

#[test]
fn selection_bindings_share_concrete_identity_and_validation() {
    use scenery_motiongfx::BindingError;
    let mut scene = Scene::new();
    let text = scene.add(Text::new("word"));
    let a = text.select("word");
    let b = text.select_range(0..4);
    scene.bind(a.opacity(), b.opacity(), std::convert::identity);
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::Cycle))
    ));

    let mut scene = Scene::new();
    let text = scene.add(Text::new("word"));
    let value = scenery_motiongfx::signal(0.5);
    scene.bind(
        text.select("word").opacity(),
        &value,
        std::convert::identity,
    );
    let action = text.select_range(0..4).opacity().to(0.);
    assert!(matches!(
        scene.try_compile([action]),
        Err(CompileError::Binding(
            BindingError::AnimatedDestination(_)
        ))
    ));

    let mut scene = Scene::new();
    let text = scene.add(Text::new("word"));
    scene.bind(text.select("word").position(), &value, |x| {
        (x, 0.).into()
    });
    scene.bind(
        text.select_range(0..4).position_x(),
        &value,
        std::convert::identity,
    );
    assert!(matches!(
        scene.try_compile([]),
        Err(CompileError::Binding(BindingError::ConflictingWriters(
            _
        )))
    ));
}

#[test]
fn missing_selection_reads_and_writes_report_the_query_at_compile() {
    use scenery_motiongfx::canvas::Circle;
    use scenery_motiongfx::{BindingError, computed};
    for write in [true, false] {
        let mut scene = Scene::new();
        let text = scene.add(Text::new("hello"));
        let line = line!() + 1;
        let missing = text.select("absent");
        if write {
            scene.bind(
                missing.opacity(),
                text.opacity(),
                std::convert::identity,
            );
        } else {
            let nested = computed(
                (missing.opacity().map(|v| v * 0.5), text.opacity()),
                |(a, b)| a * b,
            );
            scene.add(Circle::new(1.).opacity(nested));
        }
        let Err(CompileError::Binding(
            BindingError::MissingProperty(msg),
        )) = scene.try_compile([])
        else {
            panic!("expected a missing selection")
        };
        assert!(
            msg.contains("absent") && msg.contains(&line.to_string()),
            "{msg}"
        );
    }
}

#[test]
fn a_bound_word_breaks_the_dependency_between_letter_and_title() {
    let mut scene = Scene::new();
    let title = scene.add(Text::new("word").fill(colors::BLUE));
    let color = scenery_motiongfx::signal(colors::RED);
    scene.bind(
        title.fill(),
        title.select("w").fill(),
        std::convert::identity,
    );
    scene.bind(
        title.select("word").fill(),
        &color,
        std::convert::identity,
    );
    let mut movie = scene.compile([]);
    movie.sample(ms(0));
    assert_eq!(movie[title.fill()], colors::RED);
}
