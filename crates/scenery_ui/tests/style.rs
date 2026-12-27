//! Styling through the public API: states, what nodes inherit, variables
//! and what a change costs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use kurbo::{Affine, Rect};
use peniko::Color;
use scenery_render::{Paint, RoundedBox, Sink};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Keyword, Style, Styled, Tailwind, current_color, em, px, var,
};
use scenery_ui::ui_events::keyboard::{Key, NamedKey};
use scenery_ui::{
    Custom, Div, Flags, NodeBuilder, NodeId, ParentBuilder, canvas,
    div, text,
};

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

fn child(h: &Harness, of: NodeId, at: usize) -> NodeId {
    h.ui().children(of).nth(at).expect("it has that many")
}

fn background(h: &Harness, id: NodeId) -> Option<Color> {
    h.ui().style(id).expect("a live node").background_color
}

fn text_color(h: &Harness, id: NodeId) -> Color {
    h.ui().text_style(id).expect("a live node").color
}

fn button() -> Div {
    div()
        .width(px(20.0))
        .height(px(10.0))
        .background(RED)
        .hover(|s| s.background(BLUE))
}

#[test]
fn hover_restyles_only_what_it_changes() {
    let mut h = Harness::new();
    let row = h.mount(div().flex().child(button()).child(button()));
    h.frame();
    let (a, b) = (child(&h, row, 0), child(&h, row, 1));
    h.move_to((5.0, 5.0));
    assert!(
        !h.ui().flags(row).unwrap().contains(Flags::STYLE),
        "the row is hovered too, but nothing in its style says so"
    );
    h.frame();
    assert_eq!(background(&h, a), Some(BLUE));
    assert_eq!(background(&h, b), Some(RED));
    assert_eq!(
        h.ui().damage(h.window()).rects(),
        [Rect::new(0.0, 0.0, 20.0, 10.0)]
    );

    h.move_to((25.0, 5.0));
    h.frame();
    assert_eq!(background(&h, a), Some(RED));
    assert_eq!(background(&h, b), Some(BLUE));
}

#[test]
fn a_changed_value_gives_way_to_a_state_that_sets_it_too() {
    let mut h = Harness::new();
    let id = h.mount(button());
    h.move_to((5.0, 5.0));
    h.frame();
    let white =
        |s: Style| s.background(Color::WHITE).height(px(12.0));
    h.ui_mut().set_style(id, white);
    h.frame();
    assert_eq!(background(&h, id), Some(BLUE));
    assert_eq!(h.rect(id).height(), 12.0);
    // Both in one frame: a value, and the state it shows in.
    h.move_to((50.0, 50.0));
    h.ui_mut().set_style(id, |s| s.width(px(30.0)));
    h.frame();
    assert_eq!(background(&h, id), Some(Color::WHITE));
    assert_eq!(h.rect(id).width(), 30.0);
}

#[test]
fn a_changed_value_reaches_what_inherits_it() {
    let mut h = Harness::new();
    let id = h.mount(div().font_weight(400.0).child("inside"));
    h.frame();
    h.ui_mut().set_style(id, |s| s.font_weight(700.0));
    h.frame();
    let inside = child(&h, id, 0);
    let style = h.ui().text_style(inside).expect("a live node");
    assert_eq!(style.font_weight, 700.0);
}

#[test]
fn a_box_property_inherited_by_keyword_follows_the_parent() {
    let mut h = Harness::new();
    let inside = div().height(Keyword::Inherit);
    let outer = h.mount(div().height(px(10.0)).child(inside));
    h.frame();
    let inside = child(&h, outer, 0);
    assert_eq!(h.rect(inside).height(), 10.0);
    h.ui_mut().set_style(outer, |s| s.height(px(20.0)));
    h.frame();
    assert_eq!(h.rect(inside).height(), 20.0);
}

/// Each way a node can use something set two levels above it, past one
/// that uses nothing.
#[test]
fn what_is_set_above_reaches_only_what_uses_it() {
    let mut h = Harness::new();
    let accent = var("accent");
    let outer = h.mount(
        div()
            .color(RED)
            .font_size(px(10.0))
            .set_var(accent, RED)
            .child(
                div()
                    .child(div().background(accent))
                    .child(div().background(current_color()))
                    .child(div().border_width(px(1.0)))
                    .child(div().height(em(2.0)))
                    .child(
                        div()
                            .set_var(var("own"), accent)
                            .child(div().background(var("own"))),
                    )
                    .child(div().font_weight(700.0).child("bold"))
                    .child("text"),
            ),
    );
    h.frame();
    let middle = child(&h, outer, 0);
    let at = |h: &Harness, n| child(h, middle, n);
    let border = |h: &Harness| {
        h.ui()
            .style(at(h, 2))
            .expect("a live node")
            .border_color
            .top
    };

    h.ui_mut().set_style(outer, |s| s.set_var(accent, BLUE));
    h.frame();
    assert_eq!(background(&h, at(&h, 0)), Some(BLUE));
    assert_eq!(background(&h, at(&h, 1)), Some(RED));
    let nested = child(&h, at(&h, 4), 0);
    assert_eq!(background(&h, nested), Some(BLUE));

    h.ui_mut().set_style(outer, |s| s.color(BLUE));
    h.frame();
    assert_eq!(background(&h, at(&h, 1)), Some(BLUE));
    assert_eq!(border(&h), Some(BLUE));
    let bold = child(&h, at(&h, 5), 0);
    assert_eq!(text_color(&h, bold), BLUE);
    assert_eq!(text_color(&h, at(&h, 6)), BLUE);

    h.ui_mut().set_style(outer, |s| s.font_size(px(20.0)));
    h.frame();
    assert_eq!(h.rect(at(&h, 3)).height(), 40.0);

    // A variable only now used, then changed.
    let late = at(&h, 3);
    h.ui_mut().set_style(late, |s| s.background(accent));
    h.frame();
    h.ui_mut().set_style(outer, |s| s.set_var(accent, RED));
    h.frame();
    assert_eq!(background(&h, late), Some(RED));
}

#[test]
fn hovering_what_no_style_depends_on_needs_no_frame() {
    let mut h = Harness::new();
    h.mount(div().size(5).background(RED));
    h.frame();
    h.move_to((5.0, 5.0));
    assert!(!h.ui().next_frame().is_some());
}

#[test]
fn a_hover_that_comes_from_a_move_shows_in_the_same_frame() {
    let mut h = Harness::new();
    let column =
        h.mount(div().child(div().height(px(10.0))).child(button()));
    h.frame();
    h.move_to((5.0, 5.0));
    h.frame();
    let (spacer, under) =
        (child(&h, column, 0), child(&h, column, 1));
    assert_eq!(background(&h, under), Some(RED));
    // The button moves up, under the pointer.
    h.ui_mut().set_style(spacer, |s| s.height(px(0.0)));
    h.frame();
    assert_eq!(background(&h, under), Some(BLUE));
}

#[test]
fn text_takes_its_style_from_what_it_is_in() {
    let mut h = Harness::new();
    let outer = h.mount(
        div()
            .color(RED)
            .font_size(px(20.0))
            .child(div().child("deep"))
            .child(text("own").color(BLUE)),
    );
    h.frame();
    let deep = child(&h, child(&h, outer, 0), 0);
    let own = child(&h, outer, 1);
    assert_eq!(text_color(&h, deep), RED);
    assert_eq!(text_color(&h, own), BLUE);
    assert_eq!(h.ui().text_style(own).unwrap().font_size, 20.0);

    // A change reaches what inherits it, and lays it out again.
    let before = h.rect(deep).height();
    h.ui_mut()
        .set_style(outer, |s| s.color(BLUE).font_size(px(40.0)));
    h.frame();
    assert_eq!(text_color(&h, deep), BLUE);
    assert!(h.rect(deep).height() > before * 1.5);
}

#[test]
fn a_node_moved_takes_what_its_new_parent_passes_on() {
    let mut h = Harness::new();
    let from = h.mount(div().color(RED).child("moves"));
    let to = h.mount(div().color(BLUE));
    h.frame();
    let moved = child(&h, from, 0);
    h.ui_mut().append(to, moved).unwrap();
    h.frame();
    assert_eq!(text_color(&h, moved), BLUE);
}

#[test]
fn a_theme_is_variables_on_the_root() {
    fn theme(s: Style, surface: Color, ink: Color) -> Style {
        s.set_var(var("surface"), surface)
            .set_var(var("ink"), ink)
            .color(var("ink"))
    }
    let mut h = Harness::new();
    let root = h.root();
    h.ui_mut()
        .set_style(root, |s| theme(s, Color::BLACK, Color::WHITE));
    let panel = h.mount(
        div().background(var("surface")).child("label").child(
            div()
                .set_var(var("surface"), RED)
                .child(div().background(var("surface"))),
        ),
    );
    h.frame();
    let label = child(&h, panel, 0);
    let island = child(&h, child(&h, panel, 1), 0);
    assert_eq!(background(&h, panel), Some(Color::BLACK));
    assert_eq!(text_color(&h, label), Color::WHITE);
    assert_eq!(background(&h, island), Some(RED));

    h.ui_mut()
        .set_style(root, |s| theme(s, Color::WHITE, Color::BLACK));
    h.frame();
    assert_eq!(background(&h, panel), Some(Color::WHITE));
    assert_eq!(text_color(&h, label), Color::BLACK);
    assert_eq!(background(&h, island), Some(RED), "its own stays");
}

#[test]
fn disabling_a_panel_styles_all_in_it_as_disabled() {
    let mut h = Harness::new();
    let panel = h.mount(div().child(
        div().child(button().disabled(|s| s.bg(Color::BLACK))),
    ));
    h.frame();
    let inner = child(&h, child(&h, panel, 0), 0);
    assert_eq!(background(&h, inner), Some(RED));
    h.ui_mut().set_disabled(panel, true);
    h.frame();
    assert_eq!(background(&h, inner), Some(Color::BLACK));
    h.ui_mut().set_disabled(panel, false);
    h.frame();
    assert_eq!(background(&h, inner), Some(RED));
}

#[test]
fn focus_shows_only_where_it_should() {
    let mut h = Harness::new();
    let field = h.mount(
        button()
            .focusable(true)
            .focus_visible(|s| s.border_width(px(1.0))),
    );
    h.frame();
    let border =
        |h: &Harness| h.ui().style(field).unwrap().border_width.top;
    h.move_to((5.0, 5.0));
    h.press();
    h.release();
    h.frame();
    assert_eq!(border(&h), 0.0, "a press doesn't show it");
    let window = h.window();
    h.ui_mut().blur(window);
    h.frame();
    h.key_down(Key::Named(NamedKey::Tab));
    h.frame();
    assert_eq!(border(&h), 1.0);
}

#[test]
fn a_shared_style_is_set_over_and_added_to() {
    let chip = Style::new().px(2).py(0.5).bg(RED);
    let mut h = Harness::new();
    let plain = h.mount(div().style(chip.clone()));
    let wide = h.mount(div().bg(BLUE).style(chip).px(4));
    h.frame();
    let style = |id| h.ui().style(id).unwrap().clone();
    assert_eq!(style(plain).padding.left, 8.0);
    assert_eq!(style(plain).padding.top, 2.0);
    assert_eq!(style(wide).padding.left, 16.0);
    assert_eq!(
        style(wide).background_color,
        Some(RED),
        "the later wins"
    );
}

/// A canvas that fills itself with `--fill`, `--rim` thick, and says each
/// time it paints what it read.
fn reader(seen: &Rc<RefCell<Vec<Seen>>>) -> Custom {
    let seen = Rc::clone(seen);
    canvas(move |cx, list| {
        let fill = cx.color_var(var("fill"));
        let rim = cx.length_var(var("rim"));
        seen.borrow_mut().push((fill, rim));
        let paint = Paint {
            fill: Some(fill.unwrap_or(Color::WHITE).into()),
            stroke: None,
        };
        let shape = RoundedBox::sharp(cx.size().to_rect());
        list.rect(Affine::IDENTITY, shape, paint);
    })
    .width(px(20.0))
    .height(px(10.0))
}

/// A `--fill` and a `--rim`.
type Seen = (Option<Color>, Option<f64>);

#[test]
fn a_widget_paints_again_when_a_variable_it_read_changes() {
    let mut h = Harness::new();
    let seen = Rc::default();
    let root = h.mount(div().child(div().child(reader(&seen))));
    let middle = child(&h, root, 0);
    h.frame();
    assert_eq!(seen.take(), [(None, None)], "neither is set");

    h.ui_mut().set_style(root, |s| s.set_var(var("fill"), RED));
    h.frame();
    assert_eq!(seen.take(), [(Some(RED), None)]);
    assert_eq!(
        h.ui().damage(h.window()).rects(),
        [Rect::new(0.0, 0.0, 20.0, 10.0)]
    );

    // The nearest that sets it says what it is.
    h.ui_mut().set_style(middle, |s| {
        s.set_var(var("fill"), var("brand"))
            .set_var(var("brand"), BLUE)
            .set_var(var("rim"), em(2.0))
            .font_size(px(10.0))
    });
    h.frame();
    assert_eq!(seen.take(), [(Some(BLUE), Some(20.0))]);

    // Lengths go by the font.
    h.ui_mut().set_style(middle, |s| s.font_size(px(12.0)));
    h.frame();
    assert_eq!(seen.take(), [(Some(BLUE), Some(24.0))]);

    // One it didn't read, and one that is set over on the way.
    h.ui_mut().set_style(root, |s| {
        s.set_var(var("other"), RED).set_var(var("fill"), BLUE)
    });
    h.frame();
    assert_eq!(seen.take(), []);

    // Not a colour, so it has none.
    h.ui_mut()
        .set_style(middle, |s| s.set_var(var("fill"), px(1.0)));
    h.frame();
    assert_eq!(seen.take(), [(None, Some(24.0))]);
}

#[test]
fn a_widget_forgets_what_it_no_longer_reads() {
    let mut h = Harness::new();
    let paints = Rc::new(Cell::new(0));
    let count = Rc::clone(&paints);
    let widget = canvas(move |cx, _| {
        count.set(count.get() + 1);
        if count.get() == 1 {
            let _ = cx.color_var(var("fill"));
        }
    });
    let id = h.mount(widget.width(px(20.0)).height(px(10.0)));
    h.frame();
    for (color, times) in [(RED, 2), (BLUE, 2)] {
        h.ui_mut().set_style(id, |s| s.set_var(var("fill"), color));
        h.frame();
        assert_eq!(paints.get(), times);
    }
}
