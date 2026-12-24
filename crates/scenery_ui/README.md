# scenery_ui

A retained UI framework, drawn through `scenery_render`, so every backend
draws it, the CPU included. Its design, and the order it is built in, are
in [docs/scenery-ui.md](../../docs/scenery-ui.md).

Built so far (step 1, the core):

- `arena`: the storage nodes live in. Values stay at the same address for
  as long as they live, keys are 8 bytes (`Option` of one too), a stale
  key resolves to nothing, and removed values stay readable until
  `recycle`, once per frame, drops them and reuses their slots.
- `Ui`: windows with a content root and an overlay; nodes (`Div`,
  `Text`, `Custom`) linked as trees, each record one cache line; mount,
  move (keeping state, across roots and windows) and remove, refused with
  a `TreeError` rather than a panic; preorder walks over the links; dirty
  flags marked up to the first ancestor that already knows.
- Builders: `div()`, `text(..)`, `custom(widget)` and strings, through
  `IntoNode`.
- `harness::Harness`: one window, no event loop or GPU, and an outline of
  the trees for tests.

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
  constant of each class, for `.class(styles::BUTTON)`, with selectors,
  `:root` variables and `@media`; a mistake in the CSS doesn't compile.
  The properties and the CSS reader are in `scenery_ui_style`, the macros
  in `scenery_ui_macros`.

Step 5, signals, behind the `reactive` feature (on by default):

- `RwSignal`, `Memo`, `Effect` and `Selector`; text, properties, classes
  and `set_disabled` take closures that follow them, and `show` and `each`
  have nodes come and go. `Ui::mount_view` mounts a component.
- The `hot-reload` feature reads CSS files again as they change.

Step 6, accessibility:

- Screen readers and the like are told of nodes by what they are and do:
  text, buttons (focusable and clickable), what is disabled or focused.
  The builders add `.role(..)`, `.label(..)`, `.toggled(..)` and
  `.selected(..)`; a `Widget` describes itself, and things in it that are
  no nodes, in `Widget::accessibility`.
- A host passes on `Ui::take_access_update` after each frame, and what is
  asked for as `Input::Access`.

Text input, behind the `text-input` feature (on by default):

- `text_input()` is a field to type into, of one line or, with
  `.multiline()`, several; `.on_change(..)` and `.on_submit(..)` hear what is
  typed. Text in other nodes can be selected and copied, unless
  `user-select` says otherwise.
- A host passes on `Ui::take_clipboard_request` after each input, and places
  an input method's window by `Ui::caret`.

Step 7a, transitions:

- `transition` and its longhands, in CSS or by `.transition([..])`, move
  colours, lengths, opacity, shadows and the like to their new values, and
  turn as CSS says when interrupted. `Ui::next_frame` gives when the next
  frame is wanted, a delay's end included.
- `@media (prefers-reduced-motion: reduce)` applies once a host says so by
  `Ui::set_reduced_motion`.
- The `devtools` feature, for development, says what is moving
  (`Ui::motions`) and what a frame did (`Ui::frame_cost`), and slows or
  pauses the UI's motion (`Ui::set_motion_rate`).

### Styling overlay scrollbars

A scrollable box shows a bar when there is content to scroll. It fades
after a pause, reappears when the content moves or the pointer enters
its strip, and widens when the pointer hovers over or drags the thumb.
The [built-in stylesheet](src/user_agent.css) sets the timings, thickness,
outer gap and corners. It turns off these transitions for reduced motion.

Hover, scrolling and pressing start revealing the bar immediately.
By default a full reveal takes 100 ms. On becoming idle the bar waits
800 ms and fades over 250 ms. Leaving during a reveal reverses it
immediately. Set `transition` on `::scrollbar` to override the fade,
including its delay on reversal. Set it on `::scrollbar:hover` to
customize the reveal. The last matching transition wins.

For a small change, set `scrollbar-width: thin` or
`scrollbar-color: #888 transparent` on the container. For more control,
style its parts. This example keeps the bar visible and animates the
thumb without changing what the pointer can grab.

```css
.list {
    overflow-y: auto;
    --handle: #8090aa;
}

.list::scrollbar { opacity: 1; }

.list::scrollbar-thumb {
    background: var(--handle);
    thickness: 5px;
    transition: thickness 150ms ease-out, background 120ms ease;
}

.list::scrollbar-thumb:hover {
    thickness: 8px;
    background: #a8b8cc;
}

.list::scrollbar-thumb:active { background: #52bfac; }
.list::scrollbar-track:vertical { background: #80808018; }

@media (prefers-reduced-motion: reduce) {
    .list::scrollbar-thumb { transition: none; }
}
```

The three pseudo-elements are Scenery extensions. All accept `opacity`
and transitions. The track and thumb also paint `background` and
`border-radius`. The thumb's `thickness` is a length across either axis,
growing inward from the right or bottom edge. Set the gap with
`margin-right` for a vertical thumb and `margin-bottom` for a horizontal
one, or use `margin: 4px` for both. Only nonnegative lengths on these
edges apply. The default gap is 3 px for `auto` and 2 px for `thin`.
The grab strip starts at 12 px or 8 px respectively and expands to fit
a wider thumb and its gap. `none` hides both bars. A part's background
overrides the inherited scrollbar colour.
Changing a part's opacity leaves the container content alone.

Use `:horizontal`, `:vertical`, `:hover`, `:active` or `:scrolling` after
the part name. For example, `.list:hover::scrollbar` follows the whole
list, while `.list::scrollbar:hover` follows just the strip. The bar
and the pressed part match `:active` until release. Scrolling includes
momentum and the spring back from an edge. See the
[design notes](../../docs/scenery-ui.md#painted-pseudo-elements) for
timing, storage and rendering.

This crate opens no window:
[`scenery_ui_winit`](../scenery_ui_winit/README.md) does, and its `todo`
example is a small application. Next: nodes
appearing and leaving (`@starting-style`).
