//! The editor's transport bar as boxes and text styled by a stylesheet
//! (`transport.css`): drawn in the dark and light themes, with the
//! pointer over the next-frame button, into an image.
//!
//! ```sh
//! cargo run -p scenery_ui --example transport -- transport.png
//! ```

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::time::Duration;

use kurbo::Size;
use peniko::Color;
use scenery_render_vello_cpu::Renderer;
use scenery_ui::scenery_text::{FIRA_SANS, FontSystem};
use scenery_ui::style::{Class, Tailwind};
use scenery_ui::ui_events::pointer::{
    PointerEvent, PointerId, PointerInfo, PointerState, PointerType,
    PointerUpdate,
};
use scenery_ui::{
    Div, Input, NodeBuilder, NodeId, ParentBuilder, Text, Ui,
    WindowId, div, text,
};

mod css {
    scenery_ui::include_css!("transport.css");
}

fn button(label: &str) -> Div {
    div().class(css::button).focusable(true).child(label)
}

fn detail(content: &str) -> Text {
    text(content).class(css::detail)
}

fn transport(theme: Class) -> Div {
    div()
        .class([theme, css::bar])
        .child(
            div()
                .class(css::steps)
                .child(button("Start"))
                .child(button("Prev"))
                .child(button("Play").class(css::play))
                .child(button("Next"))
                .child(button("End").set_disabled(true)),
        )
        .child(text("00:01:24").class(css::timecode))
        .child(detail("/ 00:06:00"))
        // Pushes what is after it to the end; one line says more here
        // than a class would.
        .child(div().flex_1())
        .child(detail("frame 84"))
        .child(button("1.5×").class(css::speed))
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

    let mut ui = Ui::with_fonts(FontSystem::bundled(FIRA_SANS));
    let window = ui.add_window();
    ui.set_viewport(window, size, SCALE);
    let root = ui.content(window);
    let bar = ui.mount(root, transport(css::dark))?;
    ui.mount(root, transport(css::light))?;
    ui.frame(Duration::ZERO);
    let buttons = ui.children(bar).next().expect("the buttons");
    let next = ui.children(buttons).nth(3).expect("the next button");
    hover(&mut ui, window, next, SCALE);
    ui.frame(Duration::ZERO);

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
