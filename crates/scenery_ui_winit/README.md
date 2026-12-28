# scenery_ui_winit

Opens a window on a [`scenery_ui`](../scenery_ui/README.md) interface: the
event loop, opening, resizing and suspending, pacing, pointers' looks, and
winit's events turned into the ones nodes take. Frames are drawn and shown
by [`scenery_present`](../scenery_present/README.md), whose backends are
this crate's features (`wgpu` by default).

```rust
use scenery_ui::{IntoNode, NodeBuilder, ParentBuilder, RwSignal, div};
use scenery_ui_winit::Window;

fn counter() -> impl IntoNode {
    let count = RwSignal::new(0);
    div()
        .child(move || format!("Clicked {} times", count.get()))
        .on_click(move |_| count.update(|n| *n += 1))
}

Window::new("Counter", (320.0, 200.0)).run(counter)?;
```

A window can be resized to nothing unless it is given a least size, as with
`.min_size((240.0, 120.0))`.

The [`todo`](examples/todo/app.rs) example is a small application:

```sh
cargo run -p scenery_ui_winit --example todo --features hot-reload
```

[`gradients`](examples/gradients/app.rs) is a gallery of CSS's gradients,
in [a stylesheet](examples/gradients/gradients.css) and in Rust, where
they follow the pointer:

```sh
cargo run -p scenery_ui_winit --example gradients --features hot-reload
```

[`popovers`](examples/popovers/app.rs) has what opens over a window: a menu
and one in it, a tooltip, a toast, and dialogs, all faded in and out in
[a stylesheet](examples/popovers/popovers.css):

```sh
cargo run -p scenery_ui_winit --example popovers --features hot-reload
```

[`anchors`](examples/anchors/app.rs) has what is placed by something else: a
highlight that slides between tabs, tooltips, nested menus, a list as wide as
its button and a label that keeps to a side with room, by
[a stylesheet](examples/anchors/anchors.css):

```sh
cargo run -p scenery_ui_winit --example anchors --features hot-reload
```

[`messages`](examples/messages/app.rs) is a list of 50,000 rows of
differing heights, of which only those near the view are nodes:

```sh
cargo run --release -p scenery_ui_winit --example messages
```

`Window::run_app` takes an `App` instead, for one that has time pass
between frames or paints surfaces, as
[`scenery_player`](../scenery_player/README.md) does.

A frame is drawn when something changed, or while the app asks for one
after another; otherwise the event loop sleeps. With the `hot-reload`
feature, for development, the window's CSS files are read again as they
change, and what is wrong in one is printed to stderr. With the `devtools`
feature, also for development, F12 opens developer tools beside the
window's nodes: see
[`scenery_ui_devtools`](../scenery_ui_devtools/README.md).

Stylesheets' `@media (prefers-reduced-motion: reduce)` follows the system's
setting as it changes: on Windows and macOS, and on Linux through the
desktop's settings portal, with the `a11y` feature.

With the `a11y` feature, on by default, screen readers and other assistive
technology are told what is in the window and can use it, through
AccessKit. It costs nothing at run time until one asks.

With `text-input` and `clipboard`, both on by default, there are fields to
type into, by keys or input methods, and text can be selected, copied and
pasted.

Text is set in the system's font, and `font-family` lists others as in CSS.
To bundle a font, give the window its file and name it, as with `@font-face`:

```rust
Window::new("Notes", (320.0, 200.0))
    .font(include_bytes!("../fonts/Inter.ttf"))
```

```css
.app { font-family: Inter, system-ui; }
```

A font that scenes use too is registered once for both, with
`scenery_ui::scenery_text::fonts::register`, before opening the window.

The system's fonts draw what it lacks, such as emoji and Chinese. They are the
`system-fonts` feature, on by default; without it the first font bundled is the
default. Building it on Linux needs fontconfig's development files
(`libfontconfig1-dev` on Debian and Ubuntu).

Not yet: several windows, and files dragged in.
