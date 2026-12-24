//! 50,000 messages of differing lengths, of which only those near the
//! view are nodes.
//!
//! ```sh
//! cargo run --release -p scenery_ui_winit --example messages
//! ```

mod app;

use scenery_ui_winit::{Error, Window};

fn main() -> Result<(), Error> {
    Window::new("Messages", (520.0, 640.0))
        .min_size((360.0, 240.0))
        .run(|| app::messages(app::COUNT))
}
