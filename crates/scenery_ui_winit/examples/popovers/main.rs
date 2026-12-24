//! What opens over a window: menus, a submenu, a tooltip, a toast and
//! dialogs, all styled and faded in CSS.
//!
//! ```sh
//! cargo run -p scenery_ui_winit --example popovers --features hot-reload
//! ```
//!
//! With `hot-reload`, edit `popovers.css` while it runs.

mod app;

use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("Popovers and dialogs", (760.0, 520.0))
        .min_size((420.0, 360.0))
        .run(app::popovers_app)
}
