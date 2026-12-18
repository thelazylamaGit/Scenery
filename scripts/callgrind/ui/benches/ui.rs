//! `scenery_ui`'s frame: building a tree, a frame with no changes, the
//! changes a player and an editor make (a label's text, a colour, a
//! playing movie, a new window size), and painting the window. Needs no
//! window or GPU.
//!
//! The tree is about the editor's size: a movie above a list of 100
//! rows, each a flex row of a label, a coloured swatch, a value and a
//! growing spacer, 503 nodes in all.
use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::Size;
use peniko::Color;
use scenery_render::DisplayList;
use scenery_ui::style::{Dimension, Display, Edges, FlexDirection};
use scenery_ui::{Flags, NodeId, Ui, WindowId, movie, text, view};

const ROWS: usize = 100;

/// The UI, its window, its movie, and the first row's value label.
///
/// The UI is boxed so that passing an `Editor` in and out of a benchmark
/// copies a pointer, not the whole `Ui`, which would count against each
/// case.
struct Editor {
    ui: Box<Ui>,
    window: WindowId,
    screen: NodeId,
    value: NodeId,
    swatch: NodeId,
}

fn row(index: usize) -> scenery_ui::View {
    view()
        .style(|s| {
            s.display = Display::Flex;
            s.padding = Edges::symmetric(2.0, 8.0);
            s.column_gap = 6.0;
        })
        .child(format!("Property {index}"))
        .child(view().style(|s| {
            s.width = Dimension::Px(12.0);
            s.height = Dimension::Px(12.0);
            s.background = Some(Color::from_rgb8(255, 134, 47));
        }))
        .child(text(format!("{index}.00")).text_style(|t| {
            t.tabular_nums = true;
        }))
        .child(view().style(|s| s.flex_grow = 1.0))
}

/// The tree, built and mounted but not yet framed.
fn mounted() -> Editor {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    ui.set_style(root, |s| {
        s.display = Display::Flex;
        s.flex_direction = FlexDirection::Column;
    });
    let screen = ui
        .mount(root, movie().style(|s| s.flex_grow = 1.0))
        .unwrap();
    let list =
        ui.mount(root, view().children((0..ROWS).map(row))).unwrap();
    let first = ui.children(list).next().unwrap();
    let swatch = ui.children(first).nth(1).unwrap();
    let value = ui.children(first).nth(2).unwrap();
    Editor {
        ui: Box::new(ui),
        window,
        screen,
        value,
        swatch,
    }
}

/// The tree after its first frame.
fn framed() -> Editor {
    let mut editor = mounted();
    editor.ui.frame();
    editor
}

// Builds the tree and runs its first frame: layout, text, recordings.
#[library_benchmark]
fn build() -> Editor {
    let mut editor = mounted();
    editor.ui.frame();
    black_box(editor)
}

#[library_benchmark]
#[bench::idle(setup = framed)]
fn idle_frame(mut editor: Editor) -> Editor {
    editor.ui.frame();
    black_box(editor)
}

// A playing movie: its node damaged, nothing else.
#[library_benchmark]
#[bench::playing(setup = framed)]
fn movie_frame(mut editor: Editor) -> Editor {
    editor.ui.mark_dirty(editor.screen, Flags::PAINT);
    editor.ui.frame();
    black_box(editor)
}

// A value label's text changing to another of the same width.
#[library_benchmark]
#[bench::value(setup = framed)]
fn text_frame(mut editor: Editor) -> Editor {
    editor.ui.set_text(editor.value, "1.25");
    editor.ui.frame();
    black_box(editor)
}

// A swatch's colour changing: paint only.
#[library_benchmark]
#[bench::swatch(setup = framed)]
fn colour_frame(mut editor: Editor) -> Editor {
    editor.ui.set_style(editor.swatch, |s| {
        s.background = Some(Color::WHITE)
    });
    editor.ui.frame();
    black_box(editor)
}

// The window resized: everything laid out and placed again.
#[library_benchmark]
#[bench::wider(setup = framed)]
fn resize_frame(mut editor: Editor) -> Editor {
    let window = editor.window;
    editor
        .ui
        .set_viewport(window, Size::new(1440.0, 900.0), 1.0);
    editor.ui.frame();
    black_box(editor)
}

fn painted() -> (Editor, DisplayList) {
    let editor = framed();
    let mut list = DisplayList::new();
    editor.ui.paint(editor.window, &mut list, |_, _| {});
    list.clear();
    (editor, list)
}

// Assembling the window from every node's recording.
#[library_benchmark]
#[bench::window(setup = painted)]
fn paint((editor, mut list): (Editor, DisplayList)) -> DisplayList {
    editor.ui.paint(editor.window, &mut list, |_, _| {});
    black_box(list)
}

library_benchmark_group!(
    name = ui;
    benchmarks = build, idle_frame, movie_frame, text_frame,
        colour_frame, resize_frame, paint
);
main!(library_benchmark_groups = ui);
