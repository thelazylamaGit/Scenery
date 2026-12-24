# scenery_ui_devtools

Developer tools for [`scenery_ui`](../scenery_ui/README.md), as browsers have
them, built with it. For development: leave them out of what you ship.

A window opened by [`scenery_ui_winit`](../scenery_ui_winit/README.md) has
them with its `devtools` feature:

```sh
cargo run -p scenery_ui_winit --example messages --features devtools
```

Ctrl+Shift+C (or Cmd+Shift+C) starts picking a node: the one under the
pointer is highlighted, with its content, padding, border and margin, and a
click selects it. Escape stops.

Another host draws and feeds a `DevTools` itself: see its documentation, and
`tools.rs` in `scenery_ui_winit`. What the tools show they ask of
`scenery_ui::devtools`, whose answers can also be written as text.
