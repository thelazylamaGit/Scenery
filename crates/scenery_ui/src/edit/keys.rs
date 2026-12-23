//! What a key press asks of a text, on each platform.

use ui_events::keyboard::{Key, KeyboardEvent, Modifiers, NamedKey};

use super::{Command, Direction, Lines, Move, Reach, WordStop};

/// Whose keys are followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keymap {
    /// Windows' and Linux's: Ctrl leads, and goes by words.
    Standard,
    /// macOS's: Cmd leads and goes to the ends, Option goes by words, and
    /// Ctrl has the Emacs keys every Cocoa field does.
    Mac,
}

impl Keymap {
    /// The keys of the platform this was built for.
    pub(crate) const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Standard
    };
}

impl WordStop {
    /// Where words stop on the platform this was built for.
    pub(crate) const CURRENT: Self = if cfg!(windows) {
        Self::Start
    } else {
        Self::End
    };
}

/// What a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action<'a> {
    Do(Command<'a>),
    /// Moves as many lines as show, down (1) or up (-1).
    Page(isize),
    Copy,
    Cut,
    Paste,
    /// Enter, on one line.
    Submit,
}

/// What `event` asks of a text of `lines`, or `None` if it means nothing
/// to one and is for others.
pub(crate) fn action(
    keymap: Keymap,
    lines: Lines,
    event: &KeyboardEvent,
) -> Option<Action<'_>> {
    let held = |keys| event.modifiers.intersects(keys);
    let (shift, alt) = (held(Modifiers::SHIFT), held(Modifiers::ALT));
    let (ctrl, meta) =
        (held(Modifiers::CONTROL), held(Modifiers::META));
    // Windows has AltGr, which types, as Ctrl and Alt together.
    let (leads, by_word, types) = match keymap {
        Keymap::Standard => (
            (ctrl && !alt) || meta,
            ctrl || alt,
            ctrl == alt && !meta,
        ),
        Keymap::Mac => (meta, alt, !ctrl && !meta),
    };
    let named = match &event.key {
        Key::Character(typed) if types => {
            return Some(Action::Do(Command::Insert(typed)));
        }
        Key::Character(letter) if leads => {
            return shortcut(letter, shift);
        }
        // Ctrl may have made a control character of the key.
        Key::Character(letter) if keymap == Keymap::Mac && ctrl => {
            return emacs(letter, shift);
        }
        Key::Named(named) => *named,
        _ => return None,
    };

    let to_ends = keymap == Keymap::Mac && meta;
    let pick = |ends, word, letter| match (to_ends, by_word) {
        (true, _) => ends,
        (_, true) => word,
        _ => letter,
    };
    let reach = if to_ends {
        Reach::Line
    } else if by_word {
        Reach::Word
    } else {
        Reach::Letter
    };
    let whole = keymap == Keymap::Standard && ctrl;
    let go = |to| Some(moving(to, shift));
    match named {
        NamedKey::ArrowLeft => {
            go(pick(Move::LineStart, Move::WordLeft, Move::Left))
        }
        NamedKey::ArrowRight => {
            go(pick(Move::LineEnd, Move::WordRight, Move::Right))
        }
        NamedKey::ArrowUp => go(pick(
            Move::Start,
            Move::ParagraphStart,
            Move::Lines(-1),
        )),
        NamedKey::ArrowDown => {
            go(pick(Move::End, Move::ParagraphEnd, Move::Lines(1)))
        }
        NamedKey::Home if whole => go(Move::Start),
        NamedKey::End if whole => go(Move::End),
        NamedKey::Home => go(Move::LineStart),
        NamedKey::End => go(Move::LineEnd),
        NamedKey::PageUp if lines == Lines::Many => {
            Some(Action::Page(-1))
        }
        NamedKey::PageDown if lines == Lines::Many => {
            Some(Action::Page(1))
        }
        NamedKey::Backspace => {
            Some(Action::Do(Command::Delete(Direction::Back, reach)))
        }
        NamedKey::Delete => Some(Action::Do(Command::Delete(
            Direction::Forward,
            reach,
        ))),
        NamedKey::Enter if leads || alt => None,
        NamedKey::Enter => Some(match lines {
            Lines::One => Action::Submit,
            Lines::Many => Action::Do(Command::Insert("\n")),
        }),
        NamedKey::Copy => Some(Action::Copy),
        NamedKey::Cut => Some(Action::Cut),
        NamedKey::Paste => Some(Action::Paste),
        NamedKey::Undo => Some(Action::Do(Command::Undo)),
        NamedKey::Redo => Some(Action::Do(Command::Redo)),
        _ => None,
    }
}

/// Moves to `to`, selecting what is passed with `shift` held.
fn moving(to: Move, shift: bool) -> Action<'static> {
    Action::Do(if shift {
        Command::Select(to)
    } else {
        Command::Move(to)
    })
}

/// What `letter` means with the key that leads shortcuts held.
fn shortcut(letter: &str, shift: bool) -> Option<Action<'static>> {
    // Caps Lock and Shift change the letter, not the shortcut.
    Some(match letter.to_lowercase().as_str() {
        "a" => Action::Do(Command::SelectAll),
        "c" => Action::Copy,
        "x" => Action::Cut,
        "v" => Action::Paste,
        "z" if shift => Action::Do(Command::Redo),
        "z" => Action::Do(Command::Undo),
        "y" => Action::Do(Command::Redo),
        _ => return None,
    })
}

/// What `letter` means with Ctrl held on macOS.
fn emacs(letter: &str, shift: bool) -> Option<Action<'static>> {
    Some(match letter.to_lowercase().as_str() {
        "a" => moving(Move::ParagraphStart, shift),
        "e" => moving(Move::ParagraphEnd, shift),
        "b" => moving(Move::Left, shift),
        "f" => moving(Move::Right, shift),
        "p" => moving(Move::Lines(-1), shift),
        "n" => moving(Move::Lines(1), shift),
        "h" => Action::Do(Command::Delete(
            Direction::Back,
            Reach::Letter,
        )),
        "d" => Action::Do(Command::Delete(
            Direction::Forward,
            Reach::Letter,
        )),
        "k" => Action::Do(Command::Delete(
            Direction::Forward,
            Reach::Line,
        )),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(key: Key, modifiers: Modifiers) -> KeyboardEvent {
        KeyboardEvent {
            key,
            modifiers,
            ..KeyboardEvent::default()
        }
    }

    /// What `key` asks of one line, as text to compare.
    fn asks(
        keymap: Keymap,
        key: Key,
        modifiers: Modifiers,
    ) -> String {
        let event = pressed(key, modifiers);
        format!("{:?}", action(keymap, Lines::One, &event))
    }

    fn letter(letter: &str) -> Key {
        Key::Character(letter.into())
    }

    const CTRL: Modifiers = Modifiers::CONTROL;
    const ALT: Modifiers = Modifiers::ALT;
    const META: Modifiers = Modifiers::META;
    const NONE: Modifiers = Modifiers::empty();

    #[test]
    fn letters_type_unless_a_key_that_leads_is_held() {
        let typed = r#"Some(Do(Insert("a")))"#;
        for (keymap, modifiers, expected) in [
            (Keymap::Standard, NONE, typed),
            (Keymap::Standard, Modifiers::SHIFT, typed),
            // AltGr, on Windows.
            (Keymap::Standard, CTRL | ALT, typed),
            (Keymap::Standard, CTRL, "Some(Do(SelectAll))"),
            (Keymap::Standard, ALT, "None"),
            (Keymap::Mac, NONE, typed),
            // Option types accents and signs.
            (Keymap::Mac, ALT, typed),
            (Keymap::Mac, META, "Some(Do(SelectAll))"),
            (Keymap::Mac, CTRL, "Some(Do(Move(ParagraphStart)))"),
        ] {
            assert_eq!(
                asks(keymap, letter("a"), modifiers),
                expected,
                "{keymap:?} {modifiers:?}"
            );
        }
        let redo = "Some(Do(Redo))";
        let shift = Modifiers::SHIFT;
        let standard = Keymap::Standard;
        assert_eq!(asks(standard, letter("Z"), CTRL | shift), redo);
        // An application's own.
        assert_eq!(asks(standard, letter("s"), CTRL), "None");
        assert_eq!(asks(Keymap::Mac, letter("s"), META), "None");
    }

    #[test]
    fn arrows_reach_as_far_as_the_platform_has_them() {
        let left = Key::Named(NamedKey::ArrowLeft);
        for (keymap, modifiers, expected) in [
            (Keymap::Standard, NONE, "Move(Left)"),
            (Keymap::Standard, CTRL, "Move(WordLeft)"),
            (Keymap::Mac, ALT, "Move(WordLeft)"),
            (Keymap::Mac, META, "Move(LineStart)"),
            (
                Keymap::Mac,
                META | Modifiers::SHIFT,
                "Select(LineStart)",
            ),
        ] {
            assert_eq!(
                asks(keymap, left.clone(), modifiers),
                format!("Some(Do({expected}))"),
                "{keymap:?} {modifiers:?}"
            );
        }
    }

    #[test]
    fn enter_is_a_line_break_only_where_there_are_several() {
        let enter = pressed(Key::Named(NamedKey::Enter), NONE);
        let ask = |lines| action(Keymap::Standard, lines, &enter);
        assert_eq!(ask(Lines::One), Some(Action::Submit));
        let breaks = Action::Do(Command::Insert("\n"));
        assert_eq!(ask(Lines::Many), Some(breaks));
        for key in [NamedKey::Tab, NamedKey::Escape, NamedKey::F1] {
            let event = pressed(Key::Named(key), NONE);
            let asked = action(Keymap::Standard, Lines::Many, &event);
            assert_eq!(asked, None, "{key:?}");
        }
    }
}
