//! `scenery_ui`'s frame: building a tree, a frame with no changes, the
//! changes a player and an editor make (a label's text, a colour, a
//! playing movie, a new window size), painting the window, finding the
//! node under a point, moving the pointer, and typing. Needs no window or
//! GPU.
//!
//! The tree is about the editor's size: a movie above a list of 100
//! rows, each a flex row of a label, a coloured swatch, a value and a
//! growing spacer, 503 nodes in all. Hit testing also has its worst case:
//! one parent with 10,000 children.
use std::hint::black_box;
use std::time::Duration;

use gungraun::{library_benchmark, library_benchmark_group, main};
use kurbo::{Affine, Point, Rect, Size, Vec2};
use peniko::Color;
use scenery_render::{DisplayList, Paint, RoundedBox, Sink};
use scenery_render_vello_cpu::{Area, Renderer};
use scenery_ui::scenery_text::{FIRA_SANS, FontSystem};
use scenery_ui::style::{
    Display, FlexDirection, FlexWrap, Overflow, Properties, Property,
    Style, Styled, Tailwind, Transition, ms, px, var,
};
use scenery_ui::ui_events::ScrollDelta;
use scenery_ui::ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId,
    PointerInfo, PointerScrollEvent, PointerState, PointerType,
    PointerUpdate,
};
use scenery_ui::{
    Div, Flags, Input, NodeBuilder, NodeId, PaintCx, ParentBuilder,
    RwSignal, Selector, TextEvent, Ui, Widget, WindowId, canvas,
    custom, div, each, surface, text, text_input,
};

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

/// The same rows, styled by a stylesheet.
mod css {
    scenery_ui::css!(
        "
        .row { display: flex; padding: 2px 8px; column-gap: 6px; }
        .swatch { width: 12px; height: 12px; background: #ff862f; }
        .value { font-variant-numeric: tabular-nums; }
        .spacer { flex-grow: 1; }
        .row:hover .swatch { background: white; }
        .chip {
            display: flex; align-items: center; gap: 4px;
            padding: 2px 8px; border: 1px solid #333842;
            border-radius: 6px; font-size: 12px; font-weight: 600;
            background: #202329;
        }
        .chip:hover { background: #2a2e36; }
        .chip:active { background: #16181d; }
        "
    );
}

fn classed_row(index: usize) -> Div {
    div()
        .class(css::row)
        .child(format!("Property {index}"))
        .child(div().class(css::swatch))
        .child(text(format!("{index}.00")).class(css::value))
        .child(div().class(css::spacer))
}

/// Rules that ask what is in a node, for the same rows.
mod has {
    scenery_ui::css!(
        "
        .holder:has(:hover) { background: #202329; }
        .searcher:has(.missing:hover) { background: #202329; }
        .missing { opacity: 0.5; }
        "
    );
}

/// A row that asks whether the pointer is in it.
fn holder_row(index: usize) -> Div {
    classed_row(index).class(has::holder)
}

/// A row that looks through all that is in it for what isn't there.
fn searcher_row(index: usize) -> Div {
    classed_row(index).class(has::searcher)
}

fn row(index: usize) -> Div {
    div()
        .display(Display::Flex)
        .padding((px(2.0), px(8.0)))
        .column_gap(px(6.0))
        .child(format!("Property {index}"))
        .child(
            div()
                .width(px(12.0))
                .height(px(12.0))
                .background(Color::from_rgb8(255, 134, 47)),
        )
        .child(text(format!("{index}.00")).tabular_nums())
        .child(div().flex_grow(1.0))
}

/// The tree, built and mounted but not yet framed.
fn mounted(row: fn(usize) -> Div) -> Editor {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    ui.set_style(root, |s| {
        s.display(Display::Flex)
            .flex_direction(FlexDirection::Column)
    });
    let screen = ui.mount(root, surface().flex_grow(1.0)).unwrap();
    let list =
        ui.mount(root, div().child((0..ROWS).map(row))).unwrap();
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
    framed_with(row)
}

fn framed_with(row: fn(usize) -> Div) -> Editor {
    let mut editor = mounted(row);
    editor.ui.frame(Duration::ZERO);
    editor
}

// Builds the tree and runs its first frame: layout, text, recordings.
#[library_benchmark]
#[bench::typed(row)]
#[bench::classed(classed_row)]
#[bench::holders(holder_row)]
fn build(row: fn(usize) -> Div) -> Editor {
    let mut editor = mounted(row);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

#[library_benchmark]
#[bench::idle(setup = framed)]
fn idle_frame(mut editor: Editor) -> Editor {
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

// A playing movie: its node damaged, nothing else.
#[library_benchmark]
#[bench::playing(setup = framed)]
fn movie_frame(mut editor: Editor) -> Editor {
    editor.ui.mark_dirty(editor.screen, Flags::PAINT);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

// A value label's text changing to another of the same width.
#[library_benchmark]
#[bench::value(setup = framed)]
fn text_frame(mut editor: Editor) -> Editor {
    editor.ui.set_text(editor.value, "1.25");
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// The tree with its swatch's opacity, and only that, moved by a
/// transition.
fn framed_fades() -> Editor {
    let mut editor = framed();
    let fades = Transition::new(Property::Opacity, ms(150.0));
    editor
        .ui
        .set_style(editor.swatch, |s| s.transition([fades]));
    editor.ui.frame(Duration::ZERO);
    editor
}

// A swatch's colour changing: paint only. And the same where a transition
// moves another property, and so none starts.
#[library_benchmark]
#[bench::swatch(setup = framed)]
#[bench::unmoved(setup = framed_fades)]
fn colour_frame(mut editor: Editor) -> Editor {
    editor
        .ui
        .set_style(editor.swatch, |s| s.background(Color::WHITE));
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// A frame into a transition of the first of 200 rows' swatch, 1,000
/// nodes in all, once `change` has changed it.
fn moving(change: fn(Style) -> Style) -> Editor {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let list =
        ui.mount(root, div().child((0..200).map(row))).unwrap();
    let first = ui.children(list).next().unwrap();
    let swatch = ui.children(first).nth(1).unwrap();
    ui.set_style(swatch, |s| {
        s.transition([Transition::new(Properties::ALL, ms(150.0))])
    });
    ui.frame(Duration::ZERO);
    ui.set_style(swatch, change);
    ui.frame(Duration::ZERO);
    ui.frame(REFRESH);
    Editor {
        ui: Box::new(ui),
        window,
        screen: list,
        value: swatch,
        swatch,
    }
}

// A frame in the middle of a transition: of a colour, which draws the
// node again; of its opacity, which doesn't; and of its width, which lays
// out what is around it.
#[library_benchmark]
#[bench::colour(moving(|s| s.background(Color::WHITE)))]
#[bench::opacity(moving(|s| s.opacity(0.0)))]
#[bench::width(moving(|s| s.width(px(40.0))))]
fn transition_frame(mut editor: Editor) -> Editor {
    editor.ui.frame(REFRESH * 2);
    black_box(editor)
}

/// The tree with its swatch styled by a class of its own with many
/// properties, and some set on it.
fn framed_chip() -> Editor {
    let mut editor = framed();
    let swatch = editor.swatch;
    editor.ui.set_class(swatch, css::chip, true);
    editor.ui.set_style(swatch, |s| {
        s.min_width(px(10.0)).max_width(px(80.0)).flex_shrink(0.0)
    });
    editor.ui.frame(Duration::ZERO);
    editor
}

// The same on a node with as much style as a button has.
#[library_benchmark]
#[bench::chip(setup = framed_chip)]
fn chip_frame(mut editor: Editor) -> Editor {
    editor
        .ui
        .set_style(editor.swatch, |s| s.background(Color::WHITE));
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// The tree with a variable set at its root that the swatch uses.
fn framed_accent() -> Editor {
    let mut editor = framed();
    let root = editor.ui.content(editor.window);
    let red = Color::from_rgb8(255, 0, 0);
    editor.ui.set_style(root, |s| s.set_var(var("accent"), red));
    editor
        .ui
        .set_style(editor.swatch, |s| s.background(var("accent")));
    editor.ui.frame(Duration::ZERO);
    editor
}

// A variable changing at the root that one node in it uses.
#[library_benchmark]
#[bench::accent(setup = framed_accent)]
fn variable_frame(mut editor: Editor) -> Editor {
    let root = editor.ui.content(editor.window);
    editor
        .ui
        .set_style(root, |s| s.set_var(var("accent"), Color::WHITE));
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// The names of a theme's variables.
const THEME: [&str; 24] = [
    "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9",
    "t10", "t11", "t12", "t13", "t14", "t15", "t16", "t17", "t18",
    "t19", "t20", "t21", "t22", "t23",
];

/// The tree with a theme at its root and a widget like a timeline's
/// playhead, which draws two shapes in the colours `colors` gives it.
fn framed_playhead(
    colors: fn(&mut PaintCx<'_>) -> [Color; 2],
) -> (Editor, NodeId) {
    let mut editor = framed();
    let root = editor.ui.content(editor.window);
    editor.ui.set_style(root, |s| {
        THEME.iter().fold(s, |s, name| {
            s.set_var(var(name), Color::from_rgb8(72, 222, 194))
        })
    });
    let playhead = canvas(move |cx, list| {
        let size = cx.size();
        let [played, head] = colors(cx);
        let mut fill = |rect: Rect, color: Color| {
            let paint = Paint {
                fill: Some(color.into()),
                stroke: None,
            };
            list.rect(
                Affine::IDENTITY,
                RoundedBox::sharp(rect),
                paint,
            );
        };
        fill(Rect::new(0.0, 0.0, 100.5, size.height), played);
        fill(Rect::new(99.5, 0.0, 101.5, size.height), head);
    })
    .width(px(600.0))
    .height(px(20.0))
    .flex_shrink(0.0);
    let id = editor.ui.mount(root, playhead).unwrap();
    editor.ui.frame(Duration::ZERO);
    let painted = editor.ui.rect(id).expect("it is placed");
    assert_eq!(painted.height(), 20.0, "or it paints nothing");
    (editor, id)
}

// A widget painted each frame, with its colours in Rust, in the text's
// colour, or from the theme's last two variables.
#[library_benchmark]
#[bench::constant(framed_playhead(|_| [Color::WHITE, Color::BLACK]))]
#[bench::text_color(framed_playhead(|cx| [cx.color(); 2]))]
#[bench::variables(framed_playhead(|cx| {
    ["t22", "t23"].map(|v| cx.color_var(var(v)).unwrap())
}))]
fn widget_frame((mut editor, id): (Editor, NodeId)) -> Editor {
    editor.ui.mark_dirty(id, Flags::PAINT);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// A timeline's track, played up to a line across it, in pixels.
struct Track(f64);

impl Track {
    fn line(&self, size: Size) -> Rect {
        Rect::new(self.0 - 1.0, 0.0, self.0 + 1.0, size.height)
    }
}

impl Widget for Track {
    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        let size = cx.size();
        let mut fill = |rect: Rect, color: Color| {
            let paint = Paint {
                fill: Some(color.into()),
                stroke: None,
            };
            list.rect(
                Affine::IDENTITY,
                RoundedBox::sharp(rect),
                paint,
            );
        };
        fill(size.to_rect(), Color::BLACK);
        // Clips on it, for there to be something under the line.
        for at in 0..100 {
            let x = f64::from(at) * 12.0;
            let y = f64::from(at % 5) * 12.0;
            fill(Rect::new(x, y, x + 40.0, y + 10.0), Color::WHITE);
        }
        fill(self.line(size), Color::from_rgb8(255, 0, 0));
    }
}

/// How a moved line is drawn again.
#[derive(Clone, Copy)]
enum Redraw {
    /// All of the track.
    Whole,
    /// Where the line was, and where it is.
    Lines,
    /// One area around both.
    Joined,
}

/// A window with a track in it, and what draws the window's pixels.
struct Playing {
    editor: Editor,
    track: NodeId,
    renderer: Box<Renderer>,
    pixels: Vec<u8>,
    redraw: Redraw,
}

impl Playing {
    /// Runs the frame and draws the pixels it changed, as a presenter
    /// does.
    fn show(&mut self) {
        let Editor { ui, window, .. } = &mut self.editor;
        ui.frame(Duration::ZERO);
        let damage = ui.damage(*window).rects();
        let areas: Vec<Rect> =
            damage.iter().map(|area| area.expand()).collect();
        self.renderer.reset();
        ui.paint_areas(
            *window,
            &areas,
            &mut *self.renderer,
            |_, _| {},
        );
        for area in areas {
            let area = Area {
                x: area.x0 as u16,
                y: area.y0 as u16,
                width: area.width() as u16,
                height: area.height() as u16,
            };
            let len =
                usize::from(area.width) * usize::from(area.height);
            let pixels = &mut self.pixels[..len * 4];
            self.renderer.render_area(Color::WHITE, area, pixels);
        }
    }
}

fn playing(redraw: Redraw) -> Playing {
    let mut editor = framed();
    let root = editor.ui.content(editor.window);
    let track = custom(Track(100.5))
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .width(px(1200.0))
        .height(px(60.0));
    let track = editor.ui.mount(root, track).unwrap();
    let (size, _) = editor.ui.viewport(editor.window);
    let (width, height) = (size.width as u16, size.height as u16);
    let mut playing = Playing {
        editor,
        track,
        renderer: Box::new(Renderer::new(width, height)),
        pixels: vec![0; usize::from(width) * usize::from(height) * 4],
        redraw,
    };
    playing.show();
    playing
}

// A playing timeline's frame, with its pixels: the line moves on, and all
// of the track or only the line is drawn again.
#[library_benchmark]
#[bench::whole(playing(Redraw::Whole))]
#[bench::lines(playing(Redraw::Lines))]
#[bench::joined(playing(Redraw::Joined))]
fn playhead_frame(mut playing: Playing) -> Playing {
    let to = 103.0;
    let ui = &mut playing.editor.ui;
    match playing.redraw {
        Redraw::Whole => {
            let track = ui.widget_mut::<Track>(playing.track);
            track.expect("it holds a track").0 = to;
        }
        Redraw::Lines => {
            ui.update_widget(
                playing.track,
                |track: &mut Track, size| {
                    let was = track.line(size);
                    track.0 = to;
                    [was, track.line(size)]
                },
            );
        }
        Redraw::Joined => {
            ui.update_widget(
                playing.track,
                |track: &mut Track, size| {
                    let was = track.line(size);
                    track.0 = to;
                    [was.union(track.line(size))]
                },
            );
        }
    }
    playing.show();
    black_box(playing)
}

/// The tree with its swatch's colour following a signal.
fn framed_signal() -> (Editor, RwSignal<Color>) {
    let mut editor = framed();
    let colour = RwSignal::new(Color::BLACK);
    let row = editor.ui.parent(editor.swatch).unwrap();
    editor.swatch = editor
        .ui
        .mount(
            row,
            div()
                .width(px(12.0))
                .height(px(12.0))
                .background(move || colour.get()),
        )
        .unwrap();
    editor.ui.frame(Duration::ZERO);
    (editor, colour)
}

// A signal changing that one property of one node follows.
#[library_benchmark]
#[bench::colour(setup = framed_signal)]
fn signal_frame(
    (mut editor, colour): (Editor, RwSignal<Color>),
) -> Editor {
    colour.set(Color::WHITE);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// A list of 1,000 rows that follows its items, and what one is selected.
struct List {
    ui: Box<Ui>,
    items: RwSignal<Vec<usize>>,
    selected: RwSignal<usize>,
}

fn framed_list() -> List {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let items = RwSignal::new((0..1_000).collect::<Vec<_>>());
    let selected = RwSignal::new(0);
    let selector = Selector::new(move || selected.get());
    let list = div().child(each(
        move || items.get(),
        |item| *item,
        move |item| {
            div()
                .class_if(
                    move || selector.is_selected(&item),
                    css::chip,
                )
                .child(format!("Item {item}"))
        },
    ));
    ui.mount(root, list).unwrap();
    ui.frame(Duration::ZERO);
    List {
        ui: Box::new(ui),
        items,
        selected,
    }
}

fn changed(change: fn(&List)) -> (List, fn(&List)) {
    (framed_list(), change)
}

// One row of 1,000 added, removed or moved, all of them replaced, and
// another selected.
#[library_benchmark]
#[bench::add(changed(|list| list.items.update(|all| all.insert(500, 1_000))))]
#[bench::remove(changed(|list| list.items.update(|all| drop(all.remove(500)))))]
#[bench::shift(changed(|list| list.items.update(|all| all.rotate_right(1))))]
#[bench::replace(changed(|list| list.items.set((1_000..2_000).collect())))]
#[bench::select(changed(|list| list.selected.set(500)))]
fn list_frame((mut list, change): (List, fn(&List))) -> List {
    change(&list);
    list.ui.frame(Duration::ZERO);
    black_box(list)
}

// The window resized: everything laid out and placed again.
#[library_benchmark]
#[bench::wider(setup = framed)]
fn resize_frame(mut editor: Editor) -> Editor {
    let window = editor.window;
    editor
        .ui
        .set_viewport(window, Size::new(1440.0, 900.0), 1.0);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// The tree with a labelled box among its rows, styled by `style`. It is
/// the editor's `swatch`.
fn framed_over(style: fn(Style) -> Style) -> Editor {
    framed_with_box(div().style(style(Style::new())).child("Over"))
}

/// The tree with an empty box over its rows, as a slider's thumb is.
fn framed_thumb() -> Editor {
    let thumb = div().absolute().width(px(12.0)).height(px(12.0));
    framed_with_box(thumb.left(px(4.0)))
}

fn framed_with_box(over: Div) -> Editor {
    let mut editor = framed();
    let row = editor.ui.parent(editor.swatch).unwrap();
    let list = editor.ui.parent(row).unwrap();
    editor.ui.set_style(list, Tailwind::relative);
    editor.swatch = editor.ui.mount(list, over).unwrap();
    editor.ui.frame(Duration::ZERO);
    editor
}

// One of 101 boxes moved or stretched: out of the flow, by its offset in
// the flow, and by its margin, which moves what follows it.
#[library_benchmark]
#[bench::absolute(framed_over(|s| s.absolute().left(px(4.0))), |s| s.left(px(8.0)))]
#[bench::thumb(framed_thumb(), |s| s.left(px(8.0)))]
#[bench::stretched(framed_over(|s| s.absolute().width(px(40.0))), |s| s.width(px(80.0)))]
#[bench::relative(framed_over(|s| s.relative().left(px(4.0))), |s| s.left(px(8.0)))]
#[bench::margin(framed_over(|s| s.margin_left(px(4.0))), |s| s.margin_left(px(8.0)))]
fn move_frame(
    mut editor: Editor,
    to: fn(Style) -> Style,
) -> Editor {
    editor.ui.set_style(editor.swatch, to);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

fn painted() -> (Editor, DisplayList) {
    let editor = framed();
    let mut list = DisplayList::new();
    editor.ui.paint(editor.window, &mut list, |_, _| {});
    list.clear();
    (editor, list)
}

// Assembling the window from every node's recording. Hands the UI back,
// so that dropping it doesn't count.
#[library_benchmark]
#[bench::window(setup = painted)]
fn paint(
    (editor, mut list): (Editor, DisplayList),
) -> (Editor, DisplayList) {
    editor.ui.paint(editor.window, &mut list, |_, _| {});
    black_box((editor, list))
}

/// 1,000 rows in a window that shows about 40 of them.
fn painted_long() -> (Editor, DisplayList) {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let list =
        ui.mount(root, div().child((0..1_000).map(row))).unwrap();
    ui.frame(Duration::ZERO);
    let mut list_of = DisplayList::new();
    ui.paint(window, &mut list_of, |_, _| {});
    list_of.clear();
    let editor = Editor {
        ui: Box::new(ui),
        window,
        screen: list,
        value: list,
        swatch: list,
    };
    (editor, list_of)
}

// Assembling a window most of whose nodes are out of view.
#[library_benchmark]
#[bench::rows(setup = painted_long)]
fn paint_long(
    (editor, mut list): (Editor, DisplayList),
) -> (Editor, DisplayList) {
    editor.ui.paint(editor.window, &mut list, |_, _| {});
    black_box((editor, list))
}

/// 1,000 rows in a list that fills the window and scrolls, scrolled
/// once so its content has a space of its own, with the pointer over it
/// and one notch of the wheel to come.
fn scrolling() -> (Editor, DisplayList, Input) {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let list = div()
        .height(px(800.0))
        .overflow(Overflow::Auto)
        .child((0..1_000).map(row));
    let list = ui.mount(root, list).unwrap();
    ui.frame(Duration::ZERO);
    ui.scroll_to(list, Vec2::new(0.0, 4_000.0));
    let over = pointer_at(Point::new(640.0, 400.0));
    ui.input(window, &over);
    ui.frame(Duration::ZERO);
    let mut painted = DisplayList::new();
    ui.paint(window, &mut painted, |_, _| {});
    painted.clear();
    let Input::Pointer(PointerEvent::Move(PointerUpdate {
        pointer,
        current,
        ..
    })) = over
    else {
        unreachable!("a move")
    };
    let notch =
        Input::Pointer(PointerEvent::Scroll(PointerScrollEvent {
            pointer,
            delta: ScrollDelta::LineDelta(0.0, -1.0),
            state: current,
        }));
    let editor = Editor {
        ui: Box::new(ui),
        window,
        screen: list,
        value: list,
        swatch: list,
    };
    (editor, painted, notch)
}

/// A display refresh at 60 Hz.
const REFRESH: Duration = Duration::from_nanos(16_666_667);

// One notch of the wheel over 1,000 rows, about 40 in view, until it
// first moves them: the event, the frame that starts its glide, the next,
// and painting the window.
#[library_benchmark]
#[bench::notch(setup = scrolling)]
fn scroll_frame(
    (mut editor, mut painted, notch): (Editor, DisplayList, Input),
) -> (Editor, DisplayList) {
    editor.ui.input(editor.window, &notch);
    editor.ui.frame(Duration::ZERO);
    editor.ui.frame(REFRESH);
    editor.ui.paint(editor.window, &mut painted, |_, _| {});
    black_box((editor, painted))
}

/// The same list, a frame into a notch's glide.
fn gliding() -> (Editor, DisplayList) {
    let (mut editor, mut painted, notch) = scrolling();
    editor.ui.input(editor.window, &notch);
    editor.ui.frame(Duration::ZERO);
    editor.ui.frame(REFRESH);
    editor.ui.paint(editor.window, &mut painted, |_, _| {});
    painted.clear();
    (editor, painted)
}

// A frame in the middle of a glide, of the 15 or so a notch takes, and
// painting the window.
#[library_benchmark]
#[bench::gliding(setup = gliding)]
fn glide_frame(
    (mut editor, mut painted): (Editor, DisplayList),
) -> (Editor, DisplayList) {
    editor.ui.frame(REFRESH * 2);
    editor.ui.paint(editor.window, &mut painted, |_, _| {});
    black_box((editor, painted))
}

// Frame work only. The other scroll benchmarks include a full paint.
fn over_thumb() -> (Editor, Input) {
    let (mut editor, _, _) = scrolling();
    editor.ui.scroll_to(editor.screen, Vec2::ZERO);
    editor.ui.frame(Duration::ZERO);
    editor.ui.frame(Duration::from_millis(100));
    editor.ui.frame(Duration::from_secs(2));
    let input = pointer_at(Point::new(1274.0, 8.0));
    (editor, input)
}

#[library_benchmark]
#[bench::enter(setup=over_thumb)]
fn scrollbar_hover((mut editor, input): (Editor, Input)) -> Editor {
    editor.ui.input(editor.window, &input);
    editor.ui.frame(Duration::from_secs(2));
    black_box(editor)
}

fn fading_bar() -> Editor {
    let (mut editor, _, _) = scrolling();
    editor.ui.frame(Duration::from_millis(100));
    editor.ui.frame(Duration::from_millis(900));
    editor
}

#[library_benchmark]
#[bench::middle(setup=fading_bar)]
fn scrollbar_fade(mut editor: Editor) -> Editor {
    editor.ui.frame(Duration::from_millis(1000));
    black_box(editor)
}

/// The middle of `id`.
fn middle(editor: &Editor, id: NodeId) -> Point {
    editor.ui.rect(id).unwrap().center()
}

// The node under a point: a value label, 3 levels down.
#[library_benchmark]
#[bench::value(setup = framed)]
fn hit_editor(editor: Editor) -> Editor {
    let point = middle(&editor, editor.value);
    let hit = editor.ui.hit_test(editor.window, point);
    assert_eq!(black_box(hit), Some(editor.value));
    editor
}

/// A window of 10,000 boxes in one parent, and the first of them.
fn wide() -> Editor {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let dot = || div().width(px(8.0)).height(px(8.0));
    let field = ui
        .mount(
            root,
            div()
                .display(Display::Flex)
                .flex_wrap(FlexWrap::Wrap)
                .child((0..10_000).map(|_| dot())),
        )
        .unwrap();
    ui.frame(Duration::ZERO);
    let first = ui.children(field).next().unwrap();
    Editor {
        ui: Box::new(ui),
        window,
        screen: field,
        value: first,
        swatch: first,
    }
}

// The first of 10,000 children: the last to be looked at.
#[library_benchmark]
#[bench::first(setup = wide)]
fn hit_wide(editor: Editor) -> Editor {
    let point = middle(&editor, editor.value);
    let hit = editor.ui.hit_test(editor.window, point);
    assert_eq!(black_box(hit), Some(editor.value));
    editor
}

fn pointer_at(point: Point) -> Input {
    let mut current = PointerState::default();
    current.position.x = point.x;
    current.position.y = point.y;
    Input::Pointer(PointerEvent::Move(PointerUpdate {
        pointer: PointerInfo {
            pointer_id: Some(PointerId::PRIMARY),
            persistent_device_id: None,
            pointer_type: PointerType::Mouse,
        },
        current,
        coalesced: Vec::new(),
        predicted: Vec::new(),
    }))
}

/// The pointer over the first row's swatch, and its next position.
fn hovering(next: impl Fn(&Editor) -> Point) -> (Editor, Input) {
    hovering_in(framed(), next)
}

fn hovering_in(
    mut editor: Editor,
    next: impl Fn(&Editor) -> Point,
) -> (Editor, Input) {
    let at = pointer_at(middle(&editor, editor.swatch));
    editor.ui.input(editor.window, &at);
    editor.ui.frame(Duration::ZERO);
    let next = pointer_at(next(&editor));
    (editor, next)
}

fn within() -> (Editor, Input) {
    hovering(|e| middle(e, e.swatch) + (1.0, 1.0))
}

fn across() -> (Editor, Input) {
    hovering(|e| middle(e, e.value))
}

/// Onto the next of the rows a stylesheet styles, where a rule colours
/// the swatch in the row under the pointer.
fn onto_row(row: fn(usize) -> Div) -> (Editor, Input) {
    hovering_in(framed_with(row), |e| {
        let rect = e.ui.rect(e.swatch).unwrap();
        rect.center() + (0.0, 1.5 * rect.height() + 4.0)
    })
}

// The pointer moving inside one node, and from one to its sibling, with
// the frame after it.
#[library_benchmark]
#[bench::within(setup = within)]
#[bench::across(setup = across)]
#[bench::onto_row(onto_row(classed_row))]
#[bench::onto_holder(onto_row(holder_row))]
#[bench::onto_searcher(onto_row(searcher_row))]
fn pointer_move((mut editor, input): (Editor, Input)) -> Editor {
    editor.ui.input(editor.window, &input);
    editor.ui.frame(Duration::ZERO);
    black_box(editor)
}

/// 90 letters, on two lines of a field 400 wide.
const PARAGRAPH: &str = "The quick brown fox jumps over the lazy dog, \
     then sleeps until the evening under an old tree. ";

/// A field with the keyboard in a window of its own, and what comes next.
struct Typing {
    ui: Box<Ui>,
    window: WindowId,
    field: NodeId,
    next: Input,
    painted: DisplayList,
}

impl Typing {
    /// What the host does once a frame is due: runs it, and paints what
    /// it changed.
    fn show(&mut self, now: Duration) {
        self.ui.frame(now);
        let areas = self.ui.damage(self.window).rects().to_vec();
        let painted = &mut self.painted;
        self.ui.paint_areas(self.window, &areas, painted, |_, _| {});
    }
}

/// A field of `value` that a letter was just typed at the end of the first
/// paragraph of, and another is to be.
fn typing(value: &str) -> Typing {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let field = match value.contains(PARAGRAPH) {
        true => text_input().multiline().height(px(300.0)),
        false => text_input(),
    };
    let field =
        ui.mount(root, field.width(px(400.0)).value(value)).unwrap();
    ui.frame(Duration::ZERO);
    // At the end of what is on the first two lines.
    let at = Point::new(380.0, ui.rect(field).unwrap().y1.min(30.0));
    let at = at - Vec2::new(0.0, 1.0);
    ui.input(window, &pressed(true, at));
    ui.input(window, &pressed(false, at));
    assert_eq!(ui.focused(window), Some(field));
    let next = Input::Text(TextEvent::Insert("a".into()));
    ui.input(window, &next);
    let mut typing = Typing {
        ui: Box::new(ui),
        window,
        field,
        next,
        painted: DisplayList::new(),
    };
    typing.show(Duration::ZERO);
    typing.painted.clear();
    typing
}

fn pressed(down: bool, at: Point) -> Input {
    let Input::Pointer(PointerEvent::Move(PointerUpdate {
        pointer,
        mut current,
        ..
    })) = pointer_at(at)
    else {
        unreachable!("a move")
    };
    current.count = 1;
    let event = PointerButtonEvent {
        button: Some(PointerButton::Primary),
        pointer,
        state: current,
    };
    Input::Pointer(match down {
        true => PointerEvent::Down(event),
        false => PointerEvent::Up(event),
    })
}

fn paragraphs(count: usize) -> Typing {
    typing(&vec![PARAGRAPH; count].join("\n"))
}

// A letter typed, and shown: in a short field, in a paragraph, and in the
// same one with 999 more below it.
#[library_benchmark]
#[bench::short(typing("Twenty-two letters, ok"))]
#[bench::alone(paragraphs(1))]
#[bench::long(paragraphs(1_000))]
fn type_frame(mut typing: Typing) -> Typing {
    typing.ui.input(typing.window, &typing.next);
    typing.show(Duration::ZERO);
    black_box(typing)
}

// The caret going, as it blinks.
#[library_benchmark]
#[bench::short(typing("Twenty-two letters, ok"))]
#[bench::long(paragraphs(1_000))]
fn blink_frame(mut typing: Typing) -> Typing {
    typing.show(Duration::from_millis(500));
    black_box(typing)
}

/// Text being selected by the pointer, which is to move on a few letters.
fn selecting(count: usize) -> Typing {
    let mut typing = paragraphs(count);
    let ui = &mut typing.ui;
    ui.input(typing.window, &pressed(true, Point::new(20.0, 10.0)));
    ui.input(typing.window, &pointer_at(Point::new(200.0, 10.0)));
    typing.show(Duration::ZERO);
    typing.painted.clear();
    typing.next = pointer_at(Point::new(230.0, 10.0));
    typing
}

// A selection dragged a few letters further.
#[library_benchmark]
#[bench::alone(selecting(1))]
#[bench::long(selecting(1_000))]
fn select_frame(mut typing: Typing) -> Typing {
    typing.ui.input(typing.window, &typing.next);
    typing.show(Duration::ZERO);
    black_box(typing)
}

/// A page of 1,000 texts, 40 in view, being selected from the first to one
/// further down, which the pointer is to move on from, `by` pixels down.
fn selecting_page(by: f64) -> Typing {
    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(1280.0, 800.0), 1.0);
    let root = ui.content(window);
    let page = div().child(
        (0..1_000)
            .map(|_| {
                div()
                    .height(px(20.0))
                    .child(text("A label of some words"))
            })
            .collect::<Vec<_>>(),
    );
    let field = ui.mount(root, page).unwrap();
    ui.frame(Duration::ZERO);
    ui.input(window, &pressed(true, Point::new(1.0, 10.0)));
    ui.input(window, &pointer_at(Point::new(50.0, 610.0)));
    let mut typing = Typing {
        ui: Box::new(ui),
        window,
        field,
        next: pointer_at(Point::new(70.0, 610.0 + by)),
        painted: DisplayList::new(),
    };
    typing.show(Duration::ZERO);
    typing.painted.clear();
    typing
}

// A selection across a page dragged on: in the same text, and to the next.
#[library_benchmark]
#[bench::same(selecting_page(0.0))]
#[bench::next(selecting_page(20.0))]
fn select_page_frame(mut typing: Typing) -> Typing {
    typing.ui.input(typing.window, &typing.next);
    typing.show(Duration::ZERO);
    black_box(typing)
}

// What the text of a node costs to change is `text_frame`; this is a whole
// field's, as a program sets it.
#[library_benchmark]
#[bench::short(typing("Twenty-two letters, ok"))]
fn set_value_frame(mut typing: Typing) -> Typing {
    typing.ui.set_value(typing.field, "Another twenty letters");
    typing.show(Duration::ZERO);
    black_box(typing)
}

library_benchmark_group!(
    name = ui;
    benchmarks = build, idle_frame, movie_frame, text_frame,
        colour_frame, chip_frame, variable_frame, widget_frame,
        playhead_frame,
        signal_frame, transition_frame, list_frame, resize_frame, move_frame, paint, paint_long,
        scroll_frame, glide_frame, scrollbar_hover, scrollbar_fade,
        hit_editor, hit_wide, pointer_move,
        type_frame, blink_frame, select_frame, select_page_frame,
        set_value_frame
);
main!(library_benchmark_groups = ui);
