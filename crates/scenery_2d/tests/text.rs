//! Texts: laid out once per change, painted with their selections'
//! colour, opacity and transform.

use std::sync::Arc;

use kurbo::{Point, Size};
use peniko::Color;
use scenery_2d::scenery_text::{TextAlign, TextRange};
use scenery_2d::{Id, Painter, Text, Transform, World};
use scenery_render::{
    DisplayList, Glyph, GlyphStyle, GlyphTransform, Item, View,
};

const VIEW: View = View {
    viewport: Size::new(400.0, 200.0),
    canvas: Size::new(400.0, 200.0),
    scale_factor: 1.0,
};

const ORANGE: Color = Color::from_rgb8(255, 134, 47);

/// Each glyph run painted: whether it is stroked, and its glyphs.
fn runs(world: &World) -> Vec<(bool, Vec<Glyph>)> {
    let mut list = DisplayList::new();
    Painter::default().paint(world, VIEW, &mut list);
    list.items()
        .map(|item| match item {
            Item::Glyphs { run, glyphs } => (
                matches!(run.style, GlyphStyle::Stroke(_)),
                glyphs.to_vec(),
            ),
            other => panic!("only glyphs were added, got {other:?}"),
        })
        .collect()
}

/// The glyphs of the one filled run painted.
fn glyphs(world: &World) -> Vec<Glyph> {
    let mut runs = runs(world);
    assert_eq!(runs.len(), 1, "one run");
    runs.remove(0).1
}

fn world_with(text: Text) -> (World, Id<Text>) {
    let mut world = World::new();
    let id = world.add(text);
    world.update();
    (world, id)
}

fn select(world: &mut World, text: Id<Text>, needle: &str) -> usize {
    let content = Arc::clone(&world[text].content);
    world[text].select(
        TextRange::find(content, needle, 0).expect("in the text"),
    )
}

#[test]
fn a_text_is_laid_out_by_update_and_painted_in_its_fill() {
    let (world, text) = world_with(Text::new("Hello").fill(ORANGE));
    assert!(world[text].size().width > 0.0);
    let glyphs = glyphs(&world);
    assert_eq!(glyphs.len(), 5);
    assert!(glyphs.iter().all(|g| g.color == ORANGE));
    assert!(
        glyphs
            .iter()
            .all(|g| g.transform == GlyphTransform::IDENTITY)
    );
}

#[test]
#[should_panic(expected = "call World::update")]
fn writing_a_text_needs_an_update_before_painting() {
    let (mut world, text) = world_with(Text::new("Hello"));
    world[text].content = "Bye".into();
    runs(&world);
}

#[test]
fn only_content_and_style_lay_a_text_out_again() {
    let (mut world, text) = world_with(Text::new("Hello"));
    let before = glyphs(&world);
    world[text].fill = ORANGE;
    world.transform_mut(text).unwrap().position.x = 10.0;
    world.update();
    let after = glyphs(&world);
    // Same glyphs in the same places in the run: only paint changed.
    assert_eq!(
        before.iter().map(|g| (g.id, g.x, g.y)).collect::<Vec<_>>(),
        after.iter().map(|g| (g.id, g.x, g.y)).collect::<Vec<_>>(),
    );
    let width = world[text].size().width;
    world[text].content = "Hello there".into();
    world.update();
    assert!(world[text].size().width > width);
}

#[test]
fn alignment_moves_the_block_to_the_position() {
    let first_x = |align| {
        let (world, _) = world_with(Text::new("Hi").align(align));
        let mut list = DisplayList::new();
        Painter::default().paint(&world, VIEW, &mut list);
        let Some(Item::Glyphs { run, glyphs }) = list.items().next()
        else {
            panic!("a glyph run");
        };
        (run.transform * Point::new(glyphs[0].x.into(), 0.0)).x
    };
    let (left, center, right) = (
        first_x(TextAlign::Left),
        first_x(TextAlign::Center),
        first_x(TextAlign::Right),
    );
    assert_eq!(left, VIEW.viewport.width / 2.0);
    assert!(right < center && center < left);
}

#[test]
fn a_selection_has_its_own_colour_and_opacity() {
    let (mut world, text) = world_with(Text::new("one two"));
    let two = select(&mut world, text, "two");
    let selection = world[text].selection_mut(two);
    selection.fill = Some(ORANGE);
    selection.opacity = 0.5;
    world.update();
    let glyphs = glyphs(&world);
    assert_eq!(glyphs[0].color, Color::WHITE);
    assert_eq!(glyphs.last().unwrap().color, ORANGE.with_alpha(0.5));
}

#[test]
fn a_hidden_selection_leaves_its_glyphs_out() {
    let (mut world, text) = world_with(Text::new("one two"));
    let two = select(&mut world, text, "two");
    world[text].selection_mut(two).opacity = 0.0;
    world.update();
    // "one" and the space.
    assert_eq!(glyphs(&world).len(), 4);
}

#[test]
fn a_selection_applies_only_to_the_content_it_was_made_from() {
    let (mut world, text) = world_with(Text::new("one two"));
    let two = select(&mut world, text, "two");
    world[text].selection_mut(two).fill = Some(ORANGE);
    world[text].content = "one too".into();
    world.update();
    assert!(glyphs(&world).iter().all(|g| g.color == Color::WHITE));
    // Seeking back restores the content, and the selection with it.
    world[text].content = "one two".into();
    world.update();
    assert_eq!(glyphs(&world).last().unwrap().color, ORANGE);
}

#[test]
fn a_selection_turns_and_scales_about_its_centre() {
    let (mut world, text) = world_with(Text::new("one two"));
    let plain = glyphs(&world);
    let two = select(&mut world, text, "two");
    world[text].selection_mut(two).transform = Transform {
        position: (0.0, 10.0).into(),
        scale: 2.0,
        rotation: 0.0,
    };
    world.update();
    let moved = glyphs(&world);
    // "one " stays; "two" doubles about its centre and rises 10 (y up
    // on the canvas, so -10 in the run's space).
    assert_eq!(moved[..4], plain[..4]);
    // Each letter of "two" doubles its distance from one fixed point,
    // which lies inside the word.
    let fixed = |i: usize| 2.0 * plain[i].x - moved[i].x;
    assert!((fixed(4) - fixed(5)).abs() < 1e-3);
    assert!((fixed(4) - fixed(6)).abs() < 1e-3);
    assert!(plain[4].x < fixed(4) && fixed(4) < plain[6].x + 20.0);
    // Vertically too, once the rise is taken off: the fixed point is
    // the line's middle, above the baseline.
    let fixed_y = 2.0 * plain[5].y - (moved[5].y + 10.0);
    assert!(fixed_y < plain[5].y && fixed_y > plain[5].y - 24.0);
    assert_eq!(moved[4].y, moved[6].y);
    assert_eq!(
        moved[5].transform,
        GlyphTransform::from_affine(kurbo::Affine::scale(2.0))
    );
}

#[test]
fn passive_selections_follow_fill_and_explicit_colour_can_be_cleared()
{
    let (mut world, text) = world_with(Text::new("ab"));
    let first = select(&mut world, text, "a");
    let second = select(&mut world, text, "b");
    world[text].selection_mut(first).opacity = 0.5;
    world[text].selection_mut(second).fill = Some(Color::WHITE);
    world[text].fill = ORANGE;
    world.update();
    let painted = glyphs(&world);
    assert_eq!(painted[0].color, ORANGE.with_alpha(0.5));
    assert_eq!(painted[1].color, Color::WHITE);
    world[text].selection_mut(second).fill = None;
    world.update();
    assert_eq!(glyphs(&world)[1].color, ORANGE);
}

#[test]
fn overlapping_selections_multiply_nest_and_take_the_latest_explicit_colour()
 {
    let (mut world, text) = world_with(Text::new("word"));
    let word = select(&mut world, text, "word");
    let letter = select(&mut world, text, "o");
    {
        let word = world[text].selection_mut(word);
        word.fill = Some(ORANGE);
        word.opacity = 0.5;
        word.transform.position = (100.0, 0.0).into();
    }
    {
        let letter = world[text].selection_mut(letter);
        letter.opacity = 0.5;
        letter.transform.scale = 2.0;
    }
    world.update();
    let plain = {
        let (world, _) = world_with(Text::new("word"));
        glyphs(&world)
    };
    let glyphs = glyphs(&world);
    // The letter has its own opacity and transform but inherits the word's fill.
    assert_eq!(glyphs[0].color, ORANGE.with_alpha(0.5));
    assert_eq!(glyphs[1].color, ORANGE.with_alpha(0.25));
    // The letter scales about its own centre, then moves with the word.
    assert!((glyphs[0].x - (plain[0].x + 100.0)).abs() < 1e-3);
    assert_eq!(
        glyphs[1].transform,
        GlyphTransform::from_affine(kurbo::Affine::scale(2.0))
    );
    let fixed = 2.0 * plain[1].x - (glyphs[1].x - 100.0);
    assert!(plain[1].x < fixed && fixed < plain[1].x + 20.0);
}

#[test]
fn only_explicit_fills_compete_on_partially_overlapping_ranges() {
    let (mut world, text) = world_with(Text::new("abcd"));
    let left = select(&mut world, text, "abc");
    let right = select(&mut world, text, "cd");
    let _passive = select(&mut world, text, "c");
    world[text].selection_mut(right).fill = Some(Color::BLACK);
    world[text].selection_mut(left).fill = Some(ORANGE);
    world.update();
    let painted = glyphs(&world);
    assert_eq!(painted[1].color, ORANGE);
    assert_eq!(painted[2].color, Color::BLACK);
    assert_eq!(painted[3].color, Color::BLACK);
}

#[test]
fn appending_disjoint_ranges_still_allows_duplicates_and_nested_queries()
 {
    let mut text = Text::new("abcd");
    let source = text.content.clone();
    let range = |r| TextRange::new(source.clone(), r).unwrap();
    let left = text.select(range(0..2));
    let right = text.select(range(2..4));
    text.selection_mut(left).fill = Some(ORANGE);
    assert_eq!(text.selection_fill(right), Some(&Color::WHITE));
    assert_eq!(text.select(range(0..2)), left);
    let inside = text.select(range(1..2));
    assert_eq!(text.selection_fill(inside), Some(&ORANGE));
    let partial = text.select(range(1..3));
    assert_eq!(text.selection_fill(partial), Some(&Color::WHITE));
    assert_eq!(text.select(range(2..4)), right);
    let empty = text.select(range(4..4));
    assert_eq!(text.select(range(4..4)), empty);
    assert_eq!(text.selection_fill(usize::MAX), None);
}

#[test]
fn selecting_a_range_again_returns_the_same_selection() {
    let (mut world, text) = world_with(Text::new("one one"));
    let first = select(&mut world, text, "one");
    assert_eq!(select(&mut world, text, "one"), first);
    let content = Arc::clone(&world[text].content);
    let second = world[text]
        .select(TextRange::find(content, "one", 1).unwrap());
    assert_ne!(second, first);
    assert_eq!(world[text].selections().len(), 2);
}

#[test]
fn the_outline_is_painted_behind_the_fill() {
    let (world, _) = world_with(
        Text::new("Hi").fill(ORANGE).stroke(Color::BLACK, 3.0),
    );
    let runs = runs(&world);
    let styles: Vec<_> =
        runs.iter().map(|(stroked, _)| *stroked).collect();
    assert_eq!(styles, [true, false]);
    assert!(runs[0].1.iter().all(|g| g.color == Color::BLACK));
    assert!(runs[1].1.iter().all(|g| g.color == ORANGE));
}

#[test]
fn every_runs_outline_is_behind_every_fill() {
    let (world, _) = world_with(
        Text::new("first\nsecond").stroke(Color::BLACK, 3.0),
    );
    let runs = runs(&world);
    assert!(
        runs.len() >= 4,
        "multiple layout runs exercise pass ordering"
    );
    let outlines =
        runs.iter().take_while(|(stroke, _)| *stroke).count();
    assert_eq!(runs.len(), outlines * 2);
    assert!(runs[outlines..].iter().all(|(stroke, _)| !stroke));
}

#[test]
fn font_edits_request_a_redraw_after_layout_is_updated() {
    let (mut world, _) = world_with(Text::new("Hello"));
    world.clear_changes();
    assert!(!world.is_changed());
    world.fonts_mut();
    world.update();
    assert!(
        world.is_changed(),
        "a host must redraw after font edits"
    );
    world.clear_changes();
    assert!(!world.is_changed());
}

#[test]
fn letters_and_words_select_every_part() {
    let (mut world, text) = world_with(Text::new("Make words"));
    let content = Arc::clone(&world[text].content);
    let letters: Vec<_> = TextRange::letters(&content)
        .map(|letter| world[text].select(letter))
        .collect();
    let words: Vec<_> = TextRange::words(&content)
        .map(|word| world[text].select(word))
        .collect();
    assert_eq!((letters.len(), words.len()), (10, 2));
    for &letter in &letters {
        world[text].selection_mut(letter).opacity = 0.0;
    }
    world.update();
    assert!(runs(&world).is_empty(), "every letter is hidden");
}
