//! What is placed by something else: a highlight that slides between
//! tabs, tooltips, menus with submenus, a list as wide as its button, and
//! a label that stays beside what is dragged. Which side each goes is
//! said in CSS.
//!
//! ```sh
//! cargo run -p scenery_ui_winit --example anchors --features hot-reload
//! ```
//!
//! With `hot-reload`, edit `anchors.css` while it runs.

mod app;

use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("Anchors", (840.0, 560.0))
        .min_size((420.0, 420.0))
        .run(app::anchors_app)
}
