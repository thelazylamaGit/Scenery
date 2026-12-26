//! `text-box-trim` and `text-box-edge`: a text's box that ends where its
//! letters do.

use kurbo::Size;
use scenery_text::{FIRA_SANS, FontSystem, LayoutStyle};
use scenery_ui::harness::Harness;
use scenery_ui::style::{
    Align, Display, Styled, TextBoxEdge, TextBoxTrim, px,
};
use scenery_ui::{
    Div, NodeBuilder, NodeId, ParentBuilder, div, text,
};

mod css {
    scenery_ui::css!(
        "
        .trimmed { text-box: trim-both cap alphabetic; }
        .edged { text-box-edge: cap alphabetic; }
        "
    );
}

const FONT: f64 = 20.0;

/// The heights of a line in Fira Sans at `FONT`: from its top to its
/// ascent, its capitals, its "x", its baseline, its descent and its bottom.
fn heights() -> [f64; 6] {
    let mut fonts = FontSystem::bundled(FIRA_SANS);
    let style = LayoutStyle {
        size: FONT,
        ..LayoutStyle::default()
    };
    let text = fonts.paragraph("Hx", &style);
    let line = text.letter_lines(0).unwrap();
    [
        line.ascent,
        line.capitals,
        line.x,
        line.baseline,
        line.descent,
        text.size().height,
    ]
}

fn mounted(node: Div) -> (Harness, NodeId) {
    let mut h = Harness::new();
    h.resize(Size::new(400.0, 300.0));
    let id = h.mount(node.font_size(px(FONT)));
    h.frame();
    (h, id)
}

fn height(node: Div) -> f64 {
    let (h, id) = mounted(node);
    h.rect(id).height()
}

fn near(a: f64, b: f64) -> bool {
    // Boxes end on whole pixels.
    (a - b).abs() <= 1.0
}

#[test]
fn a_box_ends_where_its_letters_do() {
    use TextBoxEdge as E;
    use TextBoxTrim as T;
    let [ascent, capitals, x, baseline, descent, bottom] = heights();
    assert!(0.0 < ascent && ascent < capitals && capitals < x);
    assert!(x < baseline && baseline < descent && descent < bottom);
    for (trim, edge, from, to) in [
        (T::None, E::CapAlphabetic, 0.0, bottom),
        (T::TrimBoth, E::Auto, ascent, descent),
        (T::TrimBoth, E::TextAlphabetic, ascent, baseline),
        (T::TrimBoth, E::Cap, capitals, descent),
        (T::TrimBoth, E::CapAlphabetic, capitals, baseline),
        (T::TrimBoth, E::ExAlphabetic, x, baseline),
        (T::TrimStart, E::CapAlphabetic, capitals, bottom),
        (T::TrimEnd, E::CapAlphabetic, 0.0, baseline),
    ] {
        let is = height(div().text_box(trim, edge).child(text("Hx")));
        assert!(near(is, to - from), "{trim:?} {edge:?}: {is}");
    }
}

/// Only above the first and below the last.
#[test]
fn lines_stay_as_far_apart() {
    let [_, capitals, _, baseline, _, bottom] = heights();
    let words = || div().width(px(10.0)).child(text("Hx Hx Hx"));
    let whole = height(words());
    let trimmed = height(words().class(css::trimmed));
    assert!(near(whole, 3.0 * bottom));
    assert!(near(whole - trimmed, capitals + bottom - baseline));
}

#[test]
fn the_edge_is_inherited_and_the_trim_is_not() {
    let whole = height(div().child(text("Hx")));
    let inside = |inside: Div| {
        height(
            div().class(css::edged).child(inside.child(text("Hx"))),
        )
    };
    assert_eq!(inside(div()), whole);
    let trimmed = inside(div().text_box_trim(TextBoxTrim::TrimBoth));
    assert_eq!(
        trimmed,
        height(div().class(css::trimmed).child(text("Hx")))
    );
    let outside = div().class(css::trimmed);
    assert_eq!(height(outside.child(div().child(text("Hx")))), whole);
}

/// Its letters are centred, however tall its lines are.
#[test]
fn a_flex_container_centres_the_letters() {
    let (mut h, id) = mounted(
        div()
            .display(Display::Flex)
            .align_items(Align::Center)
            .height(px(60.0))
            .child(text("Hx")),
    );
    let label = h.ui().children(id).next().unwrap();
    let line = h.rect(label).height();
    h.ui_mut().set_class(id, css::trimmed, true);
    h.frame();
    let [_, capitals, _, baseline, ..] = heights();
    let is = h.rect(label);
    assert!(near(is.height(), baseline - capitals), "{is:?}");
    assert!(near(is.center().y, h.rect(id).center().y));
    h.ui_mut().set_class(id, css::trimmed, false);
    h.frame();
    assert_eq!(h.rect(label).height(), line);
}
