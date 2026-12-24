# scenery_ui_devtools

Developer tools for [`scenery_ui`](../scenery_ui/README.md), as browsers have
them, built with it. For development: leave them out of what you ship.

A window opened by [`scenery_ui_winit`](../scenery_ui_winit/README.md) has
them with its `devtools` feature:

```sh
cargo run -p scenery_ui_winit --example messages --features devtools
```

| Keys, with Cmd as with Ctrl | |
| --- | --- |
| F12, Ctrl+Shift+I | Opens and closes the panel |
| Ctrl+Shift+C | Picks a node: the one under the pointer is highlighted, and a click selects it |
| Escape | Stops picking |
| Arrows, in the graph of frames | Look into the next frame, or with Shift into more |
| Arrows, in the tree | Select the next node, open and close |

- **Elements** has the tree of nodes and, for the selected one, its states,
  handlers, boxes, what it draws, and its properties with what sets each.
  Type another value and press Enter to change it there: for every node its
  rule applies to, or for the node alone if it is set in Rust. A new
  property goes in the field at the top, as `name: value`. The files aren't
  written.
- **Rendering** has how long each frame took and which nodes it did again.
  Click a frame or drag over several to look into them, and turn the wheel
  to zoom, or with Shift to pan. Escape goes back to the last frames.
  The times are the CPU's, without event handlers. *Render (CPU)* is drawing
  the window: all of it with `vello_cpu`, but only readying and submitting
  the work with a GPU, whose own time isn't told yet.
  A table tells how many nodes were done again and how often. Point at a
  row to see them, and click it to select one after another. It can also
  flash what changes over the window.

The panel is at the right or the bottom, and its edge can be dragged. The
application is laid out in what is left.

Another host draws and feeds a `DevTools` itself: see its documentation, and
`tools.rs` in `scenery_ui_winit`. What the tools show they ask of
`scenery_ui::devtools`, whose answers can also be written as text.
