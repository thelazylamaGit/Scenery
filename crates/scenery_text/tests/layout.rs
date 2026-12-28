use std::sync::Arc;

use scenery_text::{
    FIRA_SANS, FontSystem, LayoutCache, LayoutStyle, TextAlign,
    TextRange,
};

#[test]
fn embedded_font_shapes_lowercase_unicode_and_ligatures() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let text = "office café π";
    let layout = fonts.layout(text.into(), &LayoutStyle::default());
    let glyphs: Vec<_> =
        layout.runs.iter().flat_map(|r| &r.glyphs).collect();
    assert!(layout.size.width > 0.0 && layout.size.height > 0.0);
    assert!(
        glyphs.iter().all(
            |g| g.id != 0 && text.get(g.source.clone()).is_some()
        )
    );
    let ligature = TextRange::find(text, "fi", 0).unwrap();
    let bounds = layout.selection_bounds(&ligature).unwrap();
    assert!(bounds.width() > 0.0 && bounds.height() > 0.0);
    // Selecting part of a ligature must include its whole drawable cluster.
    let part = TextRange::find(text, "i", 0).unwrap();
    assert_eq!(layout.selection_bounds(&part), Some(bounds));
}

#[test]
fn ranges_validate_utf8_and_remain_bound_to_their_source() {
    assert!(TextRange::new("café", 3..4).is_err());
    assert!(TextRange::new("café", 5..6).is_err());
    assert!(TextRange::find("hello", "", 0).is_err());
    assert!(TextRange::find("hello", "missing", 0).is_err());
    let range = TextRange::find("one one", "one", 1).unwrap();
    assert_eq!(range.range(), 4..7);
    assert!(range.overlaps("one one", &(5..6)));
    assert!(!range.overlaps("two one", &(5..6)));
}

#[test]
fn wrapping_preserves_source_bounds_and_font_fallback() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let style = LayoutStyle::default();
    let wide = fonts.layout("hello world hello world".into(), &style);
    let wrapped = fonts.layout(
        "hello world hello world".into(),
        &LayoutStyle {
            wrap_width: 100.0,
            ..style.clone()
        },
    );
    assert!(wrapped.size.height > wide.size.height);
    assert!(
        wrapped
            .selection_bounds(
                &TextRange::find(
                    "hello world hello world",
                    "world",
                    1
                )
                .unwrap()
            )
            .unwrap()
            .y0
            > 0.0
    );
    let fallback = fonts.layout(
        "hello world hello world".into(),
        &LayoutStyle {
            family: "Unregistered family".into(),
            ..style
        },
    );
    assert_eq!(fallback.size, wide.size);
}

#[test]
fn cache_invalidates_only_for_layout_inputs_or_registered_fonts() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let mut cache = LayoutCache::default();
    let mut style = LayoutStyle::default();
    let hello: Arc<str> = "hello".into();
    cache.get(&mut fonts, &hello, &style);
    cache.get(&mut fonts, &hello, &style);
    // Another `Arc` with the same text is the same layout.
    cache.get(&mut fonts, &"hello".into(), &style);
    assert_eq!(cache.builds(), 1);
    style.size = 48.0;
    cache.get(&mut fonts, &hello, &style);
    assert_eq!(cache.builds(), 2);
    let changed: Arc<str> = "changed".into();
    cache.get(&mut fonts, &changed, &style);
    assert_eq!(cache.builds(), 3);
    let revision = fonts.revision();
    assert!(!fonts.register_font(b"invalid font"));
    assert_eq!(fonts.revision(), revision);
    // One it has already is not registered again.
    assert!(fonts.register_font(FIRA_SANS[0]));
    cache.get(&mut fonts, &changed, &style);
    assert_eq!(cache.builds(), 3);
    assert!(fonts.register_font(DOTS));
    cache.get(&mut fonts, &changed, &style);
    assert_eq!(cache.builds(), 4);
}

#[test]
fn invalid_animated_layout_values_produce_no_glyphs() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let layout = fonts.layout(
            "text".into(),
            &LayoutStyle {
                size,
                ..Default::default()
            },
        );
        assert!(layout.runs.is_empty());
    }
}

#[test]
fn tabular_numbers_give_digits_equal_advances() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let mut width = |text: &str, tabular_numbers| {
        let style = LayoutStyle {
            tabular_numbers,
            ..LayoutStyle::default()
        };
        fonts.layout(text.into(), &style).size.width
    };
    // Embedded Fira Sans has proportional default figures: "1" is narrow.
    assert!(width("111", false) < width("000", false));
    assert_eq!(width("111", true), width("000", true));
}

#[test]
fn letters_keep_clusters_whole_and_words_skip_spaces() {
    let text: Arc<str> = "e\u{301}h 👍🏽, ok".into();
    let letters: Vec<_> = TextRange::letters(&text)
        .map(|r| &text[r.range()])
        .collect();
    assert_eq!(
        letters,
        ["e\u{301}", "h", " ", "👍🏽", ",", " ", "o", "k"]
    );
    let words: Vec<_> = TextRange::words(&"Make words move.".into())
        .map(|r| r.range())
        .collect();
    assert_eq!(words, [0..4, 5..10, 11..15]);
    assert!(TextRange::letters(&"".into()).next().is_none());
}

#[test]
fn alignment_lines_up_wrapped_lines() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let text = "a long first line\nshort";
    let mut start_of_last_line = |align| {
        let layout = fonts.layout(
            text.into(),
            &LayoutStyle {
                align,
                ..LayoutStyle::default()
            },
        );
        let last = layout.runs.last().expect("two lines");
        (last.glyphs[0].x, layout.size.width as f32)
    };
    let (left, width) = start_of_last_line(TextAlign::Left);
    let (center, _) = start_of_last_line(TextAlign::Center);
    let (right, _) = start_of_last_line(TextAlign::Right);
    assert_eq!(left, 0.0);
    assert!(center > 0.0 && center < right && right < width);
}

/// The families whose fonts `text` is drawn with, by their files' sizes.
fn files(
    fonts: &mut FontSystem,
    family: &str,
    text: &str,
) -> Vec<usize> {
    let style = LayoutStyle {
        family: family.into(),
        ..LayoutStyle::default()
    };
    let runs = fonts.layout(text.into(), &style).runs;
    runs.iter().map(|run| run.font.data.len()).collect()
}

/// A font of four glyphs, named "Dots", that has only "A", "B" and "C".
const DOTS: &[u8] = include_bytes!("dots.ttf");

#[test]
fn each_letter_is_in_the_first_family_that_has_it() {
    let fira = FIRA_SANS[0];
    let mut fonts = FontSystem::bundled([fira, DOTS]);
    let (fira, dots) = (vec![fira.len()], vec![DOTS.len()]);
    for (family, text, drawn) in [
        ("Dots", "A", &dots),
        ("'Dots', Fira Sans", "A", &dots),
        ("Fira Sans, Dots", "A", &fira),
        ("Missing, \"Dots\"", "A", &dots),
        // Neither in the list nor in its font: the first registered.
        ("Missing", "A", &fira),
        ("monospace", "A", &fira),
        ("", "A", &fira),
        ("Dots", "x", &fira),
    ] {
        assert_eq!(
            &files(&mut fonts, family, text),
            drawn,
            "{text} in {family}"
        );
    }
    assert_eq!(
        files(&mut fonts, "Dots", "Ax"),
        [dots, fira].concat()
    );
}

#[test]
fn without_fonts_text_is_laid_out_as_nothing() {
    let layout = FontSystem::new()
        .layout("text\nand more".into(), &LayoutStyle::default());
    assert!(layout.runs.is_empty());
    assert_eq!(layout.size.width, 0.0);
}

#[test]
#[should_panic(expected = "font file 1")]
fn a_bundled_font_must_be_readable() {
    let _ = FontSystem::bundled([DOTS, b"not a font"]);
}

#[cfg(feature = "system-fonts")]
#[test]
fn the_systems_font_stays_the_default_beside_registered_ones() {
    let mut fonts = FontSystem::with_system_fonts();
    let before = files(&mut fonts, "system-ui", "A");
    if before.is_empty() {
        return; // A computer without fonts.
    }
    assert!(fonts.register_font(DOTS));
    assert_eq!(files(&mut fonts, "system-ui", "A"), before);
    assert_eq!(files(&mut fonts, "Dots", "A"), [DOTS.len()]);
}

/// A variable font named "Bars", with only an "A", which is wider the
/// heavier it is: from 250 units of 1000 at weight 100, by 400 at 400, to
/// 900 at 900.
const BARS: &[u8] = include_bytes!("bars.ttf");

#[test]
fn a_variable_fonts_weight_changes_smoothly() {
    let mut fonts = FontSystem::bundled([BARS]);
    let mut width = |weight: f64| {
        let style = LayoutStyle {
            size: 1000.0,
            weight: weight.into(),
            ..LayoutStyle::default()
        };
        fonts.layout("A".into(), &style).size.width
    };
    for (weight, expected) in [
        (100.0, 250.0),
        (250.0, 325.0),
        (400.0, 400.0),
        (650.0, 650.0),
        (900.0, 900.0),
    ] {
        let width = width(weight);
        assert!(
            (width - expected).abs() < 1.0,
            "{width} at {weight}, not {expected}"
        );
    }
}
