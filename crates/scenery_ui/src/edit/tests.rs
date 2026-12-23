use kurbo::Point;
use scenery_text::{
    FIRA_SANS, FontSystem, LayoutStyle, TextPosition,
};

use super::{
    Command, Direction, Editor, Lines, Move, Reach, Reply, Selection,
    Splice, WordStop,
};

/// An editor and the fonts it lays out with.
struct Field {
    editor: Editor,
    fonts: FontSystem,
}

impl Field {
    /// `text`, in which `|` is where the caret is, or two where a
    /// selection starts and ends.
    fn new(text: &str) -> Self {
        let mut editor = Editor::new(Lines::Many, WordStop::Start);
        let mut parts = text.split('|');
        let start = parts.next().unwrap().len();
        let selected = parts.next().unwrap_or_default().len();
        editor.set_text(&text.replace('|', ""));
        editor.select(Selection {
            anchor: start,
            focus: TextPosition::after(
                if text.matches('|').count() == 2 {
                    start + selected
                } else {
                    start
                },
            ),
        });
        let fonts = FontSystem::bundled(FIRA_SANS);
        Self { editor, fonts }
    }

    fn apply(&mut self, command: Command<'_>) -> Option<Splice> {
        match self.editor.apply(command, &mut self.fonts) {
            Reply::Taken(splice) => splice,
            Reply::Refused => panic!("{command:?} is refused"),
        }
    }

    fn refuses(&mut self, command: Command<'_>) -> bool {
        self.editor.apply(command, &mut self.fonts) == Reply::Refused
    }

    /// The text, marked as [`new`](Self::new) takes it.
    fn shown(&self) -> String {
        let mut text = self.editor.text();
        let selection = self.editor.selection();
        let range = selection.range();
        text.insert(range.end, '|');
        if !selection.is_caret() {
            text.insert(range.start, '|');
        }
        text
    }

    fn moved(&mut self, to: Move) -> String {
        self.apply(Command::Move(to));
        self.shown()
    }

    fn caret_at(&mut self, offset: usize) {
        self.editor
            .select(Selection::caret(TextPosition::before(offset)));
    }
}

const BACK: Command<'_> =
    Command::Delete(Direction::Back, Reach::Letter);
const FORWARD: Command<'_> =
    Command::Delete(Direction::Forward, Reach::Letter);

#[test]
fn typing_replaces_the_selection_and_deleting_takes_it() {
    let mut field = Field::new("one |two| three");
    field.apply(Command::Insert("2"));
    assert_eq!(field.shown(), "one 2| three");
    let mut field = Field::new("one |two| three");
    field.apply(Command::Delete(Direction::Back, Reach::Word));
    assert_eq!(field.shown(), "one | three");
}

#[test]
fn deleting_takes_whole_letters_words_and_lines() {
    let delete = |text, direction, reach| {
        let mut field = Field::new(text);
        field.apply(Command::Delete(direction, reach));
        field.shown()
    };
    use Direction::{Back, Forward};
    use Reach::{Letter, Line, Word};
    assert_eq!(delete("e\u{301}|x", Back, Letter), "|x");
    assert_eq!(delete("|e\u{301}x", Forward, Letter), "|x");
    assert_eq!(delete("a\n|b", Back, Letter), "a|b");
    assert_eq!(delete("a|\nb", Forward, Letter), "a|b");
    assert_eq!(delete("|a", Back, Letter), "|a");
    assert_eq!(delete("a|", Forward, Letter), "a|");
    assert_eq!(delete("one two|", Back, Word), "one |");
    assert_eq!(delete("|one two", Forward, Word), "|two");
    assert_eq!(delete("a\none t|wo\nb", Back, Line), "a\n|wo\nb");
    assert_eq!(delete("a\no|ne two\nb", Forward, Line), "a\no|\nb");
    assert_eq!(delete("a\n|b", Back, Line), "a|b");
}

#[test]
fn an_edit_touches_and_shapes_only_its_paragraphs() {
    let lines: Vec<_> =
        (0..200).map(|n| format!("line {n}")).collect();
    let mut field = Field::new(&lines.join("\n"));
    let unshaped = |field: &Field| -> Vec<usize> {
        let blocks = field.editor.blocks().iter().enumerate();
        blocks
            .filter(|(_, block)| !block.is_shaped())
            .map(|(index, _)| index)
            .collect()
    };
    let touched = |start, removed, inserted| {
        Some(Splice {
            start,
            removed,
            inserted,
        })
    };
    assert_eq!(unshaped(&field).len(), 200);
    let size = field.editor.size(&mut field.fonts);
    assert_eq!(unshaped(&field), []);

    let start: usize =
        lines[..100].iter().map(|line| line.len() + 1).sum();
    field.caret_at(start + 2);
    let typed = field.apply(Command::Insert("X"));
    assert_eq!(typed, touched(100, 1, 1));
    assert_eq!(unshaped(&field), [100]);
    assert_eq!(
        field.editor.size(&mut field.fonts).height,
        size.height
    );

    let broken = field.apply(Command::Insert("\n"));
    assert_eq!(broken, touched(100, 1, 2));
    assert_eq!(unshaped(&field), [100, 101]);
    let taller = field.editor.size(&mut field.fonts);
    assert!(taller.height > size.height);

    assert_eq!(field.apply(BACK), touched(100, 2, 1));
    assert_eq!(unshaped(&field), [100]);
    field.editor.size(&mut field.fonts);
    // Moving, and other widths, need nothing shaped.
    field.apply(Command::Move(Move::Lines(3)));
    field.editor.wrap(30.0);
    assert!(field.editor.size(&mut field.fonts).height > size.height);
    assert_eq!(unshaped(&field), []);
}

#[test]
fn styles_and_fonts_shape_the_text_again() {
    let mut field = Field::new("some words|");
    let size = field.editor.size(&mut field.fonts);
    let big = LayoutStyle {
        size: LayoutStyle::default().size * 2.0,
        ..LayoutStyle::default()
    };
    field.editor.set_style(big.clone());
    let bigger = field.editor.size(&mut field.fonts);
    assert!(bigger.width > size.width * 1.9);
    // The width wrapped to isn't the style's to say.
    field.editor.wrap(bigger.width * 0.75);
    let wrapped = field.editor.size(&mut field.fonts);
    field.editor.set_style(big);
    assert!(field.editor.blocks()[0].is_shaped());
    assert_eq!(field.editor.size(&mut field.fonts), wrapped);

    let bold = include_bytes!(
        "../../../scenery_text/fonts/FiraSans-Bold.ttf"
    );
    assert!(field.fonts.register_font(bold));
    field.editor.use_fonts(&field.fonts);
    assert!(!field.editor.blocks()[0].is_shaped());
}

#[test]
fn one_line_keeps_no_breaks() {
    let mut editor = Editor::new(Lines::One, WordStop::Start);
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    editor.set_text("a\r\nb");
    editor.apply(Command::Paste("\nc"), &mut fonts);
    editor.compose("d\ne", None);
    assert_eq!(editor.text(), "a b cd e");
}

// Moving.

#[test]
fn left_and_right_leave_a_selection_at_the_end_they_point_to() {
    let mut field = Field::new("one |two| three");
    assert_eq!(field.moved(Move::Left), "one |two three");
    let mut field = Field::new("one |two| three");
    assert_eq!(field.moved(Move::Right), "one two| three");
    assert_eq!(field.moved(Move::Right), "one two |three");
    field.apply(Command::Select(Move::Right));
    field.apply(Command::Select(Move::WordRight));
    assert_eq!(field.shown(), "one two |three|");
    assert_eq!(field.editor.selected_text(), "three");
}

#[test]
fn letters_and_words_cross_from_one_paragraph_to_the_next() {
    let mut field = Field::new("ab c\nd|");
    let mut stops = |to, count| -> Vec<String> {
        (0..count).map(|_| field.moved(to)).collect()
    };
    assert_eq!(
        stops(Move::Left, 7),
        [
            "ab c\n|d", "ab c|\nd", "ab |c\nd", "ab| c\nd",
            "a|b c\nd", "|ab c\nd", "|ab c\nd"
        ]
    );
    assert_eq!(
        stops(Move::WordRight, 5),
        ["ab |c\nd", "ab c|\nd", "ab c\n|d", "ab c\nd|", "ab c\nd|"]
    );
    assert_eq!(
        stops(Move::WordLeft, 5),
        ["ab c\n|d", "ab c|\nd", "ab |c\nd", "|ab c\nd", "|ab c\nd"]
    );
    assert_eq!(stops(Move::Right, 6)[4..], ["ab c\n|d", "ab c\nd|"]);
}

#[test]
fn arrows_point_the_way_the_caret_goes_in_text_read_right_to_left() {
    // Three letters each, two bytes a letter.
    let text = "שלום\nabc\nעולם";
    let mut field = Field::new(text);
    field.caret_at(0);
    let mut x = f64::INFINITY;
    for letter in 1..=4 {
        field.apply(Command::Move(Move::Left));
        let selection = field.editor.selection();
        assert_eq!(selection.focus.offset, letter * 2);
        let caret = field.editor.caret(&mut field.fonts);
        assert!(caret.x0 < x);
        x = caret.x0;
    }
    // On to the next paragraph, at its side toward the caret.
    field.apply(Command::Move(Move::Left));
    assert_eq!(field.editor.selection().focus.offset, 12);
    // Words, too.
    field.caret_at(0);
    field.apply(Command::Move(Move::WordLeft));
    assert_eq!(field.editor.selection().focus.offset, 8);
    field.apply(Command::Move(Move::WordRight));
    assert_eq!(field.editor.selection().focus.offset, 0);
}

#[test]
fn up_and_down_keep_to_where_on_the_line_they_began() {
    let mut field =
        Field::new("a long line|\nab\n\nanother long line");
    let started = field.editor.caret(&mut field.fonts);
    assert_eq!(
        field.moved(Move::Lines(1)),
        "a long line\nab|\n\nanother long line"
    );
    assert_eq!(
        field.moved(Move::Lines(1)),
        "a long line\nab\n|\nanother long line"
    );
    field.moved(Move::Lines(1));
    let long = field.editor.caret(&mut field.fonts);
    assert!((long.x0 - started.x0).abs() < 8.0, "{long:?}");
    // Past the ends of the text is its start and end.
    assert!(field.moved(Move::Lines(1)).ends_with('|'));
    assert!(field.moved(Move::Lines(-9)).starts_with('|'));
    field.moved(Move::Lines(isize::MAX));
    // And back, still where it began.
    assert_eq!(
        field.moved(Move::Lines(-3)),
        "a long line|\nab\n\nanother long line"
    );
    // Any other move begins somewhere new.
    field.moved(Move::LineStart);
    assert_eq!(
        field.moved(Move::Lines(1)),
        "a long line\n|ab\n\nanother long line"
    );
}

#[test]
fn lines_are_as_they_are_wrapped() {
    let mut field = Field::new("|the quick brown fox\njumps");
    let one_line = field.editor.size(&mut field.fonts);
    field.editor.wrap(one_line.width * 0.6);
    let size = field.editor.size(&mut field.fonts);
    assert_eq!(size.height, one_line.height * 1.5, "three lines");
    let end = field.moved(Move::LineEnd);
    assert!(end.starts_with("the quick"), "{end}");
    assert!(!end.contains("|\n"), "{end}");
    field.moved(Move::Lines(1));
    assert_eq!(
        field.moved(Move::LineEnd),
        "the quick brown fox|\njumps"
    );
    assert_eq!(
        field.moved(Move::ParagraphStart),
        "|the quick brown fox\njumps"
    );
    assert_eq!(
        field.moved(Move::ParagraphEnd),
        "the quick brown fox|\njumps"
    );
    assert_eq!(field.moved(Move::End), "the quick brown fox\njumps|");
    assert_eq!(
        field.moved(Move::Start),
        "|the quick brown fox\njumps"
    );
}

#[test]
fn a_point_is_the_caret_nearest_it() {
    let source = "the quick brown fox\n\njumps";
    let mut field = Field::new(source);
    field.editor.wrap(90.0);
    let size = field.editor.size(&mut field.fonts);
    for offset in 0..=source.len() {
        field.caret_at(offset);
        let caret = field.editor.caret(&mut field.fonts);
        let hit = field.editor.hit(caret.center(), &mut field.fonts);
        assert_eq!(hit.offset, offset);
    }
    let mut hit =
        |x, y| field.editor.hit(Point::new(x, y), &mut field.fonts);
    assert_eq!(hit(0.0, -50.0).offset, 0);
    assert_eq!(hit(500.0, size.height + 50.0).offset, source.len());
}

#[test]
fn places_inside_a_letter_become_its_start() {
    let mut field = Field::new("ae\u{301}b");
    for offset in 1..=3 {
        field.caret_at(offset);
        assert_eq!(field.editor.selection().focus.offset, 1);
    }
    field.caret_at(99);
    assert_eq!(field.shown(), "ae\u{301}b|");
}

// Undoing.

#[test]
fn typing_is_undone_by_the_phrase() {
    let mut field = Field::new("|");
    for letter in ["a", "b", "\n", "c", "d"] {
        field.apply(Command::Insert(letter));
    }
    let mut undone = || {
        field.apply(Command::Undo);
        field.shown()
    };
    assert_eq!(undone(), "ab\n|");
    assert_eq!(undone(), "ab|");
    assert_eq!(undone(), "|");
    assert_eq!(undone(), "|", "there is nothing before it");
    for _ in 0..4 {
        field.apply(Command::Redo);
    }
    assert_eq!(field.shown(), "ab\ncd|");
}

#[test]
fn moving_deleting_and_pasting_start_steps_of_their_own() {
    let mut field = Field::new("|");
    field.apply(Command::Insert("abc"));
    field.apply(Command::Move(Move::Left));
    field.apply(Command::Move(Move::Right));
    field.apply(Command::Insert("d"));
    field.apply(BACK);
    field.apply(BACK);
    field.apply(Command::Paste("xyz"));
    field.apply(Command::Insert("!"));
    let states: Vec<_> = (0..5)
        .map(|_| {
            field.apply(Command::Undo);
            field.shown()
        })
        .collect();
    assert_eq!(states, ["abxyz|", "ab|", "abcd|", "abc|", "|"]);
    field.apply(Command::Insert("new"));
    assert_eq!(field.apply(Command::Redo), None);
}

#[test]
fn deleting_forward_is_one_step_and_undone_in_place() {
    let mut field = Field::new("ab|cde");
    field.apply(FORWARD);
    field.apply(FORWARD);
    assert_eq!(field.shown(), "ab|e");
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "ab|cde");
    field.apply(Command::Redo);
    assert_eq!(field.shown(), "ab|e");
}

#[test]
fn undoing_selects_again_what_was_replaced() {
    let mut field = Field::new("one |two| three");
    field.apply(Command::Insert("a"));
    field.apply(Command::Insert("b"));
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "one |two| three");
}

#[test]
fn only_so_many_steps_are_kept() {
    let mut field = Field::new("|");
    for _ in 0..1_100 {
        field.apply(Command::Paste("x"));
    }
    assert_eq!(field.editor.steps(), 1_000);
    for _ in 0..1_100 {
        field.apply(Command::Undo);
    }
    assert_eq!(field.editor.text(), "x".repeat(100));
}

// Composing.

const NIHON: &str = "にほん";

#[test]
fn what_is_composed_lands_where_it_was_shown_whatever_is_pressed() {
    let mut field = Field::new("abc|");
    field.editor.compose(NIHON, Some(9..9));
    assert_eq!(field.shown(), "abcにほん|");
    assert_eq!(field.editor.composing(), Some(3..12));
    for command in [
        Command::Move(Move::Left),
        Command::Select(Move::Start),
        BACK,
        Command::Paste("z"),
        Command::SelectAll,
        Command::Undo,
    ] {
        assert!(field.refuses(command), "{command:?}");
    }
    assert_eq!(field.shown(), "abcにほん|");
    // A pointer still moves the caret.
    field.caret_at(0);
    field.apply(Command::Insert("日本"));
    assert_eq!(field.shown(), "abc日本|");
    assert_eq!(field.editor.composing(), None);
    assert_eq!(field.moved(Move::Left), "abc日|本");
}

#[test]
fn composing_over_a_selection_replaces_it_once() {
    let mut field = Field::new("one |two| three");
    field.editor.compose("に", None);
    assert_eq!(field.shown(), "one に| three");
    field.editor.compose("にほ", Some(3..6));
    assert_eq!(field.shown(), "one に|ほ| three");
    field.apply(Command::Insert("二"));
    assert_eq!(field.shown(), "one 二| three");
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "one |two| three");
    field.apply(Command::Redo);
    assert_eq!(field.shown(), "one 二| three");
}

#[test]
fn a_composition_is_one_step_however_it_came_about() {
    let mut field = Field::new("abc|");
    field.apply(Command::Insert("d"));
    for shown in ["に", "にほ", NIHON] {
        field.editor.compose(shown, None);
    }
    field.apply(Command::Insert("日本"));
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "abcd|");
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "abc|");
}

#[test]
fn an_empty_composition_gives_the_field_back() {
    // Window systems clear the composition and then enter its text, or
    // enter nothing and never say that it is over.
    for over in ["abc|", "a|b|c"] {
        let mut field = Field::new(over);
        assert_eq!(field.editor.compose("", None), None);
        field.editor.compose("に", None);
        field.caret_at(0);
        field.editor.compose("", None);
        assert_eq!(field.shown(), over);
        assert_eq!(field.editor.composing(), None);
        field.apply(Command::Insert("日"));
        let mut entered = Field::new(over);
        entered.apply(Command::Insert("日"));
        assert_eq!(field.shown(), entered.shown());
    }
}

#[test]
fn a_composition_can_be_dropped_or_kept_as_it_shows() {
    let mut field = Field::new("a|b|c");
    field.editor.compose("に", None);
    field.editor.cancel_composition();
    assert_eq!(field.shown(), "a|b|c");
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "a|b|c", "it was no step to undo");

    field.editor.compose("に", None);
    field.editor.finish_composition();
    assert_eq!(field.shown(), "aに|c");
    field.apply(Command::Undo);
    assert_eq!(field.shown(), "a|b|c");
}

#[test]
fn a_composition_s_selection_is_kept_within_it() {
    let mut field = Field::new("abc|def");
    field.editor.compose("に", Some(1..99));
    assert_eq!(field.shown(), "abc|に|def");
}

// Whole sessions.

/// Numbers that look random, the same each time.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }

    fn text(&mut self) -> String {
        let letters = [
            "a", " ", "\n", "é", "日", "_", ".", "\u{301}", "ש",
            "🎉", "\r\n",
        ];
        (0..self.below(4)).map(|_| self.pick(&letters)).collect()
    }
}

#[test]
fn any_session_undoes_back_through_every_state_and_forward_again() {
    use Direction::{Back, Forward};
    use Reach::{Letter, Line, Word};
    let moves = [
        Move::Left,
        Move::Right,
        Move::WordLeft,
        Move::WordRight,
        Move::LineStart,
        Move::LineEnd,
        Move::Lines(1),
        Move::Lines(-1),
        Move::Lines(-7),
        Move::ParagraphStart,
        Move::ParagraphEnd,
        Move::Start,
        Move::End,
    ];
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut field = Field::new("");
    for session in 0..2_000 {
        let stop = random.pick(&[WordStop::Start, WordStop::End]);
        field.editor = Editor::new(Lines::Many, stop);
        field.editor.set_text(&random.text());
        field.editor.wrap(random.pick(&[0.0, 1.0, 40.0]));
        let state = |field: &Field| {
            (field.editor.text(), field.editor.selection())
        };
        let first = state(&field);
        // What each step to undo began from.
        let mut began = Vec::new();
        for _ in 0..random.below(14) {
            let before = state(&field);
            let steps = field.editor.steps();
            let text = random.text();
            let to = random.pick(&moves);
            match random.below(9) {
                0..=2 => drop(field.apply(Command::Insert(&text))),
                3 => drop(field.apply(Command::Paste(&text))),
                4 => {
                    let way = random.pick(&[Back, Forward]);
                    let reach = random.pick(&[Letter, Word, Line]);
                    field.apply(Command::Delete(way, reach));
                }
                5 => drop(field.apply(Command::Move(to))),
                6 => drop(field.apply(Command::Select(to))),
                7 => field.editor.select(Selection {
                    anchor: random.below(24),
                    focus: TextPosition::before(random.below(24)),
                }),
                _ => {
                    field.editor.compose(&random.text(), None);
                    field.editor.compose(&text, Some(1..2));
                    match random.below(3) {
                        0 => drop(field.apply(Command::Insert("日"))),
                        1 => field.editor.finish_composition(),
                        _ => drop(field.editor.cancel_composition()),
                    }
                }
            }
            if field.editor.steps() > steps {
                began.push(before);
            }
            let (text, selection) = state(&field);
            assert!(text.get(selection.range()).is_some());
            assert!(!text.contains('\r'));
            field.editor.caret(&mut field.fonts);
        }
        let last = field.editor.text();
        while let Some(before) = began.pop() {
            field.apply(Command::Undo);
            assert_eq!(state(&field), before, "session {session}");
        }
        assert_eq!(field.editor.text(), first.0);
        while field.apply(Command::Redo).is_some() {}
        assert_eq!(field.editor.text(), last, "session {session}");
    }
}
