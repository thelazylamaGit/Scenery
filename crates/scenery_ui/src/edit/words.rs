//! Where the caret stops, and deleting does, going by letters or words of
//! one paragraph.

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
    let place = |(start, run): (usize, &str)| match stop {
        WordStop::Start => start,
        WordStop::End => start + run.len(),
    };
    let mut in_punctuation = false;
    text.split_word_bound_indices()
        .find(|&run| {
            let kind = Kind::of(run.1);
            // Unicode has each mark a run of its own.
            let more = in_punctuation && kind == Kind::Punctuation;
            in_punctuation = kind == Kind::Punctuation;
            !more && kind.is_stop(stop) && place(run) > at
        })
        .map_or(text.len(), place)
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
