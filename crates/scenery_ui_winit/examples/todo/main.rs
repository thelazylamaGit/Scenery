//! A to-do list: an application that is all nodes, signals and CSS.
//!
//! ```sh
//! cargo run -p scenery_ui_winit --example todo --features hot-reload
//! ```
//!
//! With `hot-reload`, edit `todo.css` while it runs. Typing new items
//! waits for text input; "Add" takes the next of a few.

mod app;

use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("To do", (420.0, 560.0))
        .min_size((360.0, 240.0))
        .run(app::todo_app)
}
