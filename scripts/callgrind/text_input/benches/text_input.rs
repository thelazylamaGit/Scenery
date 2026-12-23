//! What typing one letter costs, for the ways an editable text could be
//! kept: the text and its layout alone, then a whole `Ui` frame with one
//! text node or a node for each paragraph. The prototypes are in `src`.
//!
//! Every case has typed a letter before, so scratch space and font caches
//! are warm. Run it on the working tree alone, with the crates
//! `scenery_ui`'s manifest reaches:
//!
//! ```sh
//! ab.sh text-input - scripts/callgrind/text_input scenery_text \
//!     scenery_ui scenery_ui_style scenery_ui_macros scenery_render \
//!     scenery_render_vello_cpu scenery_render_vello_common
//! ```
use std::hint::black_box;
use std::time::Duration;

use callgrind_text_input::{
    Editor, FirstInline, Fonts, Listed, Paragraphs, SHORT, WIDTH,
    long, plain, whole,
};
use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::Size;
use parley::editing::PlainEditor;
use scenery_text::{FontSystem, PreparedText};
use scenery_ui::style::{Overflow, Styled, px};
use scenery_ui::{
    Available, Flags, MeasureCx, NodeId, Ui, Widget, custom, div,
};

/// A short field's text, or `paragraphs` of them, and what it wraps to.
fn content(paragraphs: usize) -> (String, Option<f32>) {
    match paragraphs {
        1 => (SHORT.to_owned(), None),
        _ => (long(paragraphs), Some(WIDTH)),
    }
}

/// Where typing goes: the end of the middle paragraph.
fn middle(text: &str) -> usize {
    let breaks: Vec<usize> =
        text.match_indices('\n').map(|(at, _)| at).collect();
    breaks.get(breaks.len() / 2).copied().unwrap_or(text.len())
}

type Kept<P> = Box<(Fonts, Editor<P>)>;

fn kept<P: Paragraphs>(paragraphs: usize) -> Kept<P> {
    let (text, width) = content(paragraphs);
    let mut fonts = Fonts::default();
    let mut editor = Editor::<P>::new(&text, width);
    editor.lay_out_all(&mut fonts);
    editor.caret = middle(&text);
    let touched = editor.insert("s");
    editor.lay_out(&mut fonts, touched);
    Box::new((fonts, editor))
}

fn type_in<P: Paragraphs>(kept: &mut Kept<P>) {
    let (fonts, editor) = &mut **kept;
    let touched = editor.insert("t");
    black_box(editor.lay_out(fonts, touched));
}

#[library_benchmark]
#[bench::short(kept(1))]
#[bench::paragraphs_100(kept(100))]
#[bench::paragraphs_1000(kept(1_000))]
fn listed(mut kept: Kept<Listed>) -> Kept<Listed> {
    type_in(&mut kept);
    kept
}

#[library_benchmark]
#[bench::short(kept(1))]
#[bench::paragraphs_100(kept(100))]
#[bench::paragraphs_1000(kept(1_000))]
fn first_inline(mut kept: Kept<FirstInline>) -> Kept<FirstInline> {
    type_in(&mut kept);
    kept
}

// The model alone: no layout.
#[library_benchmark]
#[bench::short(kept(1))]
#[bench::paragraphs_1000(kept(1_000))]
fn listed_model(mut kept: Kept<Listed>) -> Kept<Listed> {
    black_box(kept.1.insert("t"));
    kept
}

#[library_benchmark]
#[bench::short(kept(1))]
#[bench::paragraphs_1000(kept(1_000))]
fn first_inline_model(
    mut kept: Kept<FirstInline>,
) -> Kept<FirstInline> {
    black_box(kept.1.insert("t"));
    kept
}

type Plain = Box<(Fonts, PlainEditor<()>)>;

fn plain_editor(paragraphs: usize) -> Plain {
    let (text, width) = content(paragraphs);
    let mut all = Box::new((Fonts::default(), plain(&text, width)));
    let (Fonts { fonts, layouts }, editor) = &mut *all;
    let mut driver = editor.driver(fonts, layouts);
    driver.move_to_byte(middle(&text));
    driver.insert_or_replace_selection("s");
    all
}

#[library_benchmark]
#[bench::short(plain_editor(1))]
#[bench::paragraphs_100(plain_editor(100))]
fn parley_editor(mut all: Plain) -> Plain {
    let (Fonts { fonts, layouts }, editor) = &mut *all;
    editor
        .driver(fonts, layouts)
        .insert_or_replace_selection("t");
    black_box(editor.cursor_geometry(1.0));
    all
}

type Whole =
    Box<(FontSystem, String, usize, Option<f32>, PreparedText)>;

fn whole_string(paragraphs: usize) -> Whole {
    let (text, width) = content(paragraphs);
    let at = middle(&text);
    let mut fonts = FontSystem::default();
    let laid_out = whole(&mut fonts, &text, width);
    Box::new((fonts, text, at, width, laid_out))
}

// One string, laid out as a `Text` node's is: no caret, no undo.
#[library_benchmark]
#[bench::short(whole_string(1))]
#[bench::paragraphs_100(whole_string(100))]
fn scenery_text_whole(mut all: Whole) -> Whole {
    let (fonts, text, at, width, laid_out) = &mut *all;
    text.insert(*at, 't');
    *laid_out = whole(fonts, text, *width);
    all
}

/// A `Ui`, and the node typed into with its text once typed.
type Field = Box<(Ui, NodeId, String)>;

fn field(texts: &[String], typed_in: usize) -> Field {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let field = div()
        .width(px(f64::from(WIDTH)))
        .height(px(300.0))
        .overflow(Overflow::Auto)
        .children(texts.iter().cloned());
    let field = ui.mount(root, field).unwrap();
    ui.frame(Duration::ZERO);
    let node = ui.children(field).nth(typed_in).unwrap();
    let mut text = texts[typed_in].clone();
    let at = middle(&text);
    text.insert(at, 's');
    ui.set_text(node, text.clone());
    ui.frame(Duration::ZERO);
    text.insert(at, 't');
    Box::new((ui, node, text))
}

fn one_node(paragraphs: usize) -> Field {
    field(&[content(paragraphs).0], 0)
}

fn node_each(paragraphs: usize) -> Field {
    let texts: Vec<String> = content(paragraphs)
        .0
        .split('\n')
        .map(str::to_owned)
        .collect();
    field(&texts, paragraphs / 2)
}

// A text node set to what was typed, and the frame, with today's nodes.
#[library_benchmark]
#[bench::short(one_node(1))]
#[bench::one_node_100(one_node(100))]
#[bench::node_each_100(node_each(100))]
#[bench::node_each_1000(node_each(1_000))]
fn ui_frame(mut field: Field) -> Field {
    let (ui, node, text) = &mut *field;
    ui.set_text(*node, std::mem::take(text));
    ui.frame(Duration::ZERO);
    field
}

/// One node that keeps its paragraphs itself. It records nothing, as its
/// text is to be drawn while the window is painted, only what shows.
struct Leaf(Kept<Listed>);

impl Widget for Leaf {
    fn measure(
        &mut self,
        _: &mut MeasureCx<'_>,
        _: Available,
    ) -> Size {
        let paragraphs = &self.0.1.paragraphs;
        let height: f32 = (0..paragraphs.len())
            .map(|at| {
                let layout = paragraphs.get(at).layout.as_ref();
                layout.unwrap().height()
            })
            .sum();
        Size::new(f64::from(WIDTH), f64::from(height))
    }
}

fn leaf(paragraphs: usize) -> Box<(Ui, NodeId)> {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let field = div()
        .width(px(f64::from(WIDTH)))
        .height(px(300.0))
        .overflow(Overflow::Auto)
        .child(custom(Leaf(kept(paragraphs))));
    let field = ui.mount(root, field).unwrap();
    ui.frame(Duration::ZERO);
    let node = ui.children(field).next().unwrap();
    let mut all = Box::new((ui, node));
    type_in_leaf(&mut all);
    all
}

fn type_in_leaf(all: &mut Box<(Ui, NodeId)>) {
    let (ui, node) = &mut **all;
    type_in(&mut ui.widget_mut::<Leaf>(*node).unwrap().0);
    ui.mark_dirty(*node, Flags::LAYOUT | Flags::PAINT);
    ui.frame(Duration::ZERO);
}

#[library_benchmark]
#[bench::short(leaf(1))]
#[bench::paragraphs_100(leaf(100))]
#[bench::paragraphs_1000(leaf(1_000))]
fn ui_leaf_frame(mut all: Box<(Ui, NodeId)>) -> Box<(Ui, NodeId)> {
    type_in_leaf(&mut all);
    all
}

// A paragraph of 90 letters broken to another width, keeping its shapes.
#[library_benchmark]
#[bench::paragraph(kept(100))]
fn wrap_again(mut kept: Kept<Listed>) -> Kept<Listed> {
    let paragraph = kept.1.paragraphs.get_mut(50);
    let layout = paragraph.layout.as_mut().unwrap();
    layout.break_all_lines(Some(WIDTH * 0.75));
    kept
}

library_benchmark_group!(
    name = typing;
    benchmarks = listed, first_inline, listed_model, first_inline_model,
        parley_editor, scenery_text_whole, ui_frame, ui_leaf_frame,
        wrap_again
);
main!(library_benchmark_groups = typing);
