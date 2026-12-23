//! Fira Sans has no Arabic or Hebrew, so those letters are laid out as its
//! box for a missing one, in the order and places a real one would have.

use kurbo::{Point, Rect};
use scenery_text::{
    Affinity, FIRA_SANS, FontSystem, LayoutStyle, Paragraph,
    TextAlign, TextPosition,
};
use unicode_segmentation::UnicodeSegmentation;

/// Reads left to right, with Arabic after the Latin.
const MIXED: &str = "report.pdf ملف تقرير سنوي";
/// Reads right to left, with Latin in it.
const MIXED_RTL: &str = "ملف report.pdf سنوي";
const RTL: &str = "ملف تقرير سنوي ملف تقرير";
/// Letters of several `char`s, which Fira Sans has no one glyph for.
const COMPOUND: &str =
    "e\u{301}a\u{308} 👩\u{200d}👩\u{200d}👧 office";
const WORDS: &str = "the quick brown fox jumps over the lazy dog";

fn wrapped(text: &str, width: f64) -> Paragraph {
    let style = LayoutStyle {
        wrap_width: width,
        ..LayoutStyle::default()
    };
    FontSystem::bundled(FIRA_SANS).paragraph(text, &style)
}

fn one_line(text: &str) -> Paragraph {
    wrapped(text, 0.0)
}

/// Every place the caret stops, from the start of the first line.
fn walk(
    text: &Paragraph,
    from: TextPosition,
    step: fn(&Paragraph, TextPosition) -> Option<TextPosition>,
) -> Vec<TextPosition> {
    let stops: Vec<_> =
        std::iter::successors(Some(from), |at| step(text, *at))
            .take(1000)
            .collect();
    assert!(stops.len() < 1000, "the caret goes round in circles");
    stops
}

fn letter_starts(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect()
}

#[test]
fn wrapping_again_is_the_same_as_laying_out_at_that_width() {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    for align in
        [TextAlign::Left, TextAlign::Center, TextAlign::Right]
    {
        let style = |wrap_width| LayoutStyle {
            wrap_width,
            align,
            ..LayoutStyle::default()
        };
        let mut text = fonts.paragraph(WORDS, &style(0.0));
        for width in [300.0, 80.0, 0.0, 1.0, 300.0] {
            text.wrap(width);
            let afresh = fonts.layout(WORDS.into(), &style(width));
            assert_eq!(text.size(), afresh.size);
            let glyphs: Vec<_> = text
                .runs()
                .flat_map(|run| run.glyphs().collect::<Vec<_>>())
                .map(|glyph| (glyph.id, glyph.x, glyph.y))
                .collect();
            let expected: Vec<_> = afresh
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .map(|glyph| (glyph.id, glyph.x, glyph.y))
                .collect();
            assert_eq!(glyphs, expected, "{align:?} at {width}");
        }
    }
}

#[test]
fn empty_text_has_a_line_for_its_caret() {
    let mut text = one_line("");
    assert_eq!(text.line_count(), 1);
    let start = TextPosition::default();
    let caret = text.caret(start);
    assert_eq!(caret.width(), 0.0);
    assert!(caret.height() > 0.0);
    assert_eq!(text.size().height, caret.height());
    assert_eq!(text.hit(Point::new(50.0, 50.0)).offset, 0);
    assert_eq!(text.left_of(start), None);
    assert_eq!(text.right_of(start), None);
    assert_eq!(text.line_start(start).offset, 0);
    assert_eq!(text.line_end(start).offset, 0);
    assert_eq!(text.fitting(100.0), 0);
    text.highlight(0..0, |part| panic!("{part:?} is highlighted"));
    text.wrap(10.0);
    assert_eq!(text.line_count(), 1);
}

#[test]
fn a_style_that_cant_be_laid_out_gives_no_lines_and_no_panics() {
    let style = LayoutStyle {
        size: f64::NAN,
        ..LayoutStyle::default()
    };
    let mut text =
        FontSystem::bundled(FIRA_SANS).paragraph(WORDS, &style);
    text.wrap(50.0);
    assert_eq!(text.line_count(), 0);
    assert_eq!(text.bounds(), Rect::ZERO);
    assert_eq!(text.runs().count(), 0);
    let at = text.hit(Point::new(10.0, 10.0));
    assert_eq!(at, TextPosition::default());
    let _ = (text.caret(at), text.line_of(at), text.fitting(9.0));
    let _ = (text.line_start(at), text.line_end(at));
    assert_eq!(text.left_of(at), None);
    assert_eq!(text.right_of(at), None);
}

#[test]
fn the_caret_stops_once_at_every_letter_and_comes_back_the_same_way()
{
    for (source, width) in [
        (WORDS, 0.0),
        (WORDS, 90.0),
        (WORDS, 1.0),
        (COMPOUND, 0.0),
        ("two  spaces   and more   ", 60.0),
    ] {
        let text = wrapped(source, width);
        let right =
            walk(&text, TextPosition::default(), Paragraph::right_of);
        let offsets: Vec<_> =
            right.iter().map(|at| at.offset).collect();
        assert_eq!(offsets, letter_starts(source), "{source:?}");
        let end = *right.last().unwrap();
        let mut left: Vec<_> = walk(&text, end, Paragraph::left_of)
            .iter()
            .map(|at| at.offset)
            .collect();
        left.reverse();
        assert_eq!(left, offsets, "{source:?} at {width}");
    }
}

#[test]
fn the_caret_moves_the_way_it_is_sent_through_both_directions() {
    for source in [MIXED, MIXED_RTL] {
        let text = one_line(source);
        let middle = text.size().height / 2.0;
        let from = text.hit(Point::new(-10.0, middle));
        let stops = walk(&text, from, Paragraph::right_of);
        for pair in stops.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|p| text.caret(p).x0);
            assert!(a <= b, "{pair:?} goes from {a} to {b}");
        }
        // An offset may be passed by where the direction changes, as it
        // is drawn where another is, but no place is.
        for offset in letter_starts(source) {
            for at in [
                TextPosition::before(offset),
                TextPosition::after(offset),
            ] {
                let x = text.caret(at).x0;
                assert!(
                    stops
                        .iter()
                        .any(|it| (text.caret(*it).x0 - x).abs()
                            < 0.01),
                    "the caret never comes to {at:?} of {source:?}"
                );
            }
        }
        let end = text.caret(*stops.last().unwrap()).x0;
        assert!((end - text.size().width).abs() < 0.01);
    }
    assert!(!one_line(MIXED).is_rtl());
    assert!(one_line(MIXED_RTL).is_rtl());
}

#[test]
fn hitting_a_caret_gives_a_place_drawn_there() {
    for source in [WORDS, MIXED, MIXED_RTL] {
        for width in [0.0, 100.0] {
            let text = wrapped(source, width);
            for offset in letter_starts(source) {
                for at in [
                    TextPosition::before(offset),
                    TextPosition::after(offset),
                ] {
                    let caret = text.caret(at);
                    let hit = text.hit(caret.center());
                    let drawn = text.caret(hit);
                    assert_eq!(drawn.y0, caret.y0, "{at:?} {hit:?}");
                    // A space hanging past the end is drawn at the edge
                    // with the letter before it.
                    assert!(
                        (drawn.x0 - caret.x0).abs() < 6.0,
                        "{at:?} at {caret:?} hits {hit:?} at {drawn:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn points_outside_the_text_are_on_the_nearest_line() {
    let text = wrapped(WORDS, 90.0);
    let size = text.size();
    let last = text.line_count() - 1;
    assert!(last > 1);
    let above = text.hit(Point::new(-5.0, -100.0));
    assert_eq!(above.offset, 0);
    let below = text.hit(Point::new(500.0, size.height + 100.0));
    assert_eq!(below.offset, WORDS.len());
    assert_eq!(text.line_of(below), last);
    assert_eq!(text.hit_line(99, 500.0), below);
}

#[test]
fn a_wrapped_offset_is_on_two_lines() {
    let text = wrapped(WORDS, 90.0);
    let end = text.line_end(TextPosition::default());
    assert_eq!(end.affinity, Affinity::Upstream);
    let start = TextPosition::before(end.offset);
    assert_eq!(text.line_of(end), 0);
    assert_eq!(text.line_of(start), 1);
    assert_eq!(text.caret(start).x0, 0.0);
    // The space the line wraps at hangs past it, but the caret doesn't.
    assert!(text.caret(end).x0 <= 90.0);
    assert_eq!(text.line_start(start), start);
    assert_eq!(text.line_start(end).offset, 0);
}

#[test]
fn highlights_cover_the_letters_in_them_and_no_others() {
    for source in [WORDS, MIXED, MIXED_RTL] {
        let text = one_line(source);
        let y = text.size().height / 2.0;
        // From within the Latin into the Arabic, or a few words.
        let range = 4..source.floor_char_boundary(15);
        let mut parts = Vec::new();
        text.highlight(range.clone(), |part| parts.push(part));
        assert_eq!(parts.len() > 1, source != WORDS, "{parts:?}");
        let inside = |x: f64| {
            parts.iter().any(|part| part.contains(Point::new(x, y)))
        };
        for (at, letter) in source.grapheme_indices(true) {
            let a = text.caret(TextPosition::before(at)).x0;
            let b =
                text.caret(TextPosition::after(at + letter.len())).x0;
            assert_eq!(
                inside((a + b) / 2.0),
                range.contains(&at),
                "{letter:?} at {at} of {source:?}, in {parts:?}"
            );
        }
    }
}

#[test]
fn what_fits_is_whole_letters_from_the_start() {
    for source in [WORDS, MIXED, MIXED_RTL, COMPOUND] {
        let text = one_line(source);
        let starts = letter_starts(source);
        let mut last = 0;
        for width in 0..=text.size().width.ceil() as usize {
            let fits = text.fitting(width as f64);
            assert!(fits >= last && fits > 0);
            assert!(starts.contains(&fits), "{fits} of {source:?}");
            last = fits;
        }
        assert_eq!(last, source.len());
    }
    // "fi" is one glyph.
    let office = one_line("office");
    let ends: Vec<_> = (0..200)
        .map(|width| office.fitting(f64::from(width)))
        .collect();
    assert!(ends.contains(&2) && !ends.contains(&3), "{ends:?}");
}

#[test]
fn bounds_are_where_the_lines_are() {
    let style = |align| LayoutStyle {
        wrap_width: 120.0,
        align,
        ..LayoutStyle::default()
    };
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let left = fonts.paragraph(WORDS, &style(TextAlign::Left));
    let right = fonts.paragraph(WORDS, &style(TextAlign::Right));
    assert_eq!(left.bounds().x0, 0.0);
    assert!((right.bounds().x1 - 120.0).abs() < 0.01);
    assert_eq!(left.bounds().size().height, left.size().height);
}

#[test]
fn places_are_never_inside_a_letter() {
    let text = one_line(COMPOUND);
    let starts = letter_starts(COMPOUND);
    for x in 0..=text.size().width.ceil() as usize {
        let hit = text.hit(Point::new(x as f64, 5.0));
        assert!(starts.contains(&hit.offset), "{hit:?} at {x}");
    }
    for offset in 0..=COMPOUND.len() {
        let start = starts.iter().rfind(|at| **at <= offset);
        let start = TextPosition::before(*start.unwrap());
        assert_eq!(
            text.caret(TextPosition::before(offset)),
            text.caret(start),
            "inside the letter at {start:?}"
        );
    }
}

/// Lines of words read either way, at random.
fn random_texts(count: usize) -> impl Iterator<Item = String> {
    let words = ["a", "wide ", "gone", " ", "i", "אב", "א", "ב "];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % n as u64) as usize
    };
    (0..count).map(move |_| {
        let length = 1 + next(14);
        (0..length).map(|_| words[next(words.len())]).collect()
    })
}

#[test]
fn letters_are_read_in_order_and_drawn_between_their_carets() {
    let texts = [MIXED, MIXED_RTL, RTL, COMPOUND, WORDS];
    let texts = texts.map(String::from).into_iter();
    for text in texts.chain(random_texts(300)) {
        let text = text.as_str();
        let shown = wrapped(text, 90.0);
        let mut read = Vec::new();
        for line in 0..shown.line_count() {
            for (range, place) in shown.letters(line) {
                let mut highlighted = Vec::new();
                shown.highlight(range.clone(), |part| {
                    highlighted.push(part);
                });
                let same = |part: &Rect| {
                    (part.x0 - place.x0).abs() < 0.01
                        && (part.x1 - place.x1).abs() < 0.01
                        && part.y0 == place.y0
                };
                assert!(
                    highlighted.iter().any(same),
                    "{range:?} of {text:?}: {place:?}, not {highlighted:?}"
                );
                // A caret is on either side of it, but kept in the width.
                let sides = [
                    TextPosition::before(range.start),
                    TextPosition::after(range.end),
                ];
                let mut sides = sides.map(|side| shown.caret(side));
                sides.sort_by(|a, b| a.x0.total_cmp(&b.x0));
                for (caret, x) in
                    sides.into_iter().zip([place.x0, place.x1])
                {
                    let x = x
                        .clamp(0.0, 90.0_f64.max(shown.size().width));
                    assert!(
                        (caret.x0 - x).abs() < 0.01
                            && caret.y0 == place.y0,
                        "beside {range:?} of {text:?}: {caret:?}"
                    );
                }
                read.push(range);
            }
        }
        let starts: Vec<_> = read
            .iter()
            .map(|letter| letter.start)
            .chain([text.len()])
            .collect();
        assert_eq!(starts, letter_starts(text));
        assert_eq!(shown.letters(99).count(), 0);
    }
}
