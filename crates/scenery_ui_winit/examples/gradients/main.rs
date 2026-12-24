//! CSS's gradients: a gallery of them written in CSS, and some written in
//! Rust that follow the pointer.
//!
//! ```sh
//! cargo run -p scenery_ui_winit --example gradients --features hot-reload
//! ```
//!
//! With `hot-reload`, edit `gradients.css` while it runs.

mod app;

use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("Gradients", (780.0, 820.0))
        .min_size((260.0, 240.0))
        .run(app::gradients_app)
}
