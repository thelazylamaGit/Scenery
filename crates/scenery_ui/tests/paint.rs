//! `opacity`, `box-shadow`, `outline` and borders through the public
//! API.

use kurbo::{Rect, Size};
use peniko::Color;
use scenery_render::{DisplayList, Item};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, Overflow, Shadow, Styled, Tailwind, px,
};
use scenery_ui::{Div, div, text};

const RED: Color = Color::from_rgb8(255, 0, 0);
const BLUE: Color = Color::from_rgb8(0, 0, 255);

fn sized(width: f64, height: f64) -> Div {
    div().width(px(width)).height(px(height))
}

fn harness() -> Harness {
    let mut h = Harness::new();
    h.resize(Size::new(200.0, 100.0));
    h
}

/// What is painted, first to last: boxes' fills by their areas, and the
/// rest by what it is.
fn painted(list: &DisplayList) -> Vec<String> {
    let area = |rect: Rect| {
        let Rect { x0, y0, x1, y1 } = rect;
        format!("{x0} {y0} {x1} {y1}")
    };
    list.items()
        .map(|item| match item {
            Item::Rect {
                transform,
                shape,
                paint,
            } => {
                let rect =
                    transform.transform_rect_bbox(shape.rect());
                match paint.stroke {
                    Some(stroke) => format!(
                        "line {} at {}",
                        stroke.style.width,
                        area(rect)
                    ),
                    None => format!("fill {}", area(rect)),
                }
            }
            Item::BoxShadow { shadow, .. } if shadow.inset => {
                format!("inner shadow {}", shadow.blur)
            }
            Item::BoxShadow { shadow, .. } => {
                format!("shadow {}", shadow.blur)
            }
            Item::PushMask { mask, .. } => {
                format!("fade {} {}", mask.opacity, area(mask.rect))
            }
            Item::PopMask => "end".into(),
            Item::Section => "section".into(),
            Item::Outline { .. } => "ring".into(),
            item => format!("{item:?}"),
        })
        .collect()
}

#[test]
fn a_node_and_all_in_it_fade_as_one() {
    let mut h = harness();
    let panel = h.mount(
        sized(50.0, 50.0).background(RED).opacity(0.5).child(
            sized(10.0, 10.0)
                .relative()
                .left(px(45.0))
                .background(BLUE),
        ),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "fade 0.5 0 0 55 50",
            "fill 0 0 50 50",
            "fill 45 0 55 10",
            "end"
        ],
        "the mask covers what is outside the box"
    );

    h.ui_mut().set_style(panel, |s| s.opacity(1.0));
    h.frame();
    assert_eq!(painted(&h.paint()).len(), 2, "no mask");
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 55.0, 50.0))
    );

    h.ui_mut().set_style(panel, |s| s.opacity(0.0));
    h.frame();
    assert!(painted(&h.paint()).is_empty());
    let hit = h.ui().hit_test(h.window(), (20.0, 20.0).into());
    assert_eq!(hit, Some(panel), "as in CSS, it is still there");
}

#[test]
fn fading_covers_no_more_than_the_window() {
    let mut h = harness();
    h.mount(sized(5000.0, 5000.0).background(RED).opacity(0.5));
    h.frame();
    assert_eq!(painted(&h.paint())[0], "fade 0.5 0 0 200 100");
}

#[test]
fn shadows_are_around_and_inside_the_box_the_first_on_top() {
    let mut h = harness();
    let shadow = |blur: f64| {
        Shadow::new(px(0.0), px(10.0)).blur(px(blur)).color(BLUE)
    };
    let card = h.mount(
        sized(20.0, 20.0)
            .margin(px(30.0))
            .background(RED)
            .box_shadow([
                shadow(1.0),
                shadow(2.0).inset(),
                shadow(3.0),
                shadow(4.0).inset(),
            ]),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "shadow 3",
            "shadow 1",
            "fill 30 30 50 50",
            "inner shadow 4",
            "inner shadow 2"
        ]
    );

    // Its old place is drawn again with the shadow that was there.
    h.frame();
    h.ui_mut().set_style(card, |s| s.box_shadow([]));
    h.frame();
    let damage = h.ui().damage(h.window()).bounds().unwrap();
    assert!(damage.y1 >= 60.0, "{damage:?}");
}

#[test]
fn an_outline_is_over_the_siblings_and_takes_no_space() {
    let mut h = harness();
    let row = h.mount(
        div()
            .flex()
            .child(
                sized(10.0, 10.0)
                    .background(RED)
                    .outline_width(px(2.0))
                    .outline_offset(px(1.0)),
            )
            .child(sized(10.0, 10.0).background(BLUE)),
    );
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        [
            "fill 0 0 10 10",
            "fill 10 0 20 10",
            "line 2 at -2 -2 12 12"
        ]
    );

    let first = h.ui().children(row).next().unwrap();
    h.ui_mut().set_style(first, |s| s.outline_color(BLUE));
    h.frame();
    assert_eq!(
        h.ui().damage(h.window()).bounds(),
        Some(Rect::new(0.0, 0.0, 13.0, 13.0)),
        "all of the line in the window"
    );
}

#[test]
fn sides_of_a_border_have_their_own_widths() {
    let mut h = harness();
    let mount = |h: &mut Harness, radius: f64| {
        h.mount(
            sized(20.0, 20.0)
                .border_color(RED)
                .border_bottom_width(px(1.0))
                .border_left_width(px(3.0))
                .border_radius(px(radius)),
        )
    };
    let sharp = mount(&mut h, 0.0);
    h.frame();
    assert_eq!(
        painted(&h.paint()),
        ["fill 0 19 20 20", "fill 0 0 3 19"]
    );
    h.ui_mut().remove(sharp).unwrap();
    mount(&mut h, 5.0);
    h.frame();
    assert_eq!(painted(&h.paint()), ["ring"]);
}

#[test]
fn a_clip_cuts_off_the_outlines_in_it() {
    let mut h = harness();
    h.mount(sized(20.0, 20.0).overflow(Overflow::Hidden).child(
        sized(20.0, 20.0).background(RED).outline_width(px(4.0)),
    ));
    h.frame();
    let painted = painted(&h.paint());
    assert_eq!(painted.len(), 4, "{painted:?}");
    assert_eq!(painted[2], "line 4 at -2 -2 22 22");
    assert_eq!(painted[3], "PopClip");
}

/// Rounding a box to whole pixels may leave it narrower than the text it
/// was made to fit, which is no reason to wrap it.
#[test]
fn labels_stay_on_one_line_wherever_their_pixels_fall() {
    let mut app = Harness::new();
    app.resize(Size::new(400.0, 2_000.0));
    let row =
        div().flex().flex_col().align_items(Align::Start).children(
            (0..40).map(|n| {
                div()
                    .padding_left(px(f64::from(n) * 0.13))
                    .child(text(format!("a few words {n}")))
            }),
        );
    app.mount(row);
    app.frame();
    let list = app.paint();
    let lines = list
        .items()
        .filter(|item| matches!(item, Item::Glyphs { .. }))
        .count();
    assert_eq!(lines, 40, "one run of glyphs for each label");
}
