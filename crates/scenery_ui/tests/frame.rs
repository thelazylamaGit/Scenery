//! A frame's passes through the public API: layout, places, recordings,
//! damage and painting a window.

use kurbo::{Affine, Point, Rect, Size};
use peniko::Color;
use scenery_render::{DisplayList, Item, Paint, RoundedBox, Sink};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, Display, FlexDirection, Overflow, Styled, Tailwind,
    WhiteSpace, pct, px,
};
use scenery_ui::{
    Available, Flags, MeasureCx, PaintCx, ParentBuilder, Space, Ui,
    Widget, canvas, custom, div, surface, text,
};

const RED: Color = Color::from_rgb8(255, 0, 0);

fn sized(width: f64, height: f64) -> scenery_ui::Div {
    div().width(px(width)).height(px(height))
}

fn row() -> scenery_ui::Div {
    div().display(Display::Flex)
}

fn rects(list: &DisplayList) -> Vec<(Affine, Rect)> {
    list.items()
        .filter_map(|item| match item {
            Item::Rect {
                transform, shape, ..
            } => Some((transform, shape.rect())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_root_fills_the_window() {
    let mut h = Harness::new();
    h.resize(Size::new(300.0, 200.0));
    h.frame();
    assert_eq!(h.rect(h.root()), Rect::new(0.0, 0.0, 300.0, 200.0));
}

#[test]
fn a_row_places_items_after_padding_with_gaps() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .padding(px(4.0))
            .column_gap(px(2.0))
            .child(sized(10.0, 8.0))
            .child(sized(20.0, 8.0))
            .child(sized(5.0, 8.0)),
    );
    h.frame();
    let items: Vec<Rect> =
        h.ui().children(bar).map(|id| h.rect(id)).collect();
    assert_eq!(
        items,
        [
            Rect::new(4.0, 4.0, 14.0, 12.0),
            Rect::new(16.0, 4.0, 36.0, 12.0),
            Rect::new(38.0, 4.0, 43.0, 12.0),
        ]
    );
    // A block-level row is as wide as the window, as tall as its items.
    assert_eq!(h.rect(bar), Rect::new(0.0, 0.0, 800.0, 16.0));
}

#[test]
fn a_growing_item_takes_the_spare_space() {
    let mut h = Harness::new();
    h.resize(Size::new(100.0, 50.0));
    let bar = h.mount(
        row()
            .child(sized(10.0, 8.0))
            .child(div().flex_grow(1.0))
            .child(sized(10.0, 8.0)),
    );
    h.frame();
    let middle = h.ui().children(bar).nth(1).unwrap();
    let last = h.ui().children(bar).nth(2).unwrap();
    assert_eq!(h.rect(middle), Rect::new(10.0, 0.0, 90.0, 8.0));
    assert_eq!(h.rect(last).x0, 90.0);
}

#[test]
fn blocks_stack_and_text_wraps_to_its_box() {
    let mut h = Harness::new();
    let column = h.mount(
        div()
            .width(px(60.0))
            .child("Play from the start of the movie")
            .child(text("End").white_space(WhiteSpace::NoWrap)),
    );
    h.frame();
    let wrapped = h.ui().children(column).next().unwrap();
    let last = h.ui().children(column).nth(1).unwrap();
    let (a, b) = (h.rect(wrapped), h.rect(last));
    assert_eq!(
        a.width(),
        60.0,
        "a block fills its container's width"
    );
    assert!(a.height() > 40.0, "wrapped onto several lines: {a:?}");
    assert_eq!(b.y0, a.y1, "stacked");

    // Wider, the same text takes one line.
    h.ui_mut().set_style(column, |s| s.width(px(600.0)));
    h.frame();
    assert!(h.rect(wrapped).height() < 25.0);
}

#[test]
fn a_frame_with_no_changes_does_nothing() {
    let mut h = Harness::new();
    h.mount(row().child("Play").child(sized(10.0, 10.0)));
    h.frame();
    assert!(!h.ui().damage(h.window()).is_empty(), "first frame");
    let before = format!("{:?}", h.paint());
    h.frame();
    assert!(h.ui().damage(h.window()).is_empty());
    assert_eq!(format!("{:?}", h.paint()), before);
    let root = h.root();
    assert_eq!(h.ui().flags(root), Some(Flags::NONE));
}

#[test]
fn a_colour_change_damages_only_its_box() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .child(sized(10.0, 10.0).background(RED))
            .child(sized(10.0, 10.0).background(RED)),
    );
    h.frame();
    let second = h.ui().children(bar).nth(1).unwrap();
    h.ui_mut().set_style(second, |s| s.background(Color::WHITE));
    h.frame();
    let damage = h.ui().damage(h.window());
    assert_eq!(damage.rects(), [Rect::new(10.0, 0.0, 20.0, 10.0)]);
}

#[test]
fn moved_nodes_damage_where_they_were_and_are() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .child(sized(10.0, 10.0))
            .child(sized(10.0, 10.0).background(RED)),
    );
    h.frame();
    let first = h.ui().children(bar).next().unwrap();
    // The first grows, pushing the painted second right.
    h.ui_mut().set_style(first, |s| s.width(px(30.0)));
    h.frame();
    let damage = h.ui().damage(h.window());
    assert_eq!(
        damage.bounds(),
        Some(Rect::new(10.0, 0.0, 40.0, 10.0))
    );
}

#[test]
fn removing_a_node_damages_its_old_place() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .child(sized(10.0, 10.0).background(RED))
            .child(sized(10.0, 10.0)),
    );
    h.frame();
    let first = h.ui().children(bar).next().unwrap();
    h.ui_mut().remove(first).unwrap();
    h.frame();
    // The empty second moves into the gap, drawing nothing.
    let damage = h.ui().damage(h.window());
    assert_eq!(damage.rects(), [Rect::new(0.0, 0.0, 10.0, 10.0)]);
    let second = h.ui().children(bar).next().unwrap();
    assert_eq!(h.rect(second).x0, 0.0);
}

#[test]
fn text_changes_measure_again() {
    let mut h = Harness::new();
    let bar = h.mount(row().child("1").child(sized(10.0, 10.0)));
    h.frame();
    let label = h.ui().children(bar).next().unwrap();
    let after = h.ui().children(bar).nth(1).unwrap();
    let narrow = h.rect(label).width();
    h.ui_mut().set_text(label, "1000000");
    h.frame();
    let wide = h.rect(label).width();
    assert!(wide > narrow * 3.0, "{narrow} {wide}");
    assert_eq!(h.rect(after).x0, wide);
    assert!(!h.ui().damage(h.window()).is_empty());
}

#[test]
fn text_paints_glyphs_at_its_content_box() {
    let mut h = Harness::new();
    let label =
        h.mount(text("Hi").padding((px(3.0), px(5.0))).color(RED));
    h.frame();
    let list = h.paint();
    let Some(Item::Glyphs { run, glyphs }) = list.get(0) else {
        panic!("{list:?}")
    };
    assert_eq!(run.transform, Affine::translate((5.0, 3.0)));
    assert_eq!(glyphs.len(), 2);
    assert!(glyphs.iter().all(|g| g.color == RED));
    assert_eq!(h.rect(label).y0, 0.0);
}

#[test]
fn display_none_takes_no_space_and_draws_nothing() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .child(
                sized(10.0, 10.0)
                    .display(Display::None)
                    .background(RED),
            )
            .child(sized(10.0, 10.0)),
    );
    h.frame();
    let second = h.ui().children(bar).nth(1).unwrap();
    assert_eq!(h.rect(second).x0, 0.0);
    assert!(h.paint().is_empty());
}

#[test]
fn overflow_hidden_clips_the_children() {
    let mut h = Harness::new();
    h.mount(
        sized(20.0, 20.0)
            .overflow(Overflow::Hidden)
            .child(sized(50.0, 50.0).background(RED)),
    );
    h.frame();
    let list = h.paint();
    let kinds: Vec<_> = list
        .items()
        .map(|item| match item {
            Item::PushClip { .. } => "push",
            Item::Rect { .. } => "rect",
            Item::PopClip => "pop",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["push", "rect", "pop"]);
}

#[test]
fn a_surface_is_painted_by_the_host_in_its_box_and_clipped() {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    let column = h.mount(
        div()
            .display(Display::Flex)
            .flex_direction(FlexDirection::Column)
            .height(pct(100.0))
            .child(surface().flex_grow(1.0))
            .child(sized(10.0, 30.0)),
    );
    h.frame();
    let screen = h.ui().children(column).next().unwrap();
    assert_eq!(h.rect(screen), Rect::new(0.0, 0.0, 200.0, 70.0));

    let mut list = DisplayList::new();
    let mut slots = Vec::new();
    h.ui().paint(h.window(), &mut list, |slot, sink| {
        slots.push(slot);
        sink.rect(
            slot.transform(),
            RoundedBox::sharp(Rect::from_origin_size(
                (0.0, 0.0),
                slot.viewport(),
            )),
            Paint {
                fill: Some(RED.into()),
                stroke: None,
            },
        );
    });
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].node, screen);
    // Between sections, as it changes when what is around it doesn't.
    assert!(matches!(list.get(0), Some(Item::Section)));
    assert!(matches!(list.get(1), Some(Item::PushClip { .. })));
    assert!(matches!(list.get(3), Some(Item::PopClip)));
    assert!(matches!(list.get(4), Some(Item::Section)));

    // A playing movie damages its box each frame, and nothing else.
    h.frame();
    assert!(h.ui().damage(h.window()).is_empty());
    h.ui().mark_dirty(screen, Flags::PAINT);
    h.frame();
    assert_eq!(
        h.ui().damage(h.window()).rects(),
        [Rect::new(0.0, 0.0, 200.0, 70.0)]
    );
}

#[test]
fn a_new_size_lays_out_again_and_damages_everything() {
    let mut h = Harness::new();
    let fill = h.mount(div().height(px(5.0)));
    h.frame();
    h.resize(Size::new(320.0, 240.0));
    h.frame();
    assert_eq!(h.rect(fill).width(), 320.0);
    assert_eq!(
        h.ui().damage(h.window()).rects(),
        [Rect::new(0.0, 0.0, 320.0, 240.0)]
    );
}

/// A widget that asks for 30 × 12 and draws a box half its width.
struct Meter {
    painted: u32,
}

impl Widget for Meter {
    fn measure(
        &mut self,
        _: &mut MeasureCx<'_>,
        available: Available,
    ) -> Size {
        let width = match available.width {
            Space::Definite(w) => w.min(30.0),
            Space::MinContent | Space::MaxContent => 30.0,
        };
        Size::new(width, 12.0)
    }

    fn paint(
        &mut self,
        cx: &mut PaintCx<'_>,
        list: &mut DisplayList,
    ) {
        self.painted += 1;
        let size = cx.size();
        list.rect(
            Affine::IDENTITY,
            RoundedBox::sharp(Rect::new(
                0.0,
                0.0,
                size.width / 2.0,
                size.height,
            )),
            Paint {
                fill: Some(RED.into()),
                stroke: None,
            },
        );
    }
}

#[test]
fn widgets_measure_and_paint_in_their_own_space() {
    let mut h = Harness::new();
    let bar = h.mount(
        row()
            .align_items(Align::Start)
            .child(sized(7.0, 7.0))
            .child(custom(Meter { painted: 0 })),
    );
    h.frame();
    let meter = h.ui().children(bar).nth(1).unwrap();
    assert_eq!(h.rect(meter), Rect::new(7.0, 0.0, 37.0, 12.0));
    assert_eq!(
        rects(&h.paint()),
        [(
            Affine::translate((7.0, 0.0)),
            Rect::new(0.0, 0.0, 15.0, 12.0)
        )]
    );

    // Moving it replays its recording elsewhere; it isn't asked again.
    let first = h.ui().children(bar).next().unwrap();
    h.ui_mut().set_style(first, |s| s.width(px(9.0)));
    h.frame();
    assert_eq!(h.ui().widget::<Meter>(meter).unwrap().painted, 1);
    assert_eq!(rects(&h.paint())[0].0, Affine::translate((9.0, 0.0)));
}

#[test]
fn a_moved_subtree_is_placed_under_its_new_parent() {
    let mut h = Harness::new();
    let left = h.mount(sized(50.0, 20.0));
    let right = h.mount(sized(50.0, 20.0).padding(px(5.0)));
    let child = h.ui_mut().mount(left, sized(4.0, 4.0)).unwrap();
    h.frame();
    assert_eq!(h.rect(child), Rect::new(0.0, 0.0, 4.0, 4.0));
    h.ui_mut().append(right, child).unwrap();
    h.frame();
    assert_eq!(h.rect(child), Rect::new(5.0, 25.0, 9.0, 29.0));
}

#[test]
fn edges_snap_to_device_pixels_and_paint_scales() {
    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, Size::new(100.0, 100.0), 1.5);
    let bar = ui
        .mount(
            ui.content(window),
            row()
                .child(sized(10.3, 10.0))
                .child(sized(10.0, 10.0).background(RED)),
        )
        .unwrap();
    ui.frame(Duration::ZERO);
    let second = ui.children(bar).nth(1).unwrap();
    let rect = ui.rect(second).unwrap();
    assert_eq!(rect.x0 * 1.5, (rect.x0 * 1.5).round());
    let mut list = DisplayList::new();
    ui.paint(window, &mut list, |_, _| {});
    let (transform, _) = rects(&list)[0];
    assert_eq!(
        transform,
        Affine::scale(1.5) * Affine::translate((rect.x0, rect.y0))
    );
}

/// How many glyphs are painted.
fn glyphs(h: &Harness) -> usize {
    let list = h.paint();
    list.items()
        .map(|item| match item {
            Item::Glyphs { glyphs, .. } => glyphs.len(),
            _ => 0,
        })
        .sum()
}

#[test]
fn text_too_long_for_its_box_ends_with_an_ellipsis() {
    const NAME: &str = "a very long name";
    let mut h = Harness::new();
    // On the box around it, as it is written in CSS.
    let cell = h.mount(sized(40.0, 20.0).nowrap().child(NAME));
    h.frame();
    assert_eq!(glyphs(&h), NAME.len());

    h.ui_mut().set_style(cell, |s| s.truncate());
    h.frame();
    let cut = glyphs(&h);
    assert!((2..NAME.len()).contains(&cut), "{cut}");
    assert!(!h.ui().damage(h.window()).is_empty());

    h.ui_mut().set_style(cell, |s| s.width(px(60.0)));
    h.frame();
    assert!(glyphs(&h) > cut);

    // In a flex container the text is an item of its own.
    h.ui_mut().set_style(cell, |s| s.display(Display::Flex));
    h.frame();
    assert_eq!(glyphs(&h), NAME.len());
    let label = h.ui().children(cell).next().unwrap();
    h.ui_mut().set_style(label, |s| s.truncate());
    h.frame();
    assert!(glyphs(&h) < NAME.len());
    assert_eq!(h.rect(label).width(), 60.0, "shrunk below its text");
}

#[test]
fn a_clip_that_grows_damages_what_it_uncovers() {
    let mut h = Harness::new();
    let clip = h.mount(
        sized(10.0, 10.0)
            .overflow(Overflow::Hidden)
            .child(sized(40.0, 10.0).background(RED)),
    );
    h.frame();
    h.ui_mut().set_style(clip, |s| s.width(px(30.0)));
    h.frame();
    let damage = h.ui().damage(h.window()).bounds();
    assert_eq!(damage, Some(Rect::new(0.0, 0.0, 30.0, 10.0)));
}

#[test]
fn moving_to_another_parent_damages_what_is_inside() {
    let mut h = Harness::new();
    let row = h.mount(
        div().child(div().child(sized(10.0, 10.0).background(RED))),
    );
    let faded = h.mount(div().opacity(0.5));
    h.frame();
    // It stays where it was, but fades with its new parent.
    let moved = h.ui().children(row).next().unwrap();
    h.ui_mut().append(faded, moved).unwrap();
    h.frame();
    let damage = h.ui().damage(h.window()).bounds();
    assert_eq!(damage, Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
}

/// What painting `areas` of the window draws, at one physical pixel per
/// logical one, and how many surfaces it hands over.
fn painted_in(h: &Harness, areas: &[Rect]) -> (Vec<Rect>, usize) {
    let (mut list, mut surfaces) = (DisplayList::new(), 0);
    let window = h.window();
    h.ui().paint_areas(window, areas, &mut list, |_, _| {
        surfaces += 1;
    });
    let rects = rects(&list)
        .into_iter()
        .map(|(transform, r)| transform.transform_rect_bbox(r))
        .collect();
    (rects, surfaces)
}

#[test]
fn painting_areas_leaves_out_what_is_between_them() {
    let mut h = Harness::new();
    h.mount(
        row().child(
            (0..10).map(|_| sized(20.0, 20.0).background(RED)),
        ),
    );
    h.mount(surface().width(px(50.0)).height(px(50.0)));
    h.frame();
    let at = |x: f64| Rect::new(x, 0.0, x + 20.0, 20.0);
    let inside = |x: f64| Rect::new(x + 5.0, 5.0, x + 15.0, 15.0);
    let (rects, surfaces) =
        painted_in(&h, &[inside(0.0), inside(160.0)]);
    assert_eq!(rects, [at(0.0), at(160.0)]);
    assert_eq!(surfaces, 0, "a surface out of them isn't painted");
    let below = Rect::new(0.0, 30.0, 5.0, 40.0);
    assert_eq!(painted_in(&h, &[below]), (vec![], 1));
    assert_eq!(painted_in(&h, &[]), (vec![], 0));
}

#[test]
fn what_draws_past_a_box_out_of_view_is_painted() {
    let mut h = Harness::new();
    h.resize(Size::new(100.0, 100.0));
    // Out of the window, but for the child that overflows it.
    h.mount(
        sized(20.0, 20.0)
            .absolute()
            .left(px(-30.0))
            .background(RED)
            .child(sized(50.0, 10.0).background(RED)),
    );
    // Out of the window with all in it.
    h.mount(
        sized(20.0, 20.0)
            .absolute()
            .top(px(150.0))
            .child(sized(10.0, 10.0).background(RED)),
    );
    h.frame();
    let child = Rect::new(-30.0, 0.0, 20.0, 10.0);
    let whole = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert_eq!(painted_in(&h, &[whole]).0, [child]);
}

#[test]
fn a_widgets_text_is_in_its_nodes_style_and_follows_it() {
    let mut h = Harness::new();
    let widths = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&widths);
    let label = canvas(move |cx, list| {
        let text = cx.layout_text("3s");
        cx.paint_text(list, &text, Point::ZERO);
        seen.borrow_mut().push(text.size().width);
    });
    let label = h.mount(
        label.width(px(50.0)).height(px(20.0)).font_size(px(10.0)),
    );
    let node = h.mount(text("3s").font_size(px(10.0)).absolute());
    h.frame();
    // A node's box is in whole pixels.
    let width = widths.take()[0].round();
    assert_eq!(width, h.rect(node).width());
    assert_eq!(glyphs(&h), 4);

    h.ui_mut().set_style(label, |s| s.font_size(px(20.0)));
    h.frame();
    assert_eq!(widths.take().len(), 1);
    let dots = include_bytes!("../../scenery_text/tests/dots.ttf");
    h.ui_mut().fonts_mut().register_font(dots);
    h.frame();
    assert_eq!(widths.take().len(), 1);
    // Nothing of its text.
    h.ui_mut().set_style(label, |s| s.opacity(0.5));
    h.frame();
    assert_eq!(widths.take().len(), 0);
}

#[test]
fn a_widget_that_draws_by_the_scale_does_so_again_at_another() {
    let mut h = Harness::new();
    let scales = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&scales);
    let hairline = canvas(move |cx, _| {
        seen.borrow_mut().push(cx.scale_factor());
    });
    h.mount(hairline.width(px(50.0)).height(px(20.0)));
    let plain = Rc::new(Cell::new(0));
    let count = Rc::clone(&plain);
    let other = canvas(move |_, _| count.set(count.get() + 1));
    h.mount(other.width(px(50.0)).height(px(20.0)));
    h.frame();
    let window = h.window();
    let (size, _) = h.ui().viewport(window);
    h.ui_mut().set_viewport(window, size, 1.5);
    h.frame();
    assert_eq!(scales.take(), [1.0, 1.5]);
    assert_eq!(plain.get(), 1, "it is only drawn larger");
}
