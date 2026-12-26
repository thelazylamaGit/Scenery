//! The controls of `scenery_ui_components`, and the theme they go by.
//!
//! ```sh
//! cargo run -p scenery_ui_winit --example components --features hot-reload
//! ```
//!
//! With `hot-reload`, edit `components.css`, or the components' own CSS,
//! while it runs.

mod app;

use scenery_ui_components::theme;
use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("Components", (860.0, 700.0))
        .min_size((420.0, 300.0))
        .stylesheet(&theme::STYLESHEET)
        .stylesheet(&app::css::STYLESHEET)
        .run(app::components_app)
}
