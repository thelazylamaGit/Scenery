//! Where the caret stops, and deleting does, going by letters or words of
//! one paragraph.

use std::ops::Range;

use scenery_text::{Affinity, TextPosition};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Where a step of one word stops, which platforms differ on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WordStop {
    /// At the start of the next word, with punctuation a word of its own,
    /// as on Windows.
    Start,
    /// At the end of the word, past any punctuation before it, as on macOS
    /// and Linux.
    End,
}

/// What a run of letters is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Word,
    Punctuation,
}

impl Kind {
    fn of(run: &str) -> Self {
        if run.chars().all(char::is_whitespace) {
            Self::Space
        } else if run
            .contains(|c: char| c.is_alphanumeric() || c == '_')
        {
            Self::Word
        } else {
            Self::Punctuation
        }
    }

    fn is_stop(self, stop: WordStop) -> bool {
        match stop {
            WordStop::Start => self != Self::Space,
            WordStop::End => self == Self::Word,
        }
    }
}

/// What a press of the pointer selects, and a drag after it goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    /// Nothing: it puts the caret somewhere.
    Letter,
    /// The word, marks or spaces under it.
    Word,
    /// All up to the line breaks around it.
    Paragraph,
}

impl Unit {
    /// What the last of `count` quick presses selects. A fourth starts
    /// over.
    pub(crate) fn of_presses(count: u8) -> Self {
        match count.saturating_sub(1) % 3 {
            0 => Self::Letter,
            1 => Self::Word,
            _ => Self::Paragraph,
        }
    }

    /// The one of these at `at` in `text`.
    pub(crate) fn around(
        self,
        text: &str,
        at: TextPosition,
    ) -> Range<usize> {
        let TextPosition { offset, affinity } = at;
        match self {
            Self::Letter => offset..offset,
            Self::Word => word_at(text, offset, affinity),
            Self::Paragraph => {
                let start = text[..offset].rfind('\n');
                let end = text[offset..].find('\n');
                start.map_or(0, |at| at + 1)
                    ..end.map_or(text.len(), |at| offset + at)
            }
        }
    }
}

/// The word, marks or spaces at `at`: between two, those `affinity` says
/// it is beside.
fn word_at(
    text: &str,
    at: usize,
    affinity: Affinity,
) -> Range<usize> {
    let before = at == text.len()
        || (at > 0 && affinity == Affinity::Upstream);
    let mut found: Option<(Range<usize>, Kind)> = None;
    for (start, run) in text.split_word_bound_indices() {
        let kind = Kind::of(run);
        let end = start + run.len();
        match &mut found {
            // Unicode has each mark a run of its own.
            Some((range, last))
                if *last == kind && kind != Kind::Word =>
            {
                range.end = end;
            }
            Some((range, _))
                if at < range.end || (before && at == range.end) =>
            {
                break;
            }
            _ => found = Some((start..end, kind)),
        }
    }
    found.map_or(0..0, |(range, _)| range)
}

/// The end of the letter after `at`, which is short of `text`'s end.
pub(super) fn letter_after(text: &str, at: usize) -> usize {
    let letter = text[at..].graphemes(true).next();
    at + letter.map_or(0, str::len)
}

/// The start of the letter before `at`, which is past `text`'s start.
pub(super) fn letter_before(text: &str, at: usize) -> usize {
    let letter = text[..at].graphemes(true).next_back();
    at - letter.map_or(0, str::len)
}

/// The start of the letter `at` is inside, or `at` if it is between two.
pub(super) fn letter_start(text: &str, at: usize) -> usize {
    let at = text.floor_char_boundary(at);
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    // Only fails if given the text in chunks.
    match cursor.is_boundary(text, 0) {
        Ok(false) => letter_before(text, at),
        _ => at,
    }
}

/// Where a step of one word from `at` stops.
pub(super) fn word_after(
    text: &str,
    at: usize,
    stop: WordStop,
) -> usize {
    word_stops(text, stop)
        .find(|&place| place > at)
        .unwrap_or(text.len())
}

/// Where words start, with punctuation a word of its own.
pub(crate) fn word_starts(text: &str) -> impl Iterator<Item = usize> {
    word_stops(text, WordStop::Start)
}

fn word_stops(
    text: &str,
    stop: WordStop,
) -> impl Iterator<Item = usize> {
    let mut in_punctuation = false;
    text.split_word_bound_indices()
        .filter_map(move |(start, run)| {
            let kind = Kind::of(run);
            // Unicode has each mark a run of its own.
            let more = in_punctuation && kind == Kind::Punctuation;
            in_punctuation = kind == Kind::Punctuation;
            (!more && kind.is_stop(stop)).then_some(match stop {
                WordStop::Start => start,
                WordStop::End => start + run.len(),
            })
        })
}

/// The start of the word before `at`, or that `at` is inside.
pub(super) fn word_before(
    text: &str,
    at: usize,
    stop: WordStop,
) -> usize {
    let mut found = None;
    for (start, run) in text[..at].split_word_bound_indices().rev() {
        let kind = Kind::of(run);
        match found {
            None if kind.is_stop(stop) => {
                found = Some((start, kind));
            }
            Some((_, Kind::Punctuation))
                if kind == Kind::Punctuation =>
            {
                found = Some((start, kind));
            }
            None => {}
            Some(_) => break,
        }
    }
    found.map_or(0, |(start, _)| start)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stop from the start of `text`, and from its end.
    fn stops(text: &str, stop: WordStop) -> [Vec<usize>; 2] {
        let after = std::iter::successors(Some(0), |&at| {
            (at < text.len()).then(|| word_after(text, at, stop))
        });
        let before = std::iter::successors(Some(text.len()), |&at| {
            (at > 0).then(|| word_before(text, at, stop))
        });
        [after.collect(), before.collect()]
    }

    #[test]
    fn steps_stop_where_the_platform_has_them() {
        let text = "one  two, don't";
        let [after, before] = stops(text, WordStop::Start);
        assert_eq!(after, [0, 5, 8, 10, 15]);
        assert_eq!(before, [15, 10, 8, 5, 0]);
        let [after, before] = stops(text, WordStop::End);
        assert_eq!(after, [0, 3, 8, 15]);
        assert_eq!(before, [15, 10, 5, 0]);
    }

    #[test]
    fn a_step_from_inside_a_word_leaves_it() {
        let text = "one two";
        assert_eq!(word_before(text, 6, WordStop::Start), 4);
        assert_eq!(word_after(text, 1, WordStop::Start), 4);
        assert_eq!(word_after(text, 1, WordStop::End), 3);
    }

    #[test]
    fn a_press_selects_what_it_is_beside() {
        let text = "one  two->x\nnext";
        let at = |unit: Unit, at| &text[unit.around(text, at)];
        let word = |place| at(Unit::Word, place);
        assert_eq!(word(TextPosition::before(1)), "one");
        assert_eq!(word(TextPosition::after(3)), "one");
        assert_eq!(word(TextPosition::before(3)), "  ");
        assert_eq!(word(TextPosition::before(8)), "->");
        assert_eq!(word(TextPosition::after(9)), "->");
        assert_eq!(word(TextPosition::before(10)), "x");
        assert_eq!(word(TextPosition::before(text.len())), "next");
        let line = |place| at(Unit::Paragraph, place);
        assert_eq!(line(TextPosition::before(4)), "one  two->x");
        assert_eq!(line(TextPosition::before(12)), "next");
        assert_eq!(at(Unit::Letter, TextPosition::before(4)), "");
        assert_eq!(word_at("", 0, Affinity::Upstream), 0..0);
        let units = [1, 2, 3, 4].map(Unit::of_presses);
        assert_eq!(units[0], units[3]);
        assert_eq!(units[1..3], [Unit::Word, Unit::Paragraph]);
    }

    #[test]
    fn code_marks_go_together_and_names_stay_whole() {
        let text = "foo_bar->b  ";
        let [after, before] = stops(text, WordStop::Start);
        assert_eq!(after, [0, 7, 9, 12]);
        assert_eq!(before, [12, 9, 7, 0]);
        // Only spaces are left.
        assert_eq!(word_before("  ", 2, WordStop::Start), 0);
        assert_eq!(word_after("  ", 0, WordStop::End), 2);
    }

    #[test]
    fn letters_are_whole_whatever_they_are_made_of() {
        let text = "e\u{301}👩\u{200d}💻a";
        let end = text.len() - 1;
        assert_eq!(letter_after(text, 0), 3);
        assert_eq!(letter_after(text, 3), end);
        assert_eq!(letter_before(text, end), 3);
        assert_eq!(letter_before(text, 3), 0);
        for at in 0..=text.len() {
            let start = [0, 3, end, end + 1]
                .into_iter()
                .rfind(|&start| start <= at);
            assert_eq!(Some(letter_start(text, at)), start);
        }
        // Accents stay with their word.
        let [after, _] = stops("cafe\u{301} b", WordStop::Start);
        assert_eq!(after, [0, 7, 8]);
    }
}
