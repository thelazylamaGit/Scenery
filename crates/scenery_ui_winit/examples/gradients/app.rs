//! The gallery's nodes and state, apart from its window so that tests can
//! use them without one.

use kurbo::{Point, Vec2};
use peniko::Color;
use peniko::color::{AlphaColor, Hsl};
use scenery_ui::style::{
    Class, Styled, conic_gradient, deg, pct, px, radial_gradient,
    stop, var,
};
use scenery_ui::ui_events::pointer::PointerEvent;
use scenery_ui::{
    Div, EventCx, Flags, IntoNode, NodeBuilder, ParentBuilder, Role,
    RwSignal, div, text,
};

mod css {
    scenery_ui::include_css!("gradients.css");
}

/// The whole window.
pub fn gradients_app() -> impl IntoNode {
    // Each class is a gradient in `gradients.css`.
    let linear = [
        ("Two colours", css::fade),
        ("Around a hint", css::hint),
        ("Hard stops", css::bands),
        ("Repeating", css::stripes),
    ];
    let radial = [
        ("Ellipse", css::ellipse),
        ("Circle in a corner", css::sunrise),
        ("Closest side", css::ball),
        ("Repeating", css::rings),
    ];
    let conic = [
        ("Colour wheel", css::wheel),
        ("Pie chart", css::pie),
        ("From an angle", css::cone),
        ("Repeating", css::rays),
    ];
    let several = [
        ("Several in one box", css::mesh),
        ("Over a colour", css::sheen),
        ("Under a border", css::framed),
        ("Hover to change", css::shiny),
    ];
    div()
        .class(css::app)
        .child(
            text("Gradients").class(css::title).role(Role::Heading),
        )
        .child(gallery("Linear", linear))
        .child(gallery("Radial", radial))
        .child(gallery("Conic", conic))
        .child(gallery("Layers", several))
        .child(
            section("In Rust, following the pointer")
                .child(card("Move over it", spotlight()))
                .child(card("Turn it", dial()))
                .child(card("Drag along the hues", hues())),
        )
}

/// Shows `cards`, each a caption and the class of its box.
fn gallery(
    name: &'static str,
    cards: [(&'static str, Class); 4],
) -> Div {
    section(name).children(cards.map(|(caption, look)| {
        card(caption, div().class([css::swatch, look]))
    }))
}

fn section(name: &'static str) -> Div {
    div()
        .class(css::section)
        .child(text(name).class(css::heading).role(Role::Heading))
}

fn card(caption: &'static str, content: Div) -> Div {
    div()
        .class(css::card)
        .child(content)
        .child(text(caption).class(css::caption))
}

/// A light under the pointer, over a colour of the stylesheet's.
fn spotlight() -> Div {
    let light = Color::from_rgb8(0x7d, 0xf0, 0xd8);
    let at = RwSignal::new(Point::new(60.0, 40.0));
    div()
        .class(css::swatch)
        .background(move || {
            let Point { x, y } = at.get();
            let glow = radial_gradient([light, Color::TRANSPARENT])
                .circle()
                .size(px(110.0))
                .at(px(x), px(y));
            (glow, var("panel"))
        })
        .on_pointer(move |cx, event| {
            if let PointerEvent::Move(_) = event
                && let Some(point) = cx.point()
            {
                at.set(point);
            }
        })
}

/// A cone that points at the pointer.
fn dial() -> Div {
    let angle = RwSignal::new(45.0);
    div()
        .class(css::swatch)
        .background(move || {
            conic_gradient((
                var("accent"),
                stop(var("panel")).at(pct(35.0)),
                stop(var("panel")).at(pct(65.0)),
                var("accent"),
            ))
            .from(deg(angle.get()))
        })
        .on_pointer(move |cx, event| {
            if let PointerEvent::Move(_) = event
                && let Some(point) = cx.point()
            {
                let Vec2 { x, y } =
                    point - cx.size().to_rect().center();
                // CSS's 0 is up, and it turns clockwise.
                angle.set(x.atan2(-y).to_degrees());
            }
        })
}

/// Every shade of one hue, and a strip to choose the hue from. The
/// gradients are the stylesheet's; only the variable they share is set
/// here.
fn hues() -> Div {
    let hue = RwSignal::new(0.6);
    let choose = move |cx: &mut EventCx<'_>, event: &PointerEvent| {
        match event {
            // Followed past the strip's ends until it is let go.
            PointerEvent::Down(_) => cx.capture_pointer(),
            PointerEvent::Move(_)
                if cx.flags().contains(Flags::ACTIVE) => {}
            _ => return,
        }
        if let Some(point) = cx.point() {
            hue.set((point.x / cx.size().width).clamp(0.0, 1.0));
        }
    };
    div()
        .class(css::hues)
        .set_var(var("hue"), move || pure(hue.get()))
        .child(div().class(css::shades))
        .child(
            div()
                .class(css::strip)
                .aria_label("Hue")
                .on_pointer(choose)
                .child(
                    div()
                        .class(css::thumb)
                        .left(move || pct(hue.get() * 100.0)),
                ),
        )
}

/// The brightest colour of `hue`, from 0 to 1 around the wheel.
fn pure(hue: f64) -> Color {
    let degrees = (hue * 360.0) as f32;
    AlphaColor::<Hsl>::new([degrees, 100.0, 50.0, 1.0]).convert()
}
