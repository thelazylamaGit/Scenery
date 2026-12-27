# scenery_ui

A retained UI framework, drawn through `scenery_render`, so every backend
draws it, the CPU included. Its design, and the order it is built in, are
in [docs/scenery-ui.md](../../docs/scenery-ui.md).

Built so far (step 1, the core):

- `arena`: the storage nodes live in. Values stay at the same address for
  as long as they live, keys are 8 bytes (`Option` of one too), a stale
  key resolves to nothing, and removed values stay readable until
  `recycle`, once per frame, drops them and reuses their slots.
- `Ui`: windows, each with a root; nodes (`Div`,
  `Text`, `Custom`) linked as trees, each record one cache line; mount,
  move (keeping state, across windows) and remove, refused with
  a `TreeError` rather than a panic; preorder walks over the links; dirty
  flags marked up to the first ancestor that already knows.
- Builders: `div()`, `text(..)`, `custom(widget)` and strings, through
  `IntoNode`.
- `harness::Harness`: one window, no event loop or GPU, and an outline of
  the tree for tests.

Step 2, layout, text and paint:

- Layout through cephal (block and flex), its tree traits over the arena;
  text measured through `scenery_text`.
- `style::BoxStyle` and `style::TextStyle`: computed styles, which the
  passes read.
- Compose (places snapped to device pixels), per-node recordings kept
  until they change, damage per window, and `Ui::paint` assembling a
  window into any sink.
- `surface()`: a box the host paints into, such as a movie's;
  `canvas(..)`: one drawn by a closure; `Widget::measure` and
  `Widget::paint` for custom nodes.

Step 3, input:

- `Ui::input` takes a window's events (`ui-events`' pointer and keyboard
  events, text, drags and focus) and sends them down to their target and
  back up, as the W3C's.
- Handlers on any node (`.on_click(..)`, `.on_pointer(..)`, `.on_key(..)`
  and more, with `_capture` forms), and methods on `Widget`. They get an
  `EventCx`: the pointer in their own space, propagation, capture, focus,
  repainting all or part of a node, and `defer` for changing the tree.
- `Ui::hit_test`, hover and pressed state, pointer capture, focus with
  Tab, focus scopes and disabled subtrees.
- `harness::Harness` has a mouse and a keyboard.

Step 4, styles:

- `style::Style`: CSS's properties as typed values, with `.hover(..)` and
  the other states, variables (`var("surface")`) and inheritance; set on
  the builders (`Styled`), with Tailwind's names as shorthands
  (`Tailwind`). `examples/transport.rs` shows it.

- Stylesheets: `include_css!("file.css")` and `css!("..")` make a
  constant of each class, for `.class(css::button)`, with selectors,
  `:root` variables and `@media`; a mistake in the CSS doesn't compile.
  The properties and the CSS reader are in `scenery_ui_style`, the macros
  in `scenery_ui_macros`.

Step 5, signals, behind the `reactive` feature (on by default):

- `RwSignal`, `Memo`, `Effect` and `Selector`; text, properties, classes
  and `set_disabled` take closures that follow them, and `show` and `each`
  have nodes come and go. `NodeRef` names a node for the rest of its
  component. `Ui::mount_view` mounts a component.
- The `hot-reload` feature reads CSS files again as they change.

Step 6, accessibility:

- Screen readers and the like are told of nodes by what they are and do:
  text, buttons (focusable and clickable), what is disabled or focused.
  The builders add `.role(..)`, `.aria_label(..)`, `.aria_checked(..)` and
  `.aria_selected(..)`; a `Widget` describes itself, and things in it that are
  no nodes, in `Widget::accessibility`.
- A host passes on `Ui::take_access_update` after each frame, and what is
  asked for as `Input::Access`.

Text input, behind the `text-input` feature (on by default):

- `text_input()` is a field to type into, of one line or, with
  `.multiline()`, several. `.value(bind(signal))` keeps its text and a signal
  the same; `.on_change(..)` and `.on_submit(..)` hear what is typed. Text in other nodes can be selected and copied, unless
  `user-select` says otherwise, by a drag over any of a page, as on the web.
  It is inherited: an application of controls puts `user-select: none` on its
  root, and `user-select: text` on what is to be read or copied.
- A host passes on `Ui::take_clipboard_request` after each input, and places
  an input method's window by `Ui::caret`.

Step 7a, transitions:

- `transition` and its longhands, in CSS or by `.transition([..])`, move
  colours, lengths, opacity, shadows and the like to their new values, and
  turn as CSS says when interrupted. `Ui::next_frame` gives when the next
  frame is wanted, a delay's end included.
- `@starting-style` gives what a node fades or grows from when it appears,
  and `display` in a `transition` with `allow-discrete` keeps one that is
  going away until its transition ends (step 7b).
- `@media (prefers-reduced-motion: reduce)` applies once a host says so by
  `Ui::set_reduced_motion`.
- The `devtools` feature, for development, says what is moving
  (`Ui::motions`), and slows or pauses the UI's motion
  (`Ui::set_motion_rate`).

Step 8, popovers and dialogs, over everything in their window:

- `.popover(Popover::Auto)` has a div open as one, and
  `.popover_target(menu)` has a button open and close it, `menu` being the
  div's `NodeRef`. Escape, a press outside it or another popover closes it;
  `Popover::Manual` stays, and `Popover::Hint` is for tooltips.
- `dialog()` keeps the rest of the window out of reach while it is open.
- `.open(bind(signal))` keeps a signal and whether either is open the same;
  `.on_toggle(..)` hears of it, and a dialog's `.on_cancel(..)` can refuse
  to close.
- `:popover-open`, `:open`, `:modal` and `::backdrop` style them, and
  `overlay` in a `transition` keeps one on top until it has faded out.
  [`examples/popovers`](../scenery_ui_winit/examples/popovers) shows all
  of it.

Step 9, what is placed by something else, and what shows as it is pointed
at:

- `position-area: bottom` puts a popover below what opened it, and
  `position-try-fallbacks: flip-block` above it where there is no room.
  `anchor-name` and `position-anchor`, or `.position_anchor(node_ref)`, name
  any other anchor; `anchor()` and `anchor-size()` use its edges and size.
- `.interest_for(tip)` shows a tooltip while the pointer rests on a node,
  the keyboard has it or a touch is held on it. `interest-delay` says how
  soon, and `:interest-source` styles the node meanwhile.
- `.popover_target_action(..)` has a click only show or only hide what
  `.popover_target(..)` names.
  [`examples/anchors`](../scenery_ui_winit/examples/anchors) has tabs with a
  sliding highlight, tooltips and nested menus.

The inspector's reading API, with `devtools`: `Ui::inspect_tree` lists the
nodes, `Ui::inspect` says all of one, with the rule each property is from and
those it overrode, and `Ui::frame_report` what the last frame did, once
`Ui::report_frames` asks. `println!("{}", ..)` writes each as text.
`Ui::set_property` changes a property where it is set. The panel that shows
all this is [`scenery_ui_devtools`](../scenery_ui_devtools/README.md).

### Styling overlay scrollbars

A scrollable box's bars are hidden until its content moves. They fade
800 ms after it stops. While a bar shows, hovering or dragging it keeps
it there, and brings it back if it was fading. Hidden, it lets the
pointer through to the content. The thumb widens under the pointer.
All of that is in the [built-in stylesheet](src/user_agent.css), which
the application's rules go over.

For a small change, set these on the container:

- `scrollbar-width: thin` for the smaller preset, or `none` for no bars.
  It picks defaults, so any size a style gives a part wins over it.
- `scrollbar-color: #888 transparent` for the thumb and the track.
- `--scrollbar-idle: 2s` for how long after the content stops its bars
  still match `:scrolling`: 800 ms unless set, and at least 100 ms. As a
  variable it reaches all inside, so on `:root` it is for every bar.

For more, style the parts:

| Part | What it is | Takes, besides `opacity` and `transition` |
| --- | --- | --- |
| `::scrollbar` | the whole strip | `background`, `border-radius`, `width`, `height`, `visibility` |
| `::scrollbar-track` | what the thumb moves over | `background`, `border-radius` |
| `::scrollbar-thumb` | what is dragged | `background`, `border-radius`, `width`, `height`, `margin` |
| `::scrollbar-button` | the arrows at the ends | `background`, `border-radius`, `color`, `display` |

A part takes `:hover` and `:active` of its own, and `:scrolling`,
`:horizontal` and `:vertical` of its bar. The states of `::scrollbar`
are those of any part. To style a part by the state of the whole bar, put
that first: `::scrollbar:hover::scrollbar-button`.

This shows the thumb on scrolling. Hovering the bar then fades in a
background and arrows:

```css
.panel::scrollbar { width: 14px; height: 14px; }
.panel::scrollbar:hover { background: #80808030; }
.panel::scrollbar-thumb { margin: auto; }

.panel::scrollbar-button { display: block; opacity: 0; }
.panel::scrollbar:hover::scrollbar-button { opacity: 1; }
```

For a bar that is always there, with its background and arrows:

```css
.panel::scrollbar {
    opacity: 1;
    visibility: visible;
    background: #80808030;
}
.panel::scrollbar-thumb { margin: auto; }
.panel::scrollbar-button { display: block; }
```

For one that hovering its area reveals too, leave it `visible` while it
is clear, so the pointer finds it:

```css
.panel::scrollbar { visibility: visible; }
```

An application's rule goes over every built-in one, whatever their
states. So one that sets `opacity` on `::scrollbar` also sets it for
`:scrolling` and `:hover`.

- **`width`** is how thick a vertical bar or its thumb is, and
  **`height`** a horizontal one, as for `::-webkit-scrollbar`. A
  thumb's percentage is of its bar, which it fills between its margins if
  `auto`; a bar is as thick as its thumb needs if `auto`. Set both, and
  name both in a `transition`, as each bar ignores the other's. The thumb
  grows inward from its margin at the right or bottom edge, and widens the strip if it
  is wider. `margin: auto` centres it instead, whatever its size.
- **The arrows** are as long as the strip is wide, and always have their
  room, so the thumb doesn't move as they fade in. A bar too short for
  both and a thumb has none. A press scrolls as an arrow key does, and
  again while held.
- **`opacity`** on `::scrollbar` is over that of its parts. None of it
  changes the content.
- **Fades** reverse from where they are. `visibility` stays `visible`
  until its transition ends, so give it the fade's duration.

Scrolling includes momentum and the spring back from an edge. The
built-in transitions are off for reduced motion. See the
[design notes](../../docs/scenery-ui.md#painted-pseudo-elements) for
timing, storage and rendering.

This crate opens no window:
[`scenery_ui_winit`](../scenery_ui_winit/README.md) does, and its `todo`
example is a small application. Next: the first
[developer tools](../../docs/scenery-ui.md#the-first-version-and-its-order).
