//! The editor's transport bar as styled boxes and text, to try the styling
//! API on: drawn in the dark and light themes, with the pointer over the
//! next-frame button, into an image.
//!
//! ```sh
//! cargo run -p scenery_ui --example transport -- transport.png
//! ```

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use kurbo::Size;
use peniko::Color;
use scenery_render_vello_cpu::Renderer;
use scenery_ui::style::{Shorthand, Style, Styled, Var, px, var};
use scenery_ui::ui_events::pointer::{
    PointerEvent, PointerId, PointerInfo, PointerState, PointerType,
    PointerUpdate,
};
use scenery_ui::{
    Input, NodeId, Text, Ui, View, WindowId, text, view,
};

const CARD: Var = var("card");
const FOREGROUND: Var = var("foreground");
const MUTED: Var = var("muted-foreground");
const ACCENT: Var = var("accent");
const BORDER: Var = var("border");
const PRIMARY: Var = var("primary");
const PRIMARY_FOREGROUND: Var = var("primary-foreground");

fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

/// The editor's dark palette.
fn dark() -> Style {
    Style::new()
        .set_var(CARD, rgb(0x16181d))
        .set_var(FOREGROUND, rgb(0xe8ecf4))
        .set_var(MUTED, rgb(0x7d8597))
        .set_var(ACCENT, rgb(0x272b34))
        .set_var(BORDER, rgb(0x272b34))
        .set_var(PRIMARY, rgb(0xf2b84a))
        .set_var(PRIMARY_FOREGROUND, rgb(0x1d1405))
}

/// The editor's light palette.
fn light() -> Style {
    Style::new()
        .set_var(CARD, rgb(0xf6f7f9))
        .set_var(FOREGROUND, rgb(0x1b1e25))
        .set_var(MUTED, rgb(0x5f6778))
        .set_var(ACCENT, rgb(0xe3e7ee))
        .set_var(BORDER, rgb(0xd5dae3))
        .set_var(PRIMARY, rgb(0xb97a12))
        .set_var(PRIMARY_FOREGROUND, rgb(0xffffff))
}

/// The look every button shares.
fn button_style() -> Style {
    Style::new()
        .flex()
        .items_center()
        .justify_center()
        .height(px(28.0))
        .min_width(px(28.0))
        .px(2)
        .border_radius(px(6.0))
        .nowrap()
        .hover(|s| s.background(ACCENT))
        .active(|s| s.color(PRIMARY))
        .when_disabled(|s| s.color(MUTED))
}

fn button(label: &str) -> View {
    view().style(button_style()).focusable(true).child(label)
}

fn play_button() -> View {
    button("Play")
        .margin((px(0.0), px(4.0)))
        .background(PRIMARY)
        .color(PRIMARY_FOREGROUND)
        .hover(|s| s.background(PRIMARY))
}

fn timecode(time: &str) -> Text {
    text(time).font_size(px(17.0)).tabular_nums().nowrap()
}

fn detail(content: &str) -> Text {
    text(content)
        .font_size(px(12.0))
        .color(MUTED)
        .tabular_nums()
        .nowrap()
}

fn transport(theme: Style) -> View {
    view()
        .style(theme)
        .flex()
        .items_center()
        .gap(px(10.0))
        .padding((px(0.0), px(12.0)))
        .height(px(44.0))
        .background(CARD)
        .color(FOREGROUND)
        .child(
            view()
                .flex()
                .shrink_0()
                .items_center()
                .gap(px(2.0))
                .child(button("Start"))
                .child(button("Prev"))
                .child(play_button())
                .child(button("Next"))
                .child(button("End").disabled(true)),
        )
        .child(timecode("00:01:24"))
        .child(detail("/ 00:06:00"))
        .child(view().flex_1())
        .child(detail("frame 84"))
        .child(
            button("1.5×")
                .color(PRIMARY)
                .border_width(px(1.0))
                .border_color(BORDER),
        )
}

/// Moves the mouse over the middle of `id`.
fn hover(ui: &mut Ui, window: WindowId, id: NodeId, scale: f64) {
    let point = ui.rect(id).expect("a live node").center();
    let mut current = PointerState::default();
    current.position.x = point.x * scale;
    current.position.y = point.y * scale;
    let update = PointerUpdate {
        pointer: PointerInfo {
            pointer_id: Some(PointerId::PRIMARY),
            persistent_device_id: None,
            pointer_type: PointerType::Mouse,
        },
        current,
        coalesced: Vec::new(),
        predicted: Vec::new(),
    };
    ui.input(window, &Input::Pointer(PointerEvent::Move(update)));
}

fn main() -> Result<(), Box<dyn Error>> {
    const SCALE: f64 = 2.0;
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "transport.png".into());
    let size = Size::new(640.0, 88.0);

    let mut ui = Ui::new();
    let window = ui.add_window();
    ui.set_viewport(window, size, SCALE);
    let root = ui.content(window);
    let bar = ui.mount(root, transport(dark()))?;
    ui.mount(root, transport(light()))?;
    ui.frame();
    let buttons = ui.children(bar).next().expect("the buttons");
    let next = ui.children(buttons).nth(3).expect("the next button");
    hover(&mut ui, window, next, SCALE);
    ui.frame();

    let (width, height) =
        ((size.width * SCALE) as u16, (size.height * SCALE) as u16);
    let mut renderer = Renderer::new(width, height);
    ui.paint(window, &mut renderer, |_, _| {});
    let pixmap = renderer.render_to_pixmap(Color::BLACK);

    let file = BufWriter::new(File::create(&path)?);
    let mut encoder =
        png::Encoder::new(file, width.into(), height.into());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(pixmap.data_as_u8_slice())?;
    println!("wrote {path}");
    Ok(())
}
