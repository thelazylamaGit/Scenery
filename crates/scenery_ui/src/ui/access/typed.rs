//! Describing a text field's text to assistive technology.
//!
//! AccessKit reads text by runs: a node for each line, with the bytes each
//! letter takes and where it is drawn, and a selection from a letter of
//! one run to a letter of another. Together the runs hold all the text,
//! line breaks too, so an offset in it is found by counting through them.

use accesskit::{Action, Node, Role, TextDirection, TextSelection};
use kurbo::{Rect, Vec2};
use scenery_text::{Affinity, TextPosition};

use super::{Item, rect};
use crate::edit::{Lines, Selection, Shown, word_starts};
use crate::field::Field;

/// The most letters in a run. AccessKit counts to the start of a word in
/// a byte; a line break may come after these.
const LONGEST: usize = 254;

/// What a field is.
pub(super) fn role(field: &Field) -> Role {
    match field.editor.lines() {
        Lines::One => Role::TextInput,
        Lines::Many => Role::MultilineTextInput,
    }
}

/// Says in `node` what `field` holds and can be asked, apart from its
/// text. Returns the runs of that, which starts at `origin`.
pub(super) fn describe(
    field: &Field,
    origin: Vec2,
    node: &mut Node,
) -> Vec<(u64, Node)> {
    if let Some(placeholder) = field.placeholder() {
        node.set_placeholder(placeholder);
    }
    if !node.is_disabled() {
        node.add_action(Action::SetValue);
        node.add_action(Action::ReplaceSelectedText);
        node.add_action(Action::SetTextSelection);
    }
    let mut runs = Vec::new();
    let mut shown = field.editor.paragraphs().peekable();
    while let Some(paragraph) = shown.next() {
        let breaks = shown.peek().is_some();
        paragraph_runs(&paragraph, breaks, origin, &mut runs);
    }
    (0..).zip(runs).collect()
}

/// Adds the runs of `shown`, which a line break follows if it `breaks`.
fn paragraph_runs(
    shown: &Shown<'_>,
    breaks: bool,
    origin: Vec2,
    runs: &mut Vec<Node>,
) {
    let Shown {
        text, paragraph, ..
    } = *shown;
    let down = origin + Vec2::new(0.0, shown.top);
    let mut words = word_starts(text).peekable();
    let lines = paragraph.line_count();
    let mut letters = Vec::new();
    for line in 0..lines {
        letters.clear();
        for (range, place) in paragraph.letters(line) {
            if u8::try_from(range.len()).is_ok() {
                letters.push((range, place));
                continue;
            }
            // A letter with that many accents is given in pieces.
            let start = range.start;
            letters.extend(text[range].char_indices().map(
                |(at, piece)| {
                    let at = start + at;
                    (at..at + piece.len_utf8(), place)
                },
            ));
        }
        let ordered = |by: fn(&Rect, &Rect) -> bool| {
            letters.windows(2).all(|two| by(&two[0].1, &two[1].1))
        };
        // Where a line has both, where letters are is left unsaid.
        let direction = if ordered(|a, b| a.x0 <= b.x0) {
            Some(TextDirection::LeftToRight)
        } else if ordered(|a, b| a.x0 >= b.x0) {
            Some(TextDirection::RightToLeft)
        } else {
            None
        };
        let parts = letters.len().div_ceil(LONGEST).max(1);
        for part in 0..parts {
            let start = part * LONGEST;
            let end = letters.len().min(start + LONGEST);
            let part_of_line = &letters[start..end];
            let ends = part + 1 == parts && line + 1 == lines;

            let bounds = part_of_line
                .iter()
                .map(|(_, place)| *place)
                .reduce(|all, place| all.union(place))
                .unwrap_or_else(|| {
                    paragraph.caret(TextPosition::before(0))
                });
            let mut value = match part_of_line {
                [(first, _), .., (last, _)] => {
                    text[first.start..last.end].to_owned()
                }
                [(only, _)] => text[only.clone()].to_owned(),
                [] => String::new(),
            };
            let mut lengths: Vec<u8> = part_of_line
                .iter()
                .map(|(range, _)| range.len() as u8)
                .collect();
            let mut starts = Vec::new();
            for (at, (range, _)) in part_of_line.iter().enumerate() {
                if words.next_if(|word| *word < range.end).is_some() {
                    starts.push(at as u8);
                }
            }
            if ends && breaks {
                value.push('\n');
                lengths.push(1);
            }

            let mut node = Node::new(Role::TextRun);
            node.set_value(value);
            node.set_bounds(rect(bounds + down));
            if let Some(direction) = direction {
                let mut places: Vec<f32> = part_of_line
                    .iter()
                    .map(|(_, place)| match direction {
                        TextDirection::RightToLeft => {
                            (bounds.x1 - place.x1) as f32
                        }
                        _ => (place.x0 - bounds.x0) as f32,
                    })
                    .collect();
                let mut widths: Vec<f32> = part_of_line
                    .iter()
                    .map(|(_, place)| place.width() as f32)
                    .collect();
                if ends && breaks {
                    places.push(bounds.width() as f32);
                    widths.push(0.0);
                }
                node.set_text_direction(direction);
                node.set_character_positions(places);
                node.set_character_widths(widths);
            }
            node.set_character_lengths(lengths);
            node.set_word_starts(starts);
            runs.push(node);
        }
    }
}

/// Says how a field's `runs` go on from each other, and which of them
/// `selection` is in.
pub(super) fn connect(
    node: &mut Node,
    runs: &mut [Item],
    selection: Selection,
) {
    for at in 1..runs.len() {
        let [one, next] = &mut runs[at - 1..=at] else {
            continue;
        };
        let top = |item: &Item| item.node.bounds().map(|b| b.y0);
        if top(one) == top(next) {
            one.node.set_next_on_line(next.id);
            next.node.set_previous_on_line(one.id);
        }
    }
    let anchor = if selection.is_caret() {
        selection.focus
    } else {
        TextPosition::before(selection.anchor)
    };
    if let Some(anchor) = place(runs, anchor)
        && let Some(focus) = place(runs, selection.focus)
    {
        node.set_text_selection(TextSelection { anchor, focus });
    }
}

fn text_of(run: &Item) -> &str {
    run.node.value().unwrap_or_default()
}

/// The place AccessKit has for `at`.
fn place(
    runs: &[Item],
    at: TextPosition,
) -> Option<accesskit::TextPosition> {
    let mut start = 0;
    for (index, run) in runs.iter().enumerate() {
        let text = text_of(run);
        let end = start + text.len();
        // The end of a wrapped line is also the start of the next.
        let ends_here = index + 1 == runs.len()
            || at.affinity == Affinity::Upstream
                && !text.ends_with('\n');
        if at.offset < end || at.offset == end && ends_here {
            let mut left = at.offset - start;
            let character_index = run
                .node
                .character_lengths()
                .iter()
                .take_while(|&&length| {
                    let inside = left >= usize::from(length);
                    left = left.saturating_sub(length.into());
                    inside
                })
                .count();
            return Some(accesskit::TextPosition {
                node: run.id,
                character_index,
            });
        }
        start = end;
    }
    None
}

/// The offset that is at `place`.
fn offset(
    runs: &[Item],
    place: accesskit::TextPosition,
) -> Option<TextPosition> {
    let index = runs.iter().position(|run| run.id == place.node)?;
    let start: usize =
        runs[..index].iter().map(|run| text_of(run).len()).sum();
    let lengths = runs[index].node.character_lengths();
    let within: usize = lengths
        .iter()
        .take(place.character_index)
        .map(|&length| usize::from(length))
        .sum();
    let offset = start + within;
    // The end of a line, not the start of the next.
    Some(if place.character_index >= lengths.len() {
        TextPosition::after(offset)
    } else {
        TextPosition::before(offset)
    })
}

/// What `asked` selects.
pub(super) fn selection(
    runs: &[Item],
    asked: &TextSelection,
) -> Option<Selection> {
    Some(Selection {
        anchor: offset(runs, asked.anchor)?.offset,
        focus: offset(runs, asked.focus)?,
    })
}
