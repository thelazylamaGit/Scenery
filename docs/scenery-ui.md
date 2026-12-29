# Scenery UI

**Status: designed 2026-12-18; the [MVP](#steps)'s player is at editor
parity (2026-12-28).** `scenery_ui` is Scenery's retained UI framework. Its
first user is [`scenery_player`](../crates/scenery_player/README.md), which
has the features of `zgui_editor` on it. That editor, on the
[zgui](https://github.com/zortax/zgui) framework, is removed. This replaced the
"zgui now, `scenery_ui` later" order in [scenery-plan.md](scenery-plan.md)
and the editor-on-the-CPU step in [player-backends.md](player-backends.md).

Goals, in order:

1. **Retained and incremental:** a small change does small work, and an
   idle window does none.
2. **Every `scenery_render` backend,** the CPU included, from the first
   frame: the UI paints into the same display list as the movie.
3. **A pleasant API:** CSS properties for styles, with Tailwind's
   names as shorthands over them; a builder now, a DSL later; custom components as plain functions and custom widgets
   through one small trait.
4. **Lighter than zgui:** typed styles instead of a CSS cascade, and
   features for what a program doesn't need.
5. **Accessible by construction:** every node has a role and a label from
   the start.

API in this document is **proposed** except where a step is described
"as built": names change as it is built.

## Survey

Read from each project's documentation and source (2026-12-18); see
[References](#references).

| | zgui | Masonry (Xilem's widget layer) | Xilem | GPUI (Zed) | Floem (Lapce) |
| --- | --- | --- | --- | --- | --- |
| Tree | One document arena of generic elements; addresses never move | Retained tree of widgets, each a Rust type | View values diffed against Masonry's tree | Element tree rebuilt every drawn frame; state kept in entities | Retained view tree built once |
| Styling | Stylo: CSS sheets, selectors, cascade | Properties: local, layered with selectors, widget defaults | Masonry's | Tailwind-like `Styled` methods, partial `StyleRefinement`s | Builder closures, classes, state styles, transitions |
| Reactivity | Fine-grained signals (`reactive_graph`) writing node attributes | None; the app driver mutates widgets | Rebuild views, diff | `cx.notify()`, then rebuild the tree | Fine-grained signals updating views in place |
| Layout | Own CSS engine (box and fragment trees) over cephal | Widgets measure and place children | Masonry's | Taffy | Taffy |
| Paint | Own display list; damage regions; partial redraw | A scene per widget, stitched in order | Masonry's | Batched primitives (quads, sprites, paths) | Vello or others |
| Hit testing | Fragment index from layout | A widget's bounds include its children's, so a miss skips the subtree | Masonry's | Hitboxes registered while painting | Per view |
| Accessibility | AccessKit, projected from the document, changed nodes only | An AccessKit node per widget, its own pass | Masonry's | AccessKit (newer) | Partial |
| Size | About 600,000 lines in 60 crates | Mid-sized | Small on Masonry | Large, inside Zed | Mid-sized |

### What each gets right, and what we take

- **zgui** is a browser engine. Much of its machinery serves CSS
  conformance: Stylo's parallel selector matching is why its document is
  a word-sized-handle arena with a cell discipline, and CSS's box model is
  why layout keeps element, box and fragment trees. We take its
  *runtime* discipline, not its document model:
  - frames requested only by document changes, input, finished work or
    deadlines, folded into one, and an idle loop that sleeps;
  - animation in three tiers: repaint only, placement only, or full
    restyle, so a hover fade never re-lays-out;
  - damage regions and partial redraw;
  - the AccessKit projection that sends only changed nodes;
  - the stable-address arena and its end-of-frame recycling;
  - the reactive rules (one UI thread, owners for everything, work only
    at a per-frame flush).
- **Masonry** has the tree shape we want: widgets are Rust types in a
  retained tree, processed by named passes (events, then rewrite passes
  such as layout and compose, then paint and accessibility), with pointer
  capture, disabled and "stashed" subtrees, and bounding-box pruning for
  hit testing. We take its pass structure, its contexts that limit what
  each pass may do, and its hit testing.
- **GPUI** has the API people like: `div().flex().gap_2().bg(..)` and
  `.hover(|s| ..)` refinements. We take its method naming and partial
  style refinements. We don't take its per-frame rebuild of the element
  tree: it trades retained work for simplicity, the opposite of goal 1.
- **Floem** shows signals updating a retained tree in place, with no
  virtual DOM and no diffing: a closure property becomes an effect that
  sets one node's field. We take that model for reactivity; Xilem's
  view-diffing is the alternative we don't take, as it diffs on every
  change.

### Is zgui the right base?

For the frame loop, damage, animation tiers and accessibility: yes, and we
follow it closely. For the tree, styles and layout: no. A native toolkit
with typed styles doesn't need a DOM, a cascade or the three-level box
model; Masonry's widget tree, styled through GPUI's API and driven by
Floem's fine-grained signals, does the same job with far less. Forking
zgui was considered and rejected: the parts we'd replace (Stylo, its
display list and renderers) are the spine that layout, input,
accessibility, animation, scrolling and editing all depend on.

## Architecture

**A retained tree with data-oriented storage, not an ECS.** Nodes live in
one arena, linked into trees (parent, children, siblings), and passes walk
those trees over dirty nodes. Data every node has (links, flags, layout
results) sits in the node record; data only some kinds have sits in
columns by kind. That is the shape of zgui and Masonry, with storage laid
out like `scenery_2d`'s.

Why not an ECS, as `bevy_ui` is (nodes as entities with components,
systems for layout and rendering): a UI's work is tree work. Child order,
inserting and removing subtrees, bubbling events up the parents, focus
order, overlays and accessibility all walk the tree, which an ECS keeps as
`Parent` and `Children` components on the side and walks by lookups.
Interaction state that changes on every hover would move entities between
archetypes if it were components, or be ad hoc flags if not. An ECS shines
at many similar entities processed uniformly; a UI is few nodes, changed
sparsely, mostly in tree order. The canvas, which is the many-similar-
objects workload, already has its own world (`scenery_2d`).

### Crates and features

`scenery_ui` depends on `scenery_render`, `scenery_text`, cephal, kurbo,
peniko, AccessKit's vocabulary (`accesskit`) and `motiongfx_interp`
(easing and springs), and not on winit or any GPU API. Input arrives as `ui-events` types (W3C-modelled pointer
and keyboard events, with a winit adapter, `ui-events-winit`, used by
Masonry), so the player converts winit's events with an existing crate
and tests drive the UI headlessly.

`ui-events` and `ui-events-winit` are both 0.3.0 (checked 2026-12-20),
the latest release, from 2026-01-18: the adapter asks for winit 0.30.10 or later and builds against the
workspace's 0.30.13, with one winit, one `dpi` and one kurbo 0.13 in the
tree. Two faults in its touch events, there since the adapter's first
version, shape how we read them:

- **Scale factor:** a touch's state always says 1, whatever the window's,
  so `logical_point()` is wrong on a scaled display. The `Ui` divides the
  physical position by its own window's scale factor instead. Fixed on
  upstream's main (2026-06-17), not yet released.
- **Pointer IDs:** the first touch can get the ID reserved for the
  primary pointer, which is also the mouse's. The `Ui` tells pointers
  apart by ID and type together. Still so on main.

It translates no IME, focus or file-drop events. The player converts
focus itself; IME and file drops wait for a widget that takes them.
Upstream's main adds IME events (`ui_events::text`), so our
text events keep its names, to be replaced by its types once released.

| Feature | Default | What it adds |
| --- | --- | --- |
| `reactive` | yes | Signals and closure properties (`reactive_graph`, behind our own wrapper) |
| `a11y` | yes | The platform's accessibility adapter: on the host and the player, not here ([below](#accessibility-as-built)) |
| `widgets` | yes | The built-in widgets (button, slider, popover, menu, …) |
| `hot-reload` | no | Watch stylesheets and restyle on change; development only ([below](#hot-reload)) |
| `devtools` | no | The inspector and its instrumentation; development only ([below](#developer-tools)) |
| `text-input` | yes | Editable text, IME, selection, clipboard |

Without `reactive`, properties are set through handles; everything else
works the same.

### The node tree

- **Storage:** a chunked arena with stable addresses, as zgui's: chunks
  are allocated whole and never move, so a node stays at one address
  while others are inserted, and passes can later hand nodes to worker
  threads. Keys are 8 bytes (slot, generation, arena identity), with a
  niche so `Option<NodeId>` is 8 bytes too. Removal is deferred to the end
  of the frame, so a key never changes meaning within one. Done
  (2026-12-18, `scenery_ui::arena`): zgui's design in safe Rust, a `Vec`
  of boxed chunks rather than `zgui-arena`'s uninitialised blocks. Reading
  while the arena grows, from other threads, would need zgui's
  `UnsafeCell` blocks; that waits for parallel passes that need it.
- **Links:** parent, first child, last child, previous and next sibling,
  so inserting, removing and reordering are constant time.
- **Node record:** plain data and flags only (no `RefCell`), so a node is
  safe to read from several threads; anything else lives in side columns
  by kind. One flags word holds the dirty bits (style, layout, transform,
  paint, accessibility) and the interaction state (hover, active, focus,
  focus-visible, disabled).
- **Node kinds** are few and stored as data, not trait objects: `Div`
  (a box, like `div`), `Text`, `Image`, `Surface` (a host's own content, such as a `scenery_render::Movie`
  painted in place: the player's preview), and `Custom` (a boxed
  [widget](#custom-widgets)). Components are functions that build these,
  so they cost nothing at run time: most of a UI is plain boxes and text,
  never a virtual call.
- **Roots:** one arena per `Ui`, with a root per window. Popovers,
  dialogs and tooltips are not under a root of their own: they stay where
  they are declared, and are shown in the window's
  [top layer](#the-top-layer).
  A subtree moves between roots, windows included, by changing its parent,
  keeping its state, signals and focus: the basis for docking and
  tear-off windows.
- **Order within a parent:** tree order, with an optional `z_index` that
  sorts siblings when the frame is assembled; no global stacking contexts.

### Passes

Run by `Ui::frame`, only over dirty nodes, in this order:

1. **Input:** hit test, update interaction state, dispatch handlers
   (bubbling from the target to the root; `stop_propagation`).
2. **Reactive flush** (`reactive`): run effects woken by handlers or
   timers; they set node properties and mark dirty bits.
3. **Style:** resolve each dirty node's style from its base style, its
   state refinements and the theme's tokens; inherit text properties.
4. **Layout:** cephal over the tree (block, flexbox and grid,
   incremental), with text measured through `scenery_text`.
5. **Compose:** world transforms and clip and hit bounds (a node's bounds
   include its descendants', as Masonry's), top-down; scrolling and
   placement-only animation stop here.
6. **Paint:** each dirty node re-records its own `DisplayList`; the frame
   is assembled by replaying recordings in paint order into the window's
   display list. A frame's damage is the union of changed nodes' old and
   new bounds.
7. **Accessibility** (`a11y`): changed nodes projected into an AccessKit
   `TreeUpdate`.

A pass may request work from a later one; a request for an earlier one
reruns from there, with a cap, as Masonry does. Each pass gets a context
that allows only what it may do (a paint context can't mark layout dirty).

### Styles

**CSS first, Tailwind on top** (decided 2026-12-19). The core is CSS's
properties, under their CSS names and with CSS's values, written as Rust
methods or as CSS text ([stylesheets](#stylesheets)); Tailwind's names
are shorthands over them, as Tailwind itself compiles to CSS. GPUI does
the opposite (Tailwind-named methods are its whole API, with no CSS
names and no stylesheets); CSS first keeps one vocabulary for code,
stylesheets, devtools and anything copied from the web.

- **One table of properties.** Each supported property is declared once:
  its CSS name, value type, initial value, whether it inherits and which
  [animation tier](#animation) it changes. The table generates the
  `Style` methods (snake case: `padding`, `border_top_left_radius`,
  `background_color`), the stylesheet parser's property list, transitions'
  interpolation and the devtools' property view, so Rust and CSS always
  support the same set.
- **Values are CSS's types:** lengths (`px`, `rem`, `%`, `em`), colours,
  `var(--token)` references, keywords as enums.
- **Shorthands** are one-line functions setting core properties, in
  their own module, adding no property the core lacks. They take Tailwind
  as a guide, not a spec: what reads best in Rust wins. Fractional steps
  are arguments, not names (`.py(0.5)`, never GPUI's `py_0p5()`, one
  generated method per step).
- **The exact syntax is open** and settles by trying it on the player's
  controls in step 4. Candidates for vertical padding of 2 px:
  - CSS's shorthand as a tuple of one to four values, in CSS's order:
    `.padding(px(2.0))`, `.padding((px(2.0), px(8.0)))` (vertical,
    horizontal);
  - per axis: `.padding_y(px(2.0))`, or CSS's own logical properties
    `.padding_block(..)` and `.padding_inline(..)`;
  - Tailwind's names with the scale step as an argument: `.py(0.5)`.

  Leaving one side unchanged can't be written with `_`, which Rust
  allows only in patterns, so a form like that needs `Option`s or the
  per-axis methods.

Both produce the same `Style`:

- **`Style`** groups layout (display, flex, grid, size, spacing), box
  (background, border, radius, shadow, opacity, transform) and text
  (font, size, weight, colour, line height) properties. Shared styles are
  interned by content, so a thousand identical buttons share one; a
  node's animated values live in its own override column (zgui's repaint
  path), never in the shared style.
- **Radii are per corner** from the start, as CSS's
  `border-top-left-radius` and Tailwind's `rounded-tl-*`, with
  `rounded_*` setting all four. They paint as `scenery_render`'s
  `RoundedBox`, fitted as CSS fits them, which every backend draws as a
  box, never a path ([render.md](render.md#per-corner-radii-2026-12-19)).
- **States** as partial refinements: `.hover(..)`, `.active(..)`,
  `.focus_visible(..)`, `.disabled(..)`, plus `.dark(..)` for the colour
  scheme. The full cascade stays out; stylesheets get
  [a few selectors](#selectors).
- **Classes:** a reusable style is a `Style` value (or a function
  returning one) applied with `.style(..)`, or a class from a stylesheet
  applied with `.class(..)`. `include_css!` generates a name for each
  class, so a mistyped one doesn't compile and nothing is looked up by
  string at run time.
- **Tokens and themes:** colours, spacing, radii and fonts are named
  tokens resolved at style time; changing the theme or the system's colour
  scheme marks styles dirty. The editor's dark and light palettes move
  here.
- **Inheritance** (decided 2026-12-19): CSS's, which needs no selector
  matching, as a node's style is resolved from its own declarations and
  its parent's resolved style:
  - **Text properties:** colour, font family, size, weight and style,
    line height, letter spacing, text alignment, white space.
  - **`currentColor`,** so borders, outlines and icon fills follow the
    text colour, and an icon button's hover changes one property.
  - **Custom properties (tokens) inherit,** as CSS's do: a subtree can
    set `--accent` or `--surface` for scoped theming (a light card in the
    dark editor) with no selectors.
  - **`color-scheme` and direction,** for a dark subtree in a light
    window and right-to-left layout later.
  - **Visibility, pointer events and cursor** inherit; **disabled**
    propagates through the interaction state, so disabling a panel
    disables its controls, as a disabled `<fieldset>` does.
  - **`inherit`, `initial` and `unset`** keywords on any property, from
    the property table.
  - **Group states,** Tailwind's `group-hover`: a node marked as a group,
    and `.group_hover(|s| ..)` (and the other states) on its descendants.
    The same as `.group:hover .child` in a stylesheet, and matched and
    restyled by the same code ([selectors](#selectors)).

  Inherited properties are kept in a shared struct apart from the rest,
  as Stylo's style structs are: a node overriding none points at its
  parent's, so a panel's labels share one text style. A parent's
  inherited change restyles the nodes beneath it, a walk that can stop
  at those overriding what changed.
- **Units:** CSS's, in logical pixels (`px(6.0)`, `pct(50.0)`,
  `rem(1.0)`); the Tailwind helpers use Tailwind's spacing scale
  (`.p(4)` is 16 px).

#### Backgrounds

`background-color` and `background-image` are two properties, and
`background` sets both, as in CSS: a colour alone takes gradients away, and
`background-color` leaves them.

```css
.fade { background: linear-gradient(to top, black, transparent), var(--surface); }
.fade:hover { background-color: var(--surface-hover); } /* keeps the gradient */
```

```rust
div().background(var("surface"));
div().background((
    linear_gradient([Color::BLACK, Color::TRANSPARENT]).to(Side::Top),
    var("surface"),
));
radial_gradient((Color::WHITE, stop(var("mid")).at(pct(30.0)), Color::BLACK))
    .circle()
    .at(pct(25.0), pct(50.0));
```

- **Gradients** are [CSS Images 3](https://www.w3.org/TR/css-images-3/#gradients)'s:
  linear, radial and conic, repeating or not, with colour hints, stops of
  two places, and stops past either end. Lengths, angles, positions and
  colours can each be a variable. `Gradients`, `Gradient` and their parts
  are the values as set; `BoxGradient` is one worked out, whose `place`
  gives the renderer's gradient for the box it is in.
- **A box is one fill,** however many gradients it has:
  [several gradients in one fill](render.md#several-gradients-in-one-fill),
  with the colour in the lowest one's stops.
- **They are placed in the padding box and drawn under the border,** as
  `background-origin` and `background-clip` are unless set.
  `background-clip` can be `padding-box`, to stop at the border;
  `content-box` and `background-origin` aren't there. Under a
  translucent border CSS shows the next tile there, where here the
  gradient's ends go on, until backgrounds tile.
- **They switch, not blend,** in a transition, as in browsers. The colour
  under them blends.

Not supported, and reported where a stylesheet has them:

- `url()` and other images, and all of `background` but gradients and a
  colour.
- `in oklab` and the like: gradients are mixed in sRGB. A colour written in
  another space is converted to it first, where CSS Images 4 would mix
  in Oklab.
- A variable that holds a whole gradient. One alone in a gradient's first
  place is a colour, not an angle: `linear_gradient(..).angle(var(..))`
  takes one.

Setting both properties costs `background` one more declaration than when it
was only a colour. By callgrind (`scripts/callgrind/ui`), building 0.2 to
0.4% more instructions, and changing one colour 340 to 680 more (2.3 to
4.3%); `background_color` alone has none of that. Frames that change no
colour, and painting, are the same.

##### Tiled backgrounds (planned)

`background-size`, `background-position` and `background-repeat`, each a list
beside `background-image`'s, starting again if it is shorter, as CSS has them.
What is built leaves room for them:

- **Style:** three more properties, holding `List`s as transitions' do.
  `background` sets them too, and reads `position / size repeat` in each
  layer. A position is read as a gradient's `at` is. A `none` among other
  layers paints nothing but has a place in the lists, so `Gradients` then
  has to keep it: today `background` drops it, and `background-image`
  refuses it.
- **Placing:** a gradient has no size of its own, so `auto`, `cover` and
  `contain` are the whole padding box. `BoxGradient::place` is given the tile
  rather than the padding box, and is otherwise the same.
- **Renderer:** a tile in `PlacedGradient` (its rectangle, how far apart they
  are, and which ways they repeat), `None` for a gradient that covers all it
  fills. The wgpu shader moves the point it samples into the tile and shows
  nothing between tiles, for one more record. The Vello backends draw a tile
  once and repeat it as an image where its edges fall on whole pixels, and
  otherwise once for each tile. `lay_over` puts the colour under a tiled
  gradient that leaves gaps as a gradient of its own.
- **A gradient that isn't tiled must cost what it does now,** by callgrind.
- **`repeat` is what CSS has unless set,** so a gradient under a translucent
  border then starts again there.

#### Calculations

`calc()`, `min()`, `max()` and `clamp()` (built 2026-12-25) work out a
length, percentage, angle, time or number from others, in stylesheets and
in Rust:

```css
.panel { width: calc(100% - 2 * var(--gap)); }
.text { max-width: min(100%, 600px); }
```

```rust
div().width(pct(100.0) - 2.0 * var("gap"));
div().max_width(min(pct(100.0), px(600.0)));
```

- **They are taken wherever a value is worked out:** each property that
  takes a length, percentage, time or number, the parts of shadows,
  gradients and transitions, and variables. Colours' own functions and
  `cubic-bezier()` take plain numbers only.
- **Kinds are checked as CSS's types are:** a stylesheet that adds a
  length and a number is an error where it says so, and Rust panics where
  it is written. What a variable holds is only known at a node; one of the
  wrong kind unsets the property.
- **A result out of a property's range becomes the nearest in it,** so
  `calc(10px - 50px)` is a width of 0. The same written plainly (`-40px`)
  is an error.
- **Steps, not a tree:** a `Calc` is its steps in postfix order, so a
  stylesheet's is one `static` and Rust's one allocation. What comes to
  one value wherever it is used is read as that value.
- **Three stages:** a style adds up all it knows (`em`, variables), which
  leaves a plain length or percentage unless both are in it. Only those
  reach layout, as `Dimension::Calc`, where cephal asks for their length
  by a `CalcId` once it knows the whole: it names the interned layout, or
  the node a transition moves, and which of its calculations it is.
- **Pixels and percentages blend** in a transition through one: halfway
  from `20px` to `100%` is `calc(50% + 10px)`, and follows the box it is
  in on the way.
- **A gradient's place from any side** is one: `right 10px top 5px` is
  `calc(100% - 10px) 5px`.

A `Dimension` is still two words, but no longer `Copy`, so copying and
dropping a style checks each of its 15 lengths. By callgrind
(`scripts/callgrind/ui`), with no `calc()` in the tree, restyling a node
costs 560 to 940 more instructions (3.4 to 5.6% of a frame that changes
one colour), building 1.3 to 1.5% and a resize 1%. Frames that style
nothing cost the same.

Not built: `round()`, `abs()`, trigonometry and the rest of CSS's math;
`infinity`, `pi` and the like; and more than 256 steps in one.

#### Stylesheets

CSS text, so declarations can be copied from the web and design tools,
parsed with `cssparser` (the standalone parser Stylo itself uses) into
the typed `Style`:

```css
/* controls.css */
.chip {
  padding: 2px 8px;
  border-radius: 9999px;
  font-size: 12px;
  background: var(--surface);
}
.chip:hover { background: var(--surface-hover); }
.chip:focus-visible { outline: 2px solid var(--accent); }
```

- **Declarations** work as written for every supported property; the
  supported set is documented and grows as needed.
- **Selectors** are a chosen few ([below](#selectors)). Tokens are custom
  properties (`var(--surface)`), set by the theme on `:root` and
  overridable on any node for its subtree, as they inherit.
- **`@media`** takes `min-width` and `max-width` of the window, which the
  editor's bar needs to drop items in narrow windows.
- **Anything unsupported is reported,** naming the property or selector,
  rather than silently ignored: a compile error for stylesheets parsed at
  build time, a warning for those loaded at run time.
- **Including one:** `include_css!("controls.css")`, or `css!(r"..")`
  for CSS in the Rust file, parses the file at
  compile time and generates the typed styles as Rust code, so release
  binaries contain no parser and no CSS text and do no parsing at
  startup.

#### Selectors

Decided 2026-12-20, replacing "no selectors": most styles don't need
them, but some, such as `.row:hover .delete`, read best as one.

| Form | Example |
| --- | --- |
| Classes together | `.button.primary` |
| Its state | `.button:hover`, `:active`, `:focus-visible`, `:disabled` |
| Inside | `.panel .button` |
| Direct child | `.toolbar > .button` |
| An ancestor's state | `.row:hover .delete` |
| First or last child | `.item:first-child`, `.item:last-child` |

- **Matching is narrow.** Rules are grouped by the classes their last part
  names, at compile time. A node looks only at its own classes' rules, and
  at its ancestors only if one of those rules names any.
- **Restyling is targeted.** A class or state that some selector uses on
  an ancestor is known from the rules. When a node gains or loses one,
  only descendants whose rules name it restyle.
- **`:first-child` and `:last-child`** compare the node with its parent's
  first and last links. When those change, the children that were or
  became first or last restyle: at most four nodes however long the list.
  Every child counts, as in CSS, a `display: none` one too.
- **Conflicts follow CSS:** the more specific selector wins, then the
  later rule. Styles set in Rust beat stylesheets, as a `style` attribute
  does.
- **Planned** with [components](#reusable-components): `:not()`, `:is()`,
  `:checked`, `:state()`, `::part()` and the web's names for controls' parts.
- **`:has()`** asks what is in a node: [as built](#has-as-built).
- **Not supported:** `:nth-child`, `+` and `~`, by which a node depends on
  its siblings, and any attribute but `[interestfor]`.

Often something simpler does: `color` with `currentColor` for a button's
icon, a token set on one panel, `gap` for the space between items.

#### Hot reload

Development only, behind the `hot-reload` feature (built 2026-12-21):

1. `include_css!` also passes on the file's path, which is dropped while
   compiling unless the feature is on.
2. `Ui::hot_reload` has the system tell it of changes in the folders of
   the sheets its nodes use (`scenery_watch`, which scenes' files share, over
   the `notify` crate), so nothing runs until there is one. A thread reads the file that changed, once it has been
   left alone for 50 ms, and calls the program back: with the mistakes, if
   there are any (the styles then stay as they were), or to ask its window
   for a frame.
3. That frame puts the new rules in the sheet's place. Classes keep their
   numbers by name, so the constants compiled into the program still hold;
   a new class can be named by rules, but not from Rust until a build.
4. Nodes with any of the sheet's classes are styled again, and the roots if
   the sheet was added to the `Ui`: the change shows without rebuilding or
   restarting, and the application keeps its state.

Folders are watched rather than files, as many editors save by putting a
new file in the old one's place. CSS in a `css!` isn't reloaded, as it is
part of a Rust file. No program in the repository turns this on yet: the
first is step 5's standalone window.

Other builds pay nothing: the thread, the parser and the paths are
compiled out, and a sheet's rules are read straight from the program. Styles written as Rust methods are code and need a
rebuild; keeping a component's look in its stylesheet and its structure in
Rust is what makes it reloadable. Reloading Rust code itself is a separate,
development-only tool (Dioxus's `subsecond` hot-patching) and isn't
planned.

#### Container queries (planned)

`@container (min-width: 400px)` asks how wide the box around a node is, not
the window, so a panel lays itself out by the room it was given. Not
scheduled; most useful once panels can be resized.

- **A query answers from layout, which comes after styles.** So a frame
  that resizes a container styles what is in it again and lays that out
  again. `container-type: inline-size` keeps this from going round: such a
  box's width can't depend on what is in it, so one pass from the outside
  in settles it.
- **What is there:** `@media`'s conditions and its way of finding the
  classes a new width restyles, asked of a container rather than a window.
  **What isn't:** that containment in layout, and going back to styles
  within a frame.
- **First:** `container-type`, `container-name` and widths; heights,
  `cqw` and the like as they are needed.
- **`@container anchored(..)` is added as soon as these are there,** for
  [anchors](#anchors-as-built). It needs no containment, but the same way
  back to styles.

#### Why not Stylo

zgui styles with Stylo, Firefox's engine, which gives full CSS: the
cascade, every selector, `calc`, media and container queries, keyframes,
and run-time stylesheets. Rejected for `scenery_ui`:

- **Size and build:** `stylo` 0.19 is about 133,000 lines, `zgui-style`
  pulls in 176 external crates, and Stylo's build script runs Python and
  Mako templates to generate its property code, so every build machine
  needs Python.
- **Architecture:** parallel selector matching shapes the whole document
  (zgui's `zgui-dom` says so): word-sized handles, cell-only fields and
  atomics, interned names, and an invalidation engine to work out what a
  change reaches.
- **Its value is compatibility with CSS you don't control** (web pages,
  existing stylesheets; a renderer for arbitrary web content, as Dioxus's
  Blitz is). In `scenery_ui` all CSS is ours, so the subset above gives
  most of the benefit (copied declarations, plain CSS files, hot reload)
  without the engine.

### Text

A `Text` node keeps a `scenery_text::Paragraph`, shaped again only when
its text, style or the fonts change. Layout asks for up to three sizes (on
one line, a line for each word, and the width it gets), and each is the
same shaped text broken again. It is painted through `Sink::glyphs`, as
scene text is. One `FontSystem` per `Ui`. Editable text is the
`text-input` feature ([alongside the steps](#alongside-the-steps)).

Before 2026-12-23 it kept two sets of placed glyphs, each shaped on its
own. Keeping the shaped text instead, in instructions:

| | Two layouts | One paragraph | |
| --- | --- | --- | --- |
| Building the editor window | 32,526,120 | 19,360,594 | −40% |
| A frame that changes a value's text | 87,377 | 53,858 | −38% |
| A letter in one of 100 `Text` nodes that wrap | 800,814 | 470,966 | −41% |
| Moving a row of 1,000 | 4,737,360 | 4,007,309 | −15% |
| Memory of a short label's node | 3.9 kB | 5.0 kB | +1.1 kB |
| Memory of a node with 100 letters on three lines | 28.4 kB | 12.9 kB | −54% |

Recording text again takes about 90 instructions more for each glyph, read
from the shaper's clusters, so it is done less (2026-12-24). A node is
recorded again for its new size in whole pixels only if it draws something
that has that size, such as a background. Text goes by its exact width: a
line isn't a whole number of pixels tall, so moving a list used to record
about 400 of its 1,000 labels again for nothing. Its exact width is also
what it is painted in. In whole pixels a label could come out narrower than
its text, and wrapped.

How glyphs are drawn is the renderer's text method
([scenery-plan.md](scenery-plan.md)), not the UI's. UI text is small,
static and axis-aligned, which suits a **bitmap glyph atlas** on the
wgpu backend: glyphs rasterised once per size (with hinting, so 11–14 px
text is crisp) by swash or skrifa, packed with etagere and drawn as
instanced quads. That is what zgui does (`zgui-atlas`,
`zgui-render-wgpu`), and what browsers, GPUI and glyphon do. Not MSDF:
at UI sizes distance fields look softer than hinted bitmaps and can't
hint; their strength, text sharp under scale and rotation, is what Slug
covers for scene text, exactly. If a case for MSDF appears (heavy
zoomed text with no Slug yet), `fdsm` is the pure-Rust generator, with a
skrifa importer (`fdsm-skrifa`). The CPU backends draw glyphs
themselves and need none of this. The atlas comes before scrolling
([alongside the steps](#alongside-the-steps)): until then UI text draws as
scene text does. Which method a run
uses, and how features and run-time choice divide it, is
[render.md](render.md#text-methods-planned-2026-12-19-decided-2026-12-22)'s: `Text` nodes ask
for the atlas.

### Input, focus and keyboard

- **Hit testing:** front to back over the top layer, then the window's
  root, skipping any subtree whose bounds miss and respecting clips;
  `pointer_events(None)` opts a node out, as CSS's. Exact shapes
  (rounded corners, paths) use kurbo's `contains` on the node's shape.
- **Hit bounds, as Masonry's:** compose gives each node bounds covering
  its border box and its descendants' (border boxes, not ink: shadows
  aren't hit, as in CSS), kept up to date only where subtrees moved. They
  must include descendants because a child can reach outside its parent
  (negative margins, overflow), and a test that pruned by the parent's
  box would miss it. Walking the tree gives paint order and clips for
  free.
  - *Not gpui's* hitboxes registered while painting: they assume every
    element paints every frame, and ours keep recordings.
  - *Not zgui's* index (`zgui-layout/src/fragment/hit/index.rs`): an
    R-tree per coordinate system, with paint-order keys, clip chains and
    rebuilds once a quarter of it has changed. It costs log n whatever
    the tree's shape, but rebuilds order and clipping the tree already
    gives us, in far more code.
  - *The weak case* is a parent with thousands of direct children: the
    test is linear in them. Dense content such as a track's keyframes
    is one custom node testing its own items. Everything goes through
    `Ui::hit_test(window, point)`, so a spatial index for wide parents
    can be added later without changing the API.
  - *From zgui:* a generation counter, so a pointer that hasn't moved is
    tested again only after places changed.
  - *Measured* in `scripts/callgrind/ui` at editor size and on a parent
    with 10,000 children.
- **Dispatch phases:** as the W3C's: capture (root to target), then
  target, then bubble (target to root), with `stop_propagation` and
  `prevent_default`. Most handlers bubble; capture is there from the
  start, as adding a phase later changes when existing handlers run.
- **Pointer capture:** a node that takes the pointer on press receives
  its moves and release until it lets go; losing it sends `Cancel`.
- **Event types** cover mouse, pen and touch (`ui-events`), text input
  and IME composition (the focused node reports its caret rectangle, for
  the IME window), and drag and drop, even where the MVP handles only
  some, so later widgets add handlers rather than change the dispatch.
- **Focus:** tab order follows the tree; `focusable(true)`, focus traps
  for popovers, `focus-visible` only after keyboard navigation. Enter and
  Space press the focused button.
- **Shortcuts:** key handlers on any node, bubbling as pointer events do;
  the root's catch application-wide keys (the editor's J/K/L map).

#### Zoom

Built 2026-12-27, as a browser's: Ctrl (Cmd on macOS) with `+`, `-` or the
wheel steps through Chrome's levels, a quarter to 5 times, and with `0`
goes back.

- **It is the window's scale,** which layout, painting, input and assistive
  technology already went by, for displays of other scales. `Ui` holds what
  the host gave (`set_viewport`) and the zoom apart, and works with the two
  as one, so a window drawn at twice the zoom is the same as on a display
  of twice the scale. `Ui::viewport` is as zoomed: hosts turn the UI's
  coordinates into the window's by it, not by the display's scale.
- **`Ui` does it, not the host,** as an input's default action beside
  scrolling, which it takes the place of with Ctrl held. So any host has
  it, and a timeline that zooms itself prevents it. The developer tools'
  panel is a `Ui` of its own, and zooms apart from the application.
- **Each level lays out and draws the whole window.** It isn't for
  animating.
- **An application can turn it off,** with `Ui::set_user_zoom` or the
  host's `Window::user_zoom`, and still zoom by `Ui::set_zoom`: one with a
  zoom menu of its own, or `scenery_player`, whose timeline has the keys and
  the wheel. It is the web's `user-scalable`. An editor that zooms its canvas
  with the wheel needs no switch, only `prevent_default` there.
- **`on_zoom`** tells a node how far its window is zoomed now, whoever
  zoomed it. The web has only `resize` for it. It is told once for each
  change, to every node that has it, so nothing keeps a list of them.
- **`ZoomIndicator`**, of the styled components, shows it in the corner for
  two seconds after each change, and a click on it puts it back. It appears
  at once and fades out, but goes at once at 100%, which it never says. An
  application adds one itself, as it goes by the theme. It isn't zoomed: its
  letters are 13 px divided by the zoom, and the rest of it is in `em`.
- **What goes over a box and must stay in its middle shares its edges.**
  Each edge rounds to a device pixel by itself, so a box centred in another
  can be half a pixel off at some zooms, as in browsers. So a radio
  button's mark is a box as large as its ring, and the dot what is within
  its transparent border, by `background-clip: padding-box`.
- **Left out** until something needs them: CSS's `zoom` on one node, which
  layout would have to know of; pinching, which magnifies without laying
  out; and remembering the zoom, which an application can with `Ui::zoom`
  and `Ui::set_zoom`.

#### Timeouts

`Ui::set_timeout(delay, f)` and `Ui::clear_timeout(id)` are the web's, with
the closure last. A handler sets one in `cx.defer`. They run in a frame, and
`Ui::next_frame` has the host wake for them. The time starts with the next
frame, as the last one may have been long ago: a window sleeps while
nothing changes.

### Reactivity

Designed 2026-12-21 for step 5, and [built](#reactivity-as-built). Behind the `reactive` feature, wrapping `reactive_graph` (the engine under Leptos and zgui) with
zgui's rules: one UI thread runs effects, every effect and signal has an
owner disposed with its node, and effects run only at the frame's flush, so
a signal set ten times updates a node once.

**Wherever something can change, it takes a value or a closure that returns
one.** A value costs nothing extra. A closure updates its own node, with no
diffing and no rebuild:

```rust
fn todo_row(todo: Todo, todos: RwSignal<Vec<Todo>>) -> impl IntoNode {
    // Kept in the todo as an `ArcRwSignal`, as it outlives its row.
    let done = RwSignal::from(todo.done);
    div()
        .class(css::row)
        .class_if(move || done.get(), css::done)
        .child(
            button(move || if done.get() { "Undo" } else { "Done" })
                .on_click(move |_| done.update(|done| *done = !*done)),
        )
        .child(text(todo.title).class(css::title))
        .child(button("Delete").on_click(move |_| {
            todos.update(|all| all.retain(|t| t.id != todo.id));
        }))
}
```

- **A component is a function that runs once.** Only its closures run again.
- **Signals** are `RwSignal::new(0)`, the name Leptos, Floem and zgui share,
  and `Memo` and `Effect`. Ours hide where values are stored, which zgui's
  callers write out (`RwSignal<f64, LocalStorage>`, `new_local`).
- **Text** is a closure as a child, or `text(move || ..)`.
- **Each style property takes its own closure:**
  `.width(move || pct(progress.get()))`. Not one closure for a whole style,
  which would work out everything in it whenever anything it read changed,
  and make a new `Style` each time. A `Style` is data, shared by many nodes,
  so there a closure is an error that says to set it on the node. The
  methods stay one set, in the property table: what they take is marked as
  fixed or following, as zgui's `IntoReactiveValue` does, and only builders
  of nodes take what follows (a prototype compiles, shorthands included). In
  a state, set a variable from a closure and use that.
- **`class_if(condition, class)`,** for what switches together, so the look
  stays in the stylesheet. Conditions come first, as in `show`.
- **`show(condition, what)`,** with `.fallback(..)`, has nodes in the tree
  only while the condition holds. What was made in them goes with them.
- **`each(items, key, row)`** adds, moves and removes only the rows that
  changed. Neither makes a box of its own.
- **Without the feature,** a `NodeId` and the `Ui`'s methods do the same by
  hand.

**A closure on a node is a `Binding`,** zgui's `Sink` (`scenery_render` has
that name): a closure, the sources it read, and whether it is queued, where
an effect also has a task, a channel and an owner. It creates nothing in the
graph, as nothing is cleaned up between its runs. Bindings and effects share
one queue, run at the flush with the `Ui` in hand, so no executor is needed
until something is asynchronous. zgui's `Selector` comes too: selecting
another row of a long list runs two closures, not all of them.

#### Bindings and node references

Agreed and built 2026-12-25, for what a person changes as well as the
program: a field's text now, whether a popover or dialog is open next.

**One method for each property, and what it is given decides who may change
it,** as in Svelte 5:

```rust
text_input().value("start")                // a value: what it starts as
text_input().value(move || name.get())     // a closure: one way
text_input().value(bind(name))             // a binding: both ways
text_input().value(bind_with(              // both, with a say in it
    move || code.get(),
    move |typed: String| code.set(typed.to_uppercase()),
))
```

- **`bind_with(get, set)` is a function of two closures,** not a tuple of
  them as Svelte's `bind:value={get, set}` might suggest: Rust can't work
  out the type of a closure's argument inside a tuple.
- **A component takes the same** as `impl IntoBindable<T, M>` and hands it
  on. `M` tells the kinds apart, as `IntoProp`'s does.
- **The property shows what `get` returns,** so a setter that changes or
  refuses a value has the last word, at once and not a frame later. A
  field's caret stays where it was, as Svelte has it. Text an input method
  is composing isn't corrected until it is done, or it could not be typed.
- **`on_change` stays,** for reacting rather than keeping the same. It runs
  after the binding's setter wherever it is written.

**`NodeRef` is how one node refers to another:** made first, given to a
node with `.node_ref(field)`, and read with `field.get()`. It is `None`
until the node is made and after it is removed, and a signal, so a closure
follows it. It copies as other signals do. There are no names in strings to
look up, as HTML's `id` and `for` need. Without the `reactive` feature, a
`NodeId` from `mount` does the same.

#### Only what changed is worked out

When `progress` changes in the example above:

1. The closure runs. If the value is what it was, nothing else happens.
2. The value takes the old one's place in the node's declarations, without
   a new `Style`.
3. Only that property is resolved again (built 2026-12-21).

For the third, the node's own declarations of that property are applied
over the style the node has, so a state that overrides it still does. Its
classes' rules aren't matched: its own style is over them all. Some
properties reach others, and resolve the whole node: `font-size` (for
`em`), `color` (for `currentcolor`, borders and outlines), the widths of
borders and outlines (which take the text's colour only where they show)
and variables. So do a change of class or state, where any property may
differ. Interning the result still hashes all of it.

`set_style` gets the same: it compares the styles, and one that differs
only in values marks those properties. Transitions ([below](#animation))
use it for each step.

Within one node there is no finer tracking: CSS has few dependencies there
and they are fixed (variables, then the font size, then the colour, then
the rest), so resolving a button whole costs about 2,500 instructions more
than one property of it.

Below a node it matters more, as a variable set high up reaches every node
(built 2026-12-21). Resolving a node notes what it uses of what its parent
passes on (`Uses`, eight bytes a node): which variables, its font size for
an `em`, its colour for `currentcolor`, its text style or variables by
setting some over them, its box through `inherit`. When a parent passes on
something new, only the nodes that use it are resolved again; the rest take
it into the style they have. Stylo does this for variables, and so does
zgui through it. Variables share 57 bits by a hash, so now and then a node
is resolved that needn't be.

### Animation

zgui's three tiers, chosen per property: colour and opacity transitions
repaint only; transform transitions recompose only; anything else
restyles and re-lays-out. Transitions are declared in CSS or on styles
(`.transition([Transition::new(Property::Opacity, ms(150.0))])`), with
`motiongfx_interp`'s easings. A running track keeps frames coming; when
none is, the window sleeps. UI animation runs forward on the clock;
seekable animation stays in MotionGfx.

#### The foundation (agreed 2026-12-22)

Built first for scrolling's motion (part 3), so transitions (step 7) and
whatever moves later (the caret's blink, the scrollbar's fade, exits,
layout moving a box) add tracks rather than another path. When frames come
and what work a moving value costs follow zgui; how what moves is kept and
worked out follows Rune (`rune-motion`); GPUI's way, running a view's
render again each frame something moves, is what this avoids.

- **A frame is for a time.** `Ui::frame(now)` takes the moment the frame
  is for, on a clock the host keeps (a `Duration` since any fixed moment),
  and every pass samples at it. Read again at each pass, a motion of even
  steps is drawn as uneven ones (zgui's rule). Time never goes back: an
  earlier `now` is taken as the last one.
- **When the next frame is due.** `Ui::next_frame()` says when: `None`
  when nothing waits, so the window sleeps; the last frame's time when
  something changed or moves, which is as soon as the display shows it;
  later, a moment something is due at (a blink, a delayed fade, a long
  press), which waits without frames between. It replaces `needs_frame`.
  The host joins it with the app's own wish (`Next::Frame`).
- **Frames on a phase** (zgui's `AnimationCadence`). Where presenting
  doesn't wait for the display, the host keeps when the next frame is due
  and moves it on by whole refresh intervals, rather than one interval
  after whatever drew last: a late frame catches up without a burst, and
  one far behind (a stall, a hidden window) starts again where it is.
- **One store of tracks** for every value that moves on its own: a
  scroll offset's axis now, a property later. Keyed by node and what
  moves; kept in flat arrays with a list of those running, so a frame
  walks only them and allocates nothing, and an idle frame checks one
  length. A track holds one segment worked out from its start time, never
  stepped from the frame before, so frame rate changes nothing and a
  missed frame costs nothing. Each segment knows when it ends; then the
  track takes its end value and leaves the running list.
- **Segments**, each giving a value and a speed at any time after its
  start:
  - *Tween*: a CSS easing over a duration (`cubic-bezier()`, `steps()`,
    `linear()` and the named ones), for transitions.
  - *Glide*: zgui's ease-out `1 − (1 − t)³` from where a value is to
    rest on a destination, over 240 ms, or sooner when what it takes over
    from already moves that way faster than that starts: so a glide added
    to never slows, and none overshoots.
  - *Decay*: speed spent exponentially, for momentum.
  - *Spring*: MotionGfx's closed form, started away from its target and
    moving, for an edge springing back. Solved once when it starts, then
    evaluated at each frame's time.
- **When a segment starts.** A new one starts at the first frame that
  shows it, as input doesn't carry the frames' clock; one taking over
  from a track starts at the last frame's time, where the old one was
  sampled for its value and speed, so a glide added to doesn't pause.
- **Interrupting.** A CSS transition is interrupted as CSS says: going
  back to the value it left, it reverses over the part it ran (the
  reversing shortening factor); otherwise the new one starts from the
  value reached. Glides, decays and springs keep their speed: a new
  segment starts from the old one's value and speed then.
- **What a track writes takes the cheapest path**: a scroll offset settles
  its container's space, as `scroll_to` does; colour and opacity mark
  `PAINT`; a transform recomposes; only layout properties lay out.
- **Under the hand, nothing animates.** A drag or a touchpad gesture
  writes values directly; only letting go starts a segment, from the speed
  the gesture had (Rune's rule). Nothing animates when a node first
  appears unless `@starting-style` says so.
- **Easings live in `motiongfx_interp`**, with its Penner curves and
  springs, so timelines and the UI share them: the CSS timing functions
  are added there for step 7, and the spring gains a start away from its
  target and moving (interruption's phase 3 in the fork's docs), which
  scenery_motiongfx can then use too.
- **`will-change` waits for layers.** In a browser it asks for a layer, a
  texture moved or faded without being painted again. Nothing here keeps
  layers yet: a moving node damages where it was and is, and the
  repaint-only path already keeps restyle and layout out of it. When
  [layers](#layers-planned-2026-12-23) come, `will-change: transform` and
  `opacity` become how a node asks for one.

Reduced motion is the stylesheet's to answer, as on the web (decided
2026-12-24): a `prefers-reduced-motion` media query, kept up to date by the
host, which styles and motion tokens use to shorten motion or swap
movement for fades. The framework doesn't stop or speed up motion itself;
a transition of no duration never starts, so whatever waits for one to
end takes that as ended.

What keeps them cheap:

- A node that declares no transition pays for none: running transitions
  are kept in a list of their own, not a column for every node.
- Animated values stay out of the shared style store, where each frame's
  in-between colour would be a new entry.
- Each frame visits only what is running and marks it `PAINT` or placed,
  so neither styles nor layout are resolved again; only a transition of a
  layout property (`width`, `padding`) lays out, as in a browser.
- The budget, one colour transition's frame among 1,000 nodes near
  `movie`'s cost and not `colour`'s, is met
  ([measured](#transitions-as-built)).

#### Transitions in CSS

As CSS declares them (agreed 2026-12-20; `transition` is
[built](#transitions-as-built), as are `@starting-style` and
[`allow-discrete`](#appearing-and-leaving-as-built), and `overlay` with
[the top layer](#the-top-layer-as-built)):

- **`transition`** lists properties with a duration, an easing and a
  delay. Which properties can blend, and how, comes from the property
  table.
- **`@starting-style`** gives the values a node changes from when it first
  appears, or when it stops being `display: none`: entry animations.
- **`allow-discrete`** lets properties with nothing between their values
  take part, `display` above all. It switches to `none` at the end of its
  own duration, so a closing animation is seen. It waits for no other
  transition: a fade needs `display` listed for at least as long.
- **`overlay`** can only be listed in `transition`, never set. Listed, it
  keeps a closing node in the [top layer](#the-top-layer) until its
  duration ends; without it, a fading popover drops at once behind what it
  covered.

#### Transitions as built

Step 7a, 2026-12-24, in `ui/transition.rs`, `ui/motion.rs` and
`ui/clock.rs`, with the values and their blending in `scenery_ui_style`
(`transition.rs`, `animate.rs`).

- **Targets and what shows.** The style pass works as if nothing moved:
  what it puts in the shared store is each node's *target* (CSS's
  after-change style). Where it changes a property the node's `transition`
  lists, a track starts from what was showing. After it, the *show* pass
  moves each track to the frame's time and writes what shows in between
  into a column of its own (`ShownStyles`), which has entries only for
  nodes that are moving, or that follow one that is. Layout, recording,
  painting, hit testing and `Ui::style` read that first, the target
  otherwise.
- **What each needs.** Opacity is read when the frame is put together, as
  a group around the node, its outline included: a fade records nothing.
  Colours, corners, shadows and outlines record the node again. Lengths
  lay out again, from a layout style the node holds itself for as long.
- **What is in a moving node.** A `color` or `font-size` on its way is
  passed on to the nodes in it, frame by frame. Those that use it
  (`currentcolor`, `em`) are resolved again, with the parent as it shows.
  So a transition of an inherited property costs by how many nodes follow
  it, as in a browser.
- **Interrupting** is CSS's: the reversing-adjusted start value and the
  shortening factor. A node whose own `transition` changes goes by the new
  one, and a property no longer listed jumps to its end.
- **What starts none:** a node that wasn't there in the last frame, as it
  is new or was `display: none`, unless
  [it has a starting style](#appearing-and-leaving-as-built); a duration and delay that come to
  nothing; two values with nothing in between, such as `auto` and a length
  (`px` and `%` have [a calculation](#calculations) between them).
  `z-index` and the other properties of that kind change at once.
- **`visibility`** is CSS's exception among those: between the ends of a
  transition it is `visible`, without `allow-discrete`, so what fades out
  shows and is found until it is gone. The nodes in it inherit that, so
  the value on the way is kept in `Presence` with the rest of what a node
  passes on, not in `ShownStyles`. `Ui::find_turned` marks a node to be
  resolved again in the frame it changes, and `turn_visibility` puts it
  in place of the target. A node resolved only in part keeps what it has,
  as that may not be its target.
- **A change of theme** goes through every colour in one frame, and only
  some have transitions, so for as long as those take the window is in two
  themes, as in a browser. `cx.skip_transitions()` in a handler, or the
  method of `Ui`, has the next frame's changes happen at once: a flag, where
  the web adds `* { transition: none }` and takes it away again
  (next-themes), and like SwiftUI's `disablesAnimations`. Whatever starts a
  transition asks `Motions::allowed` which ones a style may start; while
  they are skipped that is none, as if it had `transition: none`. A view transition (7i) needs it too: its new
  picture is live, so fades within it would run under the cross-fade.
- **Delays** are waited for without frames: `next_frame()` gives when the
  first one ends.
- **The clock** (`Clock`) gives every UI motion its time. With `devtools`
  it has a rate (`Ui::set_motion_rate`; 0 pauses) and an anchor; without,
  it is the frame's time.
- **Looking into it,** with `devtools`: `Ui::motions()` and `Ui::motion()`
  say what runs (its node, what it moves, its kind, start, end and value),
  and `Ui::frame_report()` which nodes the last frame restyled, laid out and
  recorded ([the reading API](#the-reading-api-as-built)). The tests in `tests/motion.rs` read them, and draw frames with
  `vello_cpu` (`tests/support/pixels.rs`): one at a chosen time, or a
  strip of them to save as a PNG.

One test changes a tree of nested nodes at random while they move, and
compares where everything comes to rest with a tree that has no
transitions: rectangles, text styles and pixels.

**Reduced motion.** `@media (prefers-reduced-motion: reduce)`, or
`no-preference`, joins the width queries, alone or with `and`.
`Ui::set_reduced_motion` tells stylesheets, and restyles only nodes with a
rule whose answer changed. It does nothing else to what moves; a transition
a rule takes away goes to its end at once. The winit host
(`reduced_motion.rs`) reads the system's setting:

| System | Setting | Read by | Changes |
|---|---|---|---|
| Windows | Accessibility, Animation effects, off | `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`, before the first frame | `WM_SETTINGCHANGE`, by a subclass of the window, as winit hands on none |
| macOS | Accessibility, Reduce motion | `NSWorkspace`, before the first frame | its `AccessibilityDisplayOptionsDidChange` notification |
| Linux, BSD | the desktop's own | the settings portal over D-Bus: `reduced-motion`, or where a portal lacks it GNOME's `enable-animations`, off | the portal's `SettingChanged` |

The portal answers from a thread, so on Linux the first frames may come
before it. It needs the host's `a11y` feature (on by default), which speaks
D-Bus already. With no portal, or on another system, the user is taken not
to ask. Windows was tried in a window; macOS is only checked to compile, and
Linux to compile, with its reading of values tested.

**Costs**, by callgrind (`scripts/callgrind/ui`), in instructions:

| Frame | Before | With transitions |
|---|---:|---:|
| Idle | 1,675 | 1,127 |
| A playing movie, nothing else | 2,371 | 1,824 |
| A colour set, no transition declared | 14,147 | 13,746 |
| A colour set, a transition of another property declared | 15,570 | 15,400 |
| In a colour's transition, among 1,000 nodes | | 3,143 |
| In an opacity's transition, among 1,000 nodes | | 2,136 |
| In a width's transition, among 1,000 nodes | | 23,918 |

The frame's working lists are now kept in a box, which is why the first
rows fell. Reading `transition` itself had added about 2% to a colour set
(13,848 before it). A variable changing at the root of 504 nodes costs 7.9%
more (190,021 to 204,948), about 30 instructions a node; resizing the
window 1.0% more, and building the tree 0.7%.

#### Appearing and leaving as built

Step 7b, 2026-12-24. For nodes that stay in the tree, shown and hidden by
`display`:

```css
.card {
  transition: opacity 150ms, display 150ms allow-discrete;
}
.card.away { display: none; opacity: 0; }
@starting-style { .card { opacity: 0; } }
```

- **Leaving.** `display` is held, as `visibility` is: until its
  transition ends, `turn_display` puts the value on the way in place of the
  target in the shared store. Everything that asks whether a node is there
  (layout, painting, hit testing, focus, accessibility) reads that, and
  finds it there until the end. It needs `allow-discrete`; listing `all`
  isn't enough. Between two displays other than `none` it changes half of
  the way, as CSS says.
- **Appearing.** `display` changes at once: CSS has a node that wasn't
  there move from its starting style, which has it there already. That
  style is resolved in `starting_style`, once more than the usual one, and
  only for a node that wasn't in the last frame, has a transition and
  matches an `@starting-style` rule. The transitions then start from it.
- **Coming back** while it leaves is no appearance: it turns round from
  what shows, by 7a's rules, and its starting style isn't used.
- **What is in it** appears with it. When a node's `display` stops being
  `none`, those in it with starting rules are resolved again. One that is
  still away inside it waits until it shows itself.
- **The rules** are in the ordinary cascade, by specificity and order, and
  what is set in Rust is over them. They are filed apart from a class's
  others (`ClassInfo::starting`), so matching a node doesn't look at them.
  `@starting-style` can be around rules, in or around `@media`, or in a
  rule for what that is for.
- **Limits.** Of the properties with nothing between their values, only
  `display` takes `allow-discrete` (`visibility` needs none). In Rust,
  `Transition::allow_discrete` says the same as the CSS; there is no
  method for a starting style.

By callgrind, frames without transitions cost the same or less: idle 1,169
to 1,162, a colour set 13,894 to 13,871, a variable changing at the root of
504 nodes 210,166 to 207,102, as nodes without a transition are asked one
question less. Frames in the middle of one are within 0.4%.

The random test of nested nodes now has both, and found a fault of 7a's: a
node with a transition of its own kept what it had followed of an
ancestor's, if that ended first. `list_stopped` has it follow to the end.

#### Mounting and unmounting

Planned 2026-12-24 after Svelte's `transition:`, `in:` and `out:`; none of
it is built. Every name here is a placeholder, to be settled when it is.

Not by `@starting-style`, which is another thing. That runs whenever a node
had no style before: for everything when an application opens, and for all
in a panel when the panel appears. It is in the ordinary cascade, so a more
specific rule, or a value set in Rust, silently cancels it. Not by a
pseudo-class for leaving either: CSS has none, and it would lose to
specificity the same way. View transitions animate a picture of the whole
window and can't be turned round, so they are for changes of page.

- **When** is `show`'s condition and `each`'s list, as `{#if}` and
  `{#each}` are. An animation set on a node belongs to the nearest one
  around it, and plays when that adds or removes the node: not when the
  application opens, nor with something further out.
- **Leaving:** the node stays until its animation ends, then goes as today.
  Until then its signals wait, and it takes no clicks or focus and isn't
  told to assistive technology; `each` doesn't count it. With no animation,
  or one of no duration, it goes in the same frame.
- **Coming back** meanwhile keeps the node, with its state. The animation
  turns round where it is and takes as long as it had run; what its signals
  missed is caught up with.
- **What it looks like** is given by what differs while it is away: a
  style, or a CSS class, blended with what the node shows. For what two
  ends can't say, a function of how far it is, from 0 to 1, run each frame.
  Either is put over the cascade, so nothing in it cancels it. The other
  end is the node's own style at that moment, so a hover or a change of
  theme meanwhile is followed, and nothing is left behind at the end.
- **Built in:** a fade and a slide first, the slide measuring the node as
  `auto` heights don't blend. Flying and scaling need transforms (7c);
  Svelte's `crossfade`, which moves one node to another's place, needs
  7h's measuring too; a blur needs `filter`.
- **Events,** as Svelte's `introstart`, `introend`, `outrostart` and
  `outroend`: a handler told which way it goes and whether it starts or
  ends. Turned round, the first way never ends and the other starts. One of
  no duration still tells both, so what waits for an end isn't left
  waiting.
- **Durations** can be variables, so that a stylesheet's rule for reduced
  motion reaches them.

A Svelte-like language over this would compile its `transition:` to the
same calls.

### The top layer

Agreed 2026-12-20: popovers, dialogs and tooltips as the web has them,
with the parts a program or a stylesheet sees under the web's names. Popovers
and dialogs are [built](#the-top-layer-as-built), and so are tooltips.
`crates/scenery_ui_winit/examples/popovers` shows them.

- **Nothing moves in the tree.** `showPopover()` and `showModal()` leave
  an element where it is, and add it to the document's top layer: a list,
  in the order opened, painted above everything else and free of its
  ancestors' clips. Here the list is the window's. Styles, variables,
  `.panel .menu`, events and focus go by the tree; only layout (against
  the window), painting and hit testing go by the list. Mounted under a
  root of its own, a popover would lose its panel's variables and rules,
  and its events would have to be sent on to where it came from.
- **Popovers** (the Popover API): `auto` ones close on Escape or a press
  outside, and when another opens that isn't inside them, so nested menus
  work; `manual` ones only when told; `hint` ones, for tooltips, close
  other hints and leave `auto` ones open. Closing gives focus back.
  `:popover-open` styles the open state.
- **Dialogs:** a modal one makes everything behind it inert (no pointer, no
  focus, nothing to a screen reader), keeps Tab inside it and closes on
  Escape. `::backdrop` styles what covers the rest.
- **Anchors** place a popover beside the node that opened it, or another:
  [CSS anchor positioning](#anchors-as-built).
- **Tooltips** are `hint` popovers shown while the pointer or keyboard
  focus is on what names them ([interest](#interest-as-built), the web's
  `interestfor`), after a delay set in CSS.

The API (agreed 2026-12-25):

```rust
let menu = NodeRef::new();
div()
    // Opens and closes it, with no handler.
    .child(button("File").popover_target(menu))
    .child(
        div()
            .node_ref(menu)
            .popover(Popover::Auto) // or Manual, or Hint
            .on_toggle(|cx, now| ..)
            .child(..),
    );

dialog()
    .open(bind(asking))
    .closed_by(ClosedBy::Any) // a press outside too, not only Escape
    .on_cancel(|cx| cx.prevent_default())
    .child(..);
```

- **`.open(..)`** is on both, and takes [what any property that a person
  changes too does](#bindings-and-node-references). `Ui::show_popover` and
  `hide_popover` do the same by hand.
- **`dialog()` is always modal.** What HTML's `show()` opens, a panel that
  leaves the rest usable, is a `Popover::Manual`.
- **Other nodes are named by `NodeRef`:** `popover_target`, `labelled_by`,
  `controls`, `interest_for` and `position_anchor`.
- **Looks are the standard's names only:** `:popover-open`, `:open`,
  `:modal`, `::backdrop`, `overlay`, `@starting-style` and
  `allow-discrete`. A closed one is `display: none`, and an open one
  `position: fixed` and in the middle, as browsers have it, without
  browsers' border and colours.

What a stylesheet says:

```css
.tooltip {
  position-area: top;
  position-try-fallbacks: flip-block;
  opacity: 0;
  transition: opacity 120ms, overlay 120ms allow-discrete,
              display 120ms allow-discrete;
}
.tooltip:popover-open { opacity: 1; }
@starting-style {
  .tooltip:popover-open { opacity: 0; }
}
```

#### The top layer, as built

Done 2026-12-25 (`ui/top.rs`, `ui/backdrop.rs`, `popup.rs`).

- **A window has one root,** its content, and a list of what is open.
  `Ui::overlay` is gone; `Ui::top_layer(window)` lists what is open or on
  its way out, in the order painted.
- **The passes** treat a node in the list as its window's: it is laid out
  against the window (it is always `position: fixed`, whatever its style
  says), its place is in the window's space, so no scrolling moves it, and
  its bounds are no part of its parent's. Painting and hit testing skip it
  where it is in the tree, and go over the list instead.
- **`display` still goes by the tree.** An open popover in something that is
  `display: none` isn't there, nor is its backdrop.
- **The default styles** are in `user_agent.css`, as HTML's standard has
  them without the border, padding and colours. They come before any rule of
  a program's, so an author's `display: flex` on a popover shows it closed
  too, as in browsers. Say it for `:popover-open`.
  Say only `display` there: what else is, such as `gap`, stops applying
  as it closes, and so changes before a fade out, as in browsers.
- **`width`, `height` and `flex-basis` take `min-content`, `max-content`
  and `fit-content`,** which the default styles need. cephal has no such
  limits, so `min-width` and the like don't take them.
- **Opening and closing** follow HTML's algorithms, named in the code. A
  popover belongs to the one it is in or was opened from, so a submenu
  that is elsewhere in the tree doesn't close its menu. A press closes only
  if it and its release are both outside, and what opens a popover counts
  as in it, so its click can close it.
- **`.open(..)`** takes effect in the next frame, before styles resolve.
  A binding is set when anything else opens or closes it. If the program
  keeps another value, the popover goes back to that without telling
  `on_toggle` again.
- **Focus** moves in once the frame has laid it out. A dialog gives it to
  the first node that is `.autofocus(true)`, or else to the first that can
  have it; a popover only to the former. Closing or removing it gives focus
  back if it was in it, but not when a press elsewhere closed it.
- **Tab** goes from a button to what is in the popover it opened, then on
  after the button, wherever the popover is in the tree.
- **Behind a dialog,** a press finds the dialog, as its backdrop is there.
  Assistive technology is told that the rest is hidden.
- **`::backdrop`** takes `background`, `opacity`, `display` and their
  transitions. It inherits from its node, as CSS has it since 2023, so
  variables reach it. It is painted straight from its style, with no node
  or recording of its own; it damages the whole window when it changes.
- **`overlay`** is a property that only transitions name. While one holds
  it, a closed node stays in its place in the list.

It isn't built: `Ui::hide_popover` has no way to say which button closed
it, and HTML's `beforetoggle` has no handler, as nothing needs them.

Callgrind, with nothing open, against the overlay root (instructions):

| | Before | After | |
| --- | --- | --- | --- |
| Mounting the editor's rows | 17.80 M | 17.93 M | +0.7% |
| A frame that changes one colour | 15,274 | 14,461 | −5.3% |
| A list with a row added | 3.25 M | 3.29 M | +1.5% |
| Painting a whole window | 97,035 | 100,392 | +3.5% |
| Hit testing 10,000 siblings | 561,002 | 380,965 | −32% |
| Moving the pointer within a node | 9,701 | 7,826 | −19% |

Few nodes hold the point or are in the area to paint, so only those are
asked whether they are in the top layer. Asked of every child, it made hit
testing 28% slower.

#### Anchors, as built

Done 2026-12-25 (`scenery_ui_style::anchor`, `ui/anchor.rs`): all of CSS
anchor positioning but its container queries, by the
[specification](https://drafts.csswg.org/css-anchor-position-1/).
`crates/scenery_ui_winit/examples/anchors` shows it.

```css
.menu {
  inset: auto; /* a popover's own style has it 0 */
  position-area: bottom span-right;
  position-try-fallbacks: flip-block, --beside;
}
@position-try --beside { position-area: right; margin: 0 8px; }

.chosen { anchor-name: --chosen; }
.highlight {
  position: absolute;
  position-anchor: --chosen;
  left: anchor(left);
  right: anchor(right);
  transition: left 200ms, right 200ms;
}
```

```rust
div()
    .position_anchor(dot) // a `NodeRef`
    .position_area((Area::Bottom, Area::SpanRight))
    .left(anchor(AnchorSide::Left) + px(4.0))
    .width(anchor_size(AnchorSize::Width))
    .position_try_fallbacks([
        flip_block(),
        position_try(|s| s.position_area(Area::Right)),
    ]);
```

- **The anchor:** a popover's is the node that opened it. Any other is
  named with `anchor-name` and `position-anchor` in CSS, or by a `NodeRef`
  in Rust. `anchor-scope` lets a repeated component use one name in each
  copy.
- **Placing:** `position-area` for a side or corner; `anchor()` in insets,
  alone or in `calc()`; `anchor-center` in `align-self` and `justify-self`,
  which centres on the anchor but stays in the window.
- **Size:** `anchor-size()`, as for a menu as wide as its button.
- **Where it doesn't fit:** `position-try-fallbacks` with `flip-block`,
  `flip-inline`, `flip-start` and their combinations, `position-area`
  values, and `@position-try` rules; `position-try-order` for the side
  with the most room. As CSS has it, a box keeps the way it was placed
  while that fits. `Ui::position_fallback` says which was chosen, until
  `@container anchored(..)` comes with
  [container queries](#container-queries-planned).
- **When the anchor is scrolled away:** `position-visibility`.

How it works:

- **A pass after layout** (`Ui::place_anchored`). Layout lays everything
  out first, and knows nothing of anchors. The pass then works out each
  anchored box's insets and size as plain lengths, and has layout redo
  only the boxes out of the flow in the block they are in.
- **Many together.** Boxes that don't depend on each other are tried in
  the same layout. One anchored to another that is anchored waits for it,
  and a circle of them ends as CSS has it: an anchor laid out later isn't
  one.
- **Following a scroll** moves both insets by as much, so nothing is
  measured again.
- **What didn't change isn't placed again:** the block and the anchors'
  boxes are kept, and compared.
- **Transitions** go by what the lengths came to, so a highlight slides
  though its style says the same `anchor(left)` before and after.

Limits: a `position: fixed` box that isn't in the top layer still scrolls
with what it is in, as before; and lengths in `em` on an anchored box jump
rather than move while its `font-size` is in transition.

Callgrind, for a program that uses neither anchors nor interest
(instructions, both together, against step 8):

| | Before | After | |
| --- | --- | --- | --- |
| Mounting the editor's rows | 17.93 M | 18.07 M | +0.7% |
| A frame with nothing to do | 1,185 | 1,223 | +3.2% |
| A frame that changes one colour | 14,461 | 14,612 | +1.0% |
| A frame of a width in transition | 24,287 | 24,928 | +2.6% |
| A list with a row added | 3.29 M | 3.33 M | +1.0% |
| Painting a whole window | 100,392 | 101,520 | +1.1% |
| Moving the pointer onto a row | 31,328 | 31,832 | +1.6% |
| Hit testing 10,000 siblings | 380,965 | 380,965 | 0% |

What placing many boxes costs isn't measured yet.

#### Interest, as built

Done 2026-12-25 (`ui/interest.rs`): tooltips, hover cards and submenus, by
[Open UI's interest invokers](https://open-ui.org/components/interest-invokers.explainer/),
`interestfor` in HTML.

```rust
button("Save").interest_for(tip)

// Opens as it is pointed at. A click has it stay.
menu_item("Open recent")
    .interest_for(recent)
    .popover_target(recent)
    .popover_target_action(PopoverTargetAction::Show)
```

- **What shows it:** the pointer resting on the source, or the keyboard's
  focus, for `interest-delay-start` (`normal` is 250 ms); or a long press
  (500 ms), whose release is no click. Focus that a press left isn't
  interest.
- **What ends it:** neither the source nor the target having the pointer or
  focus for `interest-delay-end` (`normal` is 150 ms), nor anything opened
  from the target. Escape ends all of it at once, and closes nothing else
  if that closed something. What a long press showed stays until a tap
  elsewhere or Escape.
- **With a click on the same popover** (`popover_target_action`, HTML's
  `popovertargetaction`): `Toggle` closes it, however it opened; `Show`
  has it stay; one that a click opened isn't interest's to close.
- **Styles:** `:interest-source` and `:interest-target`, and `[interestfor]`
  for whatever shows something, the web's attribute. It is the only
  attribute a selector can name.
- **`.on_interest(..)`** on the target hears of both, and can refuse
  either, as the web's `interest` and `loseinterest` events. The target
  needn't be a popover.
- **Assistive technology** is told a tooltip's words as the source's
  description, or as its name if it has none. A target with more in it than
  words is told as something the source opens. A `Popover::Hint` has the
  tooltip role.
- **It all happens in the frame.** Input only notes that hover or focus
  moved; the next frame works out who gained or lost interest, as its
  delays count from a frame's time. A program with no source pays for one
  check.

Two differences from the web, both deliberate: a disabled node shows its
tooltip too, so that it can say why it is; and what is in a menu isn't on
the button the menu is in, so it doesn't show that button's tooltip.
`::interest-button` isn't built. Moving diagonally to a submenu, over
other items, needs Rust in the menu component (step 10b).

#### `:has()`, as built

Done 2026-12-27 (`ui/has.rs`), for toolbars whose next tooltip shows at once.

```css
.toolbar:has(:interest-source) [interestfor] { interest-delay-start: 0s; }
.field:has(:focus-visible) { border-color: var(--ring); }
:root:has(.recording) .status { color: red; }
```

It takes what `:is()` does, classes, elements and states of one node, and
looks for one that is anywhere in the node. `:has(> .a)`, `:has(.a .b)` and
siblings aren't supported.

- **Matching** goes down from the node, so it is asked last of a rule, and
  what it finds is kept for the rest of the style pass: rules for a hundred
  buttons look through their toolbar once.
- **A change** goes up from what changed, and restyles the nodes on the way
  with a rule that asks about it, and what such a rule styles in them. Each
  sheet says which states it asks about, so a program whose sheets ask about
  none, or not about this one, does one check.
- **It is for what is small or changes seldom.** `:root:has(:hover)` would
  look through the window each time the pointer moves on.

Instructions, from `scripts/callgrind/ui` (100 rows of 5 nodes), with
tooltips and `:has()` in the engine but no sheet using them against neither:

| | before | after |
|---|--:|--:|
| idle frame | 1,220 | 1,230 |
| building the rows | 18,102,152 | 18,144,021 |
| pointer onto the next row | 33,980 | 35,316 |

With a rule on every row, moving onto the next takes 48,758 if it looks
through both rows for something that isn't there, and 55,183 if it is
`:has(:hover)` and so changes both rows' background.

### Accessibility

Every node has a role and a label; built-in widgets set theirs, and
components pass labels through (`icon_button(..).label("Play")`).
Actions come from registered handlers (a click handler means a `Click`
action). The projection sends only changed nodes. The winit host connects
it through `accesskit_winit`. AccessKit actions are dispatched as ordinary
events, so a screen reader's "press" and a click run the same code.

Built in step 6 ([as built](#accessibility-as-built)), apart from
relations (`labelled_by`, `controls`, popup ownership), which come with
step 8.

### Paint and the player

The UI paints into the `DisplayList` the player presents, and the movie
is a `Surface` node painted in place, inside its clip: one frame, one
backend, no texture copy between them. Damage flows to the presenter.
The CPU backend draws only damaged rectangles and presents only those
(softbuffer's `present_with_damage`), the biggest win for an idle editor
on the CPU (below). GPU backends redraw whole frames at first: still retained
(the tree, styles, layout and every node's recording are kept and
redone only where dirty, and an unchanged window draws no frame), only
the last step, replaying recordings into the frame and drawing it, is
whole. At editor size that costs the wgpu backend tens of
microseconds. Partial redraw on the GPU later is a persistent texture
drawn into only where damaged (wgpu keeps no surface contents between
frames and exposes no damage extension), then copied to the window:
about 300–600 lines, on what the core has from the start (damage as
rectangles from the UI, and a plan that leaves out items outside an
area). It adds a whole-window copy per frame, so it pays only for small
changes; measured before it is built.

**Which backends** (decided 2026-12-22): `wgpu` is the GPU renderer meant
for UI and `vello_cpu` the CPU one, so only those two need partial redraw.
`vello` and `vello_gpu` on their own are for scenes, and keep drawing whole
frames. The `wgpu` backend draws text and paths with `vello_gpu`, so those
must be kept inside the damage too.

zgui's wgpu renderer is the reference
(`crates/zgui-render-wgpu/src/frame/` in the zgui fork: `damage.rs`,
`present.rs`, `target/acquire.rs`). What it settled, to keep:

- frames compose into a target that outlives them, scissored to the
  damage; the copy to the surface is always whole, because an acquired
  surface texture counts as uninitialised and a partial copy would leave
  the rest black;
- damage is retired when a frame's work is submitted, not when it is
  presented: a frame that drew and then failed to acquire has still
  updated the target;
- damage touching a `backdrop-filter` widens to all the filter reads,
  or the filter samples its own last output and smears further each
  frame;
- its Vello path draws only the items that meet the damage.

Worth it where frames are large and changes small: a 4K window, a
laptop's battery, or a heavy Vello scene beside a hovered button. It
competes with nothing on the CPU path and shares its damage.

**The CPU backend as built (2026-12-21).** Each changed rectangle is drawn
on its own (`scenery_render_vello_cpu::Renderer::render_area`, `vello_cpu`
rendering at an offset into a small buffer), then reordered into the
window's buffer as it is copied. Whether the window's buffer still holds
the last frame is softbuffer's `age`: one frame old, it redraws this
frame's changes; older, those of the frames since too, as far back as the
last four are kept (up to five frames old); otherwise, or when the
rectangles add up to the whole window, the whole frame as before. A
rectangle inside another is drawn once. softbuffer reports one frame on
Windows, X11 and the web, up to two on Wayland, and three on macOS with
IOSurfaces (below), up to about five while the compositor holds on to
them; Android reports nothing and draws whole frames. Each
further rectangle costs about 0.01 ms however small, so rectangles aren't
merged. Since 2026-12-22 the rectangles are chosen before anything is
painted, and only what is in them is. Measured with the same `vello_cpu` calls on the to-do app (one
thread): a hovered row draws in 0.06 ms rather than 0.14 at 630×840, and
0.95 rather than 2.4 at 4K, with the colour swap shrinking to the same
area (from ~4.8 ms for a whole 4K frame). In the real window, frames moving
keyboard focus matched a whole frame drawn afterwards pixel for pixel.

### Developer tools

Behind the `devtools` feature, off by default, so regular builds contain
none of it. A Chrome-style inspector:

- **Elements:** the node tree, with each node's kind, debug name (from
  the component that built it, recorded with `#[track_caller]`), classes,
  state flags and handlers; picking a node by hovering the window.
- **Styles:** each node's resolved style, every property with where it
  came from (stylesheet and line, or the Rust call site), editable live
  through the same path hot reload uses.
- **Layout:** the box model overlaid on the window (content, padding,
  border, margin), flex and grid lines.
- **Rendering:** damage rectangles flashed per frame, each node's
  recording and how often it was re-recorded.
- **Performance:** each frame's pass timings and the nodes each pass
  touched, as a timeline.
- **Accessibility:** the AccessKit tree as a screen reader sees it.

The architecture supports it well, as a retained tree with stable IDs,
typed styles and named passes is what an inspector reads. Two things are
fixed now so it needs no rework later:

- **Provenance** is worked out when asked, not stored in styles: the
  node's rules are matched again, as a restyle does, and the declarations
  walked in order, so the last to set a property is where it came from and
  those before it are what it overrode. A frame does nothing for it. With
  `devtools`, each compiled rule also has its file, line and selector.
  A value set in Rust is reported as that; its call site would take a
  location kept with each declaration, so it waits until it is missed.
- **An inspector API as messages** (query the tree, read a node, set a
  property, subscribe to changes and frame reports), not direct calls
  from a panel. The first panel is a window in the same process built with
  `scenery_ui` itself, its roots marked so it never inspects itself;
  the same messages can later cross a socket to inspect an application
  from outside, or one that has stopped responding. Speaking Chrome's
  DevTools Protocol, to reuse Chrome's own front end, is possible in
  principle but maps poorly onto a tree that isn't a DOM; not planned.

#### The first version and its order

Planned 2026-12-24. Each part is useful on its own and committed before
the next. `zgui-devtools` is the reference: a panel docked beside the
window with tree, element, frame, timeline, memory and reactive panels,
and a probe the framework reports each frame through. Nothing in the
framework depends on it.

Decided 2026-12-24: a first path is built before the rest of editor
parity, as the top layer, anchors, widgets and the editor are all easier
to get right with it, and the panel tries `scenery_ui` before the editor
rests on it. In order, after step 7b:

1. the reading API (part 1): the tree, one node in full (with the rule
   each property came from, and those it overrode) and the last frame, read
   through `scenery_ui::devtools` and written as text;
2. virtualized lists (C), debugged with it;
3. picking and the box overlay (part 2);
4. the docked panel: the tree, the element panel, and rendering and frames
   (parts 3 to 5), with plain buttons and tabs until step 10's widgets.

All four are built. Then steps 8 to 13. Animations (6), device emulation (7) and a window of
its own wait, each for [what it needs](#what-each-part-waits-for). So that
they are added and nothing is redone:

- the API's types are `#[non_exhaustive]`, and a new kind of motion is a
  new variant.
  `AnimatedValue` isn't: whoever shows one should hear from the compiler
  of a new kind of value;
- the panel's sections are apart from each other, each asking the API for
  what it shows, so another is only added;
- the panel doesn't know where it is drawn; only the host does;
- the animation clock stays the one place UI motion takes its time from;
- the host's events reach `Ui::input` through one place, where emulation
  can stand between them.

One tool for people and for agents: every question is answered by the
inspector API, and the panel and a text form of the answers are two ways to
ask it. Nothing is worked out in the panel that text can't show.

What it costs: without `devtools` none of it is compiled, and callgrind's
counts are the same as without it. With the feature but nothing asking, a
frame makes one check and collects nothing.

1. **The probe and the messages** (300–500 lines): with `devtools`, each
   frame reports what it did: the passes run and their times, the nodes
   restyled, laid out and recorded again, the damage. The inspector API
   above (query the tree, read a node, subscribe to frame reports) is
   answered from it, and written as text: the tree with each node's
   classes, state, box and motions, one node in full, or a frame.
2. **Picking and the box overlay** (300–500): hovering the inspected
   window highlights the node under the pointer, with its content,
   padding, border and margin drawn over it, as browsers do; clicking
   selects it.
3. **The panel and the tree** (600–900): built with `scenery_ui`, and
   [docked or in a window of its own](#where-the-panel-is). The node tree on
   C's virtualized list, expanded to the selected node, each row with its
   kind, debug name and classes.
4. **The element panel** (500–800): the selected node's state flags,
   handlers, box, and resolved style. Each property is shown
   with where it came from, which 1 already answers, and edited live
   through hot reload's path.
5. **Rendering and frames** (400–700): damage flashed each frame; each
   node's recording and how often it was recorded again; a timeline of
   frames and their passes, so a frame that cost too much is found and
   asked why.
6. **Animations** (500–800), as Chrome's Animations panel has them:
   - every running track listed: its node, property, kind (transition,
     spring, glide, scroll), and its timing drawn as a bar, with
     animations started together grouped;
   - the animation clock slowed (100%, 25%, 10%) or paused, for the
     whole window;
   - a group scrubbed and replayed, which tracks worked out from their
     start time allow; a transition's start and end values are kept
     while the panel is open, so one that has ended can be replayed;
   - a transition's duration, delay and easing changed live, its
     curve shown.
   Needs 7a, and grows with E: springs, keyframes, leaving and layout
   animations each show here.
7. **Device emulation** (300–500), as Chrome's device toolbar has it:
   - the inspected window laid out at a chosen size and scale factor (a
     phone, a tablet, any size typed in, turned on its side), drawn in
     the window with room around it;
   - the mouse sent as a touch: a finger where it is pressed, none when it
     isn't, so nothing hovers, and drawn as a circle. A modifier held adds
     a second finger, for pinches;
   - the answers to media queries set by hand: `prefers-reduced-motion`,
     and `prefers-color-scheme`.

   The core takes pointers of any type, sizes and scale factors from the
   host, so it is a layer between the host's events and `Ui::input`. It
   shows how touch behaves here, not how fast a phone is or what its
   system does. Worth little before touch itself is finished: a finger
   dragged over a container doesn't scroll it yet, and the `hover` and
   `pointer` media queries aren't read. Those come first, as work on the
   framework, not the tools.
8. **Later:** the accessibility tree as AccessKit gives it; the reactive
   graph (signals, memos and what they drive), as zgui shows it;
   memory; inspecting from outside the process over the same messages.

##### The reading API, as built

Part 1, 2026-12-24, in `scenery_ui::devtools` (`ui/inspect.rs`,
`ui/report.rs`). Four questions, asked of the `Ui`:

| Asked with | Answers |
| --- | --- |
| `inspect_tree(id)` | a `Tree`: each node in `id`, parents first, with its depth, kind, text, classes, flags, box and how many of its values move |
| `inspect(id)` | a `NodeReport`: one node in full, with its handlers, box model, scroll offset, motions and every property |
| `motions()` | each `Motion`, as before |
| `frame_report()` | a `FrameReport`: each pass and its time, the nodes restyled, laid out and recorded, and the damage |

`{}` writes any of them as text. Decisions:

- **Methods that return plain values, not messages yet.** An answer borrows
  nothing from the `Ui`, so it can be kept, compared, or sent. An enum of
  questions would only repeat the methods' names until there is a socket
  to send it over; then it is added around them.
- **A tree is a list with depths,** as a virtualized list and text both
  want it.
- **Where a property is from** is worked out by `match_rules` when asked, as
  planned. A `PropertyReport` lists all that sets it, the winner first. One
  that is inherited has the settings of the nearest node that sets it, and
  that node's ID. A property's value is what the last frame showed, so on
  its way where it moves; what is declared is written with its variables
  (`var(--ink)`).
- **A rule's place** isn't in `Rule`, which matching reads: each `Stylesheet`
  has a list beside its rules (`Origin`) with each one's selector and line,
  and one name for the file. The macros write it always, and
  `Stylesheet::new`, a `const fn`, drops it without `devtools`, as it does
  the path without `hot-reload`. A proc macro can't see its caller's
  features. The file is as the compiler names it in errors, and hot reload
  replaces the lines with the rules.
- **Values as text** are written by `scenery_ui_style/src/describe.rs`, as CSS
  that reads back as the same. It shares the words of keywords with the
  parser (`word.rs`), but not the parser itself.
- **Frames are reported only after `report_frames(true)`.** `frame` checks once
  and runs one of two versions of itself (`run_frame<REPORT>`), so an idle frame
  has no other. A node that a pass does again has a check of its own, as
  the passes aren't doubled. `frame_cost`, which collected on every
  frame, is gone.

Added for picking: `inspect_node(id)`, a `TreeNode` alone, without
matching rules or listing what is in it, and `pick(window, point)`.

Not in it yet: how a scrollbar looks and fades; the rules in `@starting-style`; the component that made a node.
Setting a property from outside [came with the element
panel](#the-panel-as-built).

By callgrind, without `devtools` every count is the same as before it. With it
and nobody asking, against collecting every frame: a variable changed at the
root −53%, a list's changes −11 to −13%, a resize −9%, and an idle frame
1,391 instructions for 1,220, as the passes, called from both versions, are
no longer compiled into the one frame.

##### Picking, as built

Part 2, 2026-12-24. The tools are a crate, `scenery_ui_devtools`, on
`scenery_ui` with `devtools` and `reactive`; nothing in the framework depends
on it, and it knows no platform. `scenery_ui_winit`'s `devtools` feature
puts them in every window it opens. As in browsers, Ctrl+Shift+C (or
Cmd+Shift+C) starts and stops picking, Escape stops it, and a press selects
and opens the panel.

- **A `Ui` of its own** (`DevTools`), as [planned](#where-the-panel-is). It has
  a window that the host draws over all of the inspected one, sees through,
  and sends no input. The highlight is nodes in it, so what to draw again
  when it moves, and drawing only that, come for nothing, and the
  application's tree, reports and counts don't change by it.
- **What is found is what is drawn:** `Ui::pick` is `hit_test`, but goes by
  `visibility` alone. A node with `pointer-events: none`, or a widget that
  lets a point through, is found, as Chrome's picker does. Both are one
  walk, told which it is by an enum with one variant without `devtools`,
  so `hit_test` then costs what it did.
- **Followed each frame:** the node is looked for again after each of the
  application's frames, so the highlight keeps to what scrolls or grows
  under a still pointer. With no frame it costs nothing.
- **The colours** are Chrome's. Each box is a border as wide as its sides
  are. The label is below the node, or above it, or in it, whichever has
  room, and is kept in the window by fixing the side nearer the middle.
- **Input goes through one place,** `Screen::input` in the host, where
  `Tools` stands between the window and its nodes. A pointer's events
  go where its press went until it is let go of, so an application's press
  is released though picking began, and never sees the release of a press
  that picked. Scrolls still reach the application, to pick what is out of
  view.

##### The panel, as built

Parts 3 to 5, 2026-12-24, in `scenery_ui_devtools` and `scenery_ui_winit`'s
`tools.rs`. F12 or Ctrl+Shift+I (or Cmd) opens it, and so does a pick.

**Its own `Ui` was the right choice**, and stays. Nothing had to be marked or
left out: the panel isn't in the tree or the frames it shows, a flash or a
highlight isn't taken for the application's drawing, `:root` rules don't
cross, and an idle application stays idle with the panel open. What it costs
is a second `FontSystem` (a clone, which shares the fonts) and that the host
has two to draw and send input to, which is `tools.rs`.

- **`DevTools` has two windows,** `over` and `panel`, sized and drawn by the
  host. The panel doesn't know where it is: its buttons say where it is
  wanted (`dock()`), and the host reads that. In a window of its own later,
  `panel` is drawn elsewhere and `over` stays.
- **The host** gives the application the top left of the window and the panel
  the rest, at the right or the bottom, so none of the application's drawing
  or input is moved. The application's viewport is what is left. The edge
  between them is the host's, and is dragged. A pointer goes to what is
  under it, or to what it pressed; keys and text to the side pressed last,
  and the other is told that it lost the keyboard, as a window is.
- **Sections** (`Section` in `panel.rs`) are apart. Each has its nodes
  (`view`), asks the inspected `Ui` for what they show after each of its
  frames while its tab is open (`read`), and may take every frame's report
  (`hear`). Another is one more entry in `Tabs::new`. What more than one
  needs, such as the selected node, is in `Shared`.
- **A section sets signals only to what changed,** so the panel's own frame
  does nothing if the answers are the same. Handlers can't reach the
  application's `Ui`: they set signals too, which the next `read` acts on.
- **The tree** lists the nodes in those that are open: three levels to begin
  with, and down to what is selected. Rows are virtualized (C), each keyed
  by all it shows. Arrow keys go through it, and pointing at a row
  highlights its node.
- **The element panel** has the node's states, handlers, motions, recording
  and how often it was recorded, its boxes, and its properties: each
  setting in a field, the winner first, with where it is. Enter changes it
  there. The value the last frame showed is written where it isn't what is
  set, as for a variable. *All* lists properties nothing sets.
- **`Ui::set_property(id, source, name, value)`** does the changing. In a rule it
  takes hot reload's path: the sheet is replaced by one with that rule
  changed, for every node it applies to. In Rust it is set on the node. The
  file isn't written, and reading it again undoes it. So `devtools` now
  holds the CSS parser, but not `notify`; both features enable
  `scenery_ui_style`'s `replace`.
- **Rendering** has a bar for each frame that did anything, by pass, as tall
  as the slowest shown. It follows the last 120 and keeps 1,200. A click
  looks into one frame and a drag into a range, told of together; the wheel
  zooms at the pointer, and pans with Shift; *Zoom in* goes to the range.
  Looking into any holds them, as they would move away, until *Hold* or
  Escape lets go. The graph is one custom widget, not a node a bar.
- **One table has the nodes,** a row for those that read the same
  (`div.row`): how many there are, and how often they were restyled, laid out
  and recorded. So one node done forty times isn't taken for forty. Pointing
  at a row outlines all of them, and clicking selects one after another. The
  last frame's own nodes came and went too fast to read. Names are taken as a
  frame is heard, as its nodes may be gone when looked at. Chrome tells only
  how many elements a style recalculation affected.
- **Zooming keeps what is under the pointer there,** as the editor's track
  does and by the same sums: the view is a start and a length, neither
  rounded. They were to share one viewport, but don't (decided 2026-12-28):
  the first of these frames goes as more come, there is room after the last,
  and the view follows them until it is held. Little but the sums is common
  to both.
- ***Flash what changes*** fades out each damaged area. The tracking is the
  `Ui`'s, so it is the same on every backend, but what it means differs:
  `vello_cpu` draws those areas alone (and those an older buffer missed),
  while `wgpu` and Vello draw the whole window each frame.
- **The parts of a frame** are named for what they do, each with a few words
  beside it (2026-12-25). `Pass` has the same names:

  | Part | What it is | In [the design](#passes) |
  | --- | --- | --- |
  | Update | scrolling, typing, what follows signals | Reactive flush |
  | Style | which rules apply, and what they come to | Style |
  | Animate | what nodes on their way to another style show | |
  | Layout | sizes and places | Layout |
  | Position | where that is in the window, and what clips it | Compose |
  | Draw list | what changed nodes draw, written down but not drawn | Paint |
  | Other | what is under pointers, scrollbars, accessibility, clean-up | Accessibility |
  | Render (CPU) | drawing it | |

- **Render (CPU)** is the host's to measure (`Presenter::draw_time`, handed to
  `DevTools::drew`), as the `Ui` doesn't draw. On `vello_cpu` it is all of
  making the pixels; on `wgpu` and Vello only readying and submitting the
  work. It is of the whole window, the panel included. Waiting for the
  display isn't in it. It is known only after the panel's own frame, so a
  frame is shown one later, whole, rather than growing once shown.
- **A frame's time isn't all that it costs:** it is what the `Ui` took and
  Render (CPU). Event handlers, the GPU's own work, presenting and waiting
  are left out, so it can't be read as frames a second. The graph says so.
- `NodeReport` gained `recording` and `recorded`, for text to say it too.

Reports are collected while the panel is open, and not once it is closed.
Without `devtools`, callgrind's counts are the same as before picking and the panel.
With the panel open on the 50,000 messages, asking for all it shows took
35–50 µs in a frame that changed nothing it shows, 0.1–0.5 ms while the list
scrolled and rows came and went, and 1.3 ms when another node was selected
(a development build, `Instant`: an idea of the size, not a benchmark).

To add to Rendering later:

- **GPU render time:** how long the GPU itself took. It needs timer queries
  in the `wgpu` and Vello backends, which are answered some frames later, so
  it is added to a frame already shown, as a part of its own: the GPU works
  while the CPU goes on, and the two can't be summed.
- **Event handler time:** handlers run as input arrives, before the frame,
  so `Ui::input` has to measure them, for the next frame to tell.
- **Tooltips on the parts,** once there are tooltips (step 8), that say more
  than the few words beside them.

Not in it: why a node was done again (a state, a class, a variable, its
parent's size), which would say most and which nothing records yet; the
component that made a node, which nothing does either; adding
and removing classes; scrollbars; and the panel's own
accessibility, as the host tells of one tree a window. What using
`scenery_ui` for it missed: `border-bottom` and the other one-sided border
shorthands (added since), `text-decoration` (settings gone over are faded,
not struck through), and tooltips, menus and split panes, which steps 8 to 10 bring.

##### Where the panel is



Wanted 2026-12-24: both, as Chrome has them, switched while it is open.

- **Docked** at a side or the bottom of the inspected window, with an edge
  to drag. The application's viewport is what is left, so its layout and
  width queries answer as in a smaller window. The edge needs only pointer
  capture, which there is.
- **In a window of its own,** moved and sized by the system. The winit host
  opens one window today, so this waits for it to open several. Docked
  comes first.

Tried and [kept](#the-panel-as-built): the panel as a `Ui` of its own, rather than marked roots in
the application's. Pausing the application's motion then doesn't pause the
panel, its frames aren't in the reports, the application's `:root` rules
don't reach it, and docking or floating it changes only where the host draws
it. The host then has two to draw in one window and to send input to.

##### What each part waits for

1 to 5 are built, on the virtualized lists (C), as a tree opened out has
thousands of rows. 6 is a section in 3's panel, and better once springs
and keyframes exist (E). 7 needs a few controls, and touch finished:
scrolling by it, and the `hover` and `pointer` media queries. A window of
its own needs a host that opens several.

### Ownership and borrowing

Rust UIs get slow when the tree is built of owning pointers, as in C++:
`Rc<RefCell<Node>>` children and `Weak` parents mean a reference count
changed on every link followed, a run-time borrow check on every access,
nodes scattered over the heap, and cycles through callbacks that leak.
`scenery_ui` doesn't build trees that way. Rules for the core:

- **The tree is data.** The `Ui` owns the arena; links are `Copy` keys.
  No `Rc`, `Weak` or `RefCell` in the tree. Following a link is a chunk
  lookup and a generation check, as cheap as a pointer and with better
  locality; a stale key fails to resolve instead of reading freed memory.
- **Split borrows.** Node records, kind columns, styles and layout results
  are separate fields, so a pass borrows only what it writes.
- **Contexts.** A widget method gets `&mut self` and a context allowing
  only what its pass may do (Masonry's design); it never reaches the rest
  of the tree directly.
- **Called in place.** A custom widget or a handler's closure is called
  where it is stored, as its context borrows other fields of the `Ui`,
  never the widgets or handlers.
- **Defer, then apply.** The tree doesn't change while an event travels.
  A handler changes it with `EventCx::defer`, which runs a closure with
  the whole `Ui` after dispatch, as Masonry's `mutate_later` and gpui's
  `defer` do: one method instead of a queued copy of each of `Ui`'s.
  It costs an allocation per deferred change, and nothing otherwise.
  Signals (step 5) make it rare: a handler sets one, and the nodes that
  read it update.
- **Flags in `Cell`s.** Dirty and state bits are `Cell`s of `Copy` data
  or atomics (zgui's cell discipline): no run-time borrow checks, and safe
  to read from worker threads.
- **Closures capture handles, not the `Ui`.** Handlers take a context
  argument; signals are `Copy` handles into `reactive_graph`'s arena,
  freed with their node's owner.
- **`unsafe` stays in the arena,** for stable addresses, with property
  tests and Miri. Bounds and generation checks stay unless a measured hot
  loop needs them gone.
- **Builders erase their types** once a node is made, so passes aren't
  instantiated per widget type; virtual calls are only for custom widgets.

The borrow checker pushes toward the phased structure (handlers, flush,
passes) that incremental UIs need anyway, and `Send` and `Sync` make
parallel passes safe to write. Any cost these patterns add shows in the
instruction counts from step 2 on.

### Threading

Single-threaded passes first. The storage allows parallel passes later
(stable addresses, no `RefCell` in nodes, per-node recordings), and the
candidates are, in order of likely payoff: re-recording dirty nodes'
paint, laying out many text nodes, and laying out independent subtrees.
Each goes parallel only above a node count measured to be worth the cost
of splitting the work.

Motion off the main thread, as a browser's compositor runs scrolling and
`transform` and `opacity` animations while script blocks (and as Rune
aims to: today it does so only for an opt-in retained layer's pose, and
on macOS with Metal), waits for layers: a second thread can only move or
fade what is already drawn. The way there is moving pixels, then layers
(`will-change`), then a thread that presents a layer's transform,
opacity and scroll offset from copies of its tracks. The
[animation store](#the-foundation-agreed-2026-12-22) allows it: a track is
worked out from its start and settings alone, so a copy samples the same
anywhere, and the paths that need neither restyle nor layout are the ones
it could take. Worth measuring first where the app's own work holds the
main thread, such as drawing the movie.

## API

Proposed, to show the shape; not final. Builder methods take values or
closures ([Reactivity](#reactivity)).

A component is a function:

```rust
fn transport(clock: Clock) -> impl IntoNode {
    row()
        .items_center()
        .gap(1)
        .child(
            icon_button(icons::START)
                .aria_label("Go to start")
                .on_click(move |_| clock.seek_to_start()),
        )
        .child(
            icon_button(move || {
                if clock.playing() { icons::PAUSE } else { icons::PLAY }
            })
            .aria_label(move || if clock.playing() { "Pause" } else { "Play" })
            .on_click(move |_| clock.toggle()),
        )
        .child(text(move || clock.timecode()).font_mono().tabular_nums())
}
```

Styles are CSS properties; Tailwind's names are shorthands for them:

```rust
// CSS properties under their CSS names.
fn chip() -> Style {
    Style::new()
        .padding((px(2.0), px(8.0)))
        .border_radius(px(9999.0))
        .font_size(px(12.0))
        .background(var("surface"))
}

// The same with shorthands (one candidate syntax; see Styles).
fn chip_short() -> Style {
    Style::new().py(0.5).px(2).rounded_full().text_xs().bg(tokens::SURFACE)
}

button("1x")
    .style(chip())
    .bg(tokens::SURFACE)
    .text_color(tokens::TEXT)
    .hover(|s| s.bg(tokens::SURFACE_HOVER))
    .active(|s| s.bg(tokens::SURFACE_ACTIVE))
    .focus_visible(|s| s.outline_width(px(2.0)).outline_color(tokens::ACCENT))
    .transition_colors(ms(120))
```

A popover owns its open state and anchors to its trigger. This was
written before [the top layer](#the-top-layer)'s design; step 8 settles the
call, which then takes its place from CSS rather than from an argument:

```rust
let open = RwSignal::new(false);
icon_button(icons::SPEAKER)
    .aria_label("Volume")
    .on_click(move |_| open.update(|o| *o = !*o))
    .popover(open, Placement::Top, move || {
        slider(volume).w(px(140.0)).aria_label("Volume")
    })
```

### Standing alone

`scenery_ui` is for any application, of which the player is one (reviewed
2026-12-20). It knows no movie, clock or player: the one node it had for
the player, `Movie`, became `Surface`, a box its host paints into.

- **Drawing:** `canvas(|cx, list| ..)` for a closure's drawing, kept until
  it changes; `custom(widget)` for one with input and state of its own;
  `surface()` for content painted straight into each frame without being
  kept, such as a movie or a game's view. `scenery_motiongfx` scenes draw
  through the same `Sink`, so any of the three shows one.
- **Windows:** `scenery_ui` opens none, so it can live inside any event
  loop: a host gives it `ui-events` input and a `Sink` to paint into, and
  asks whether it needs a frame. It depends on neither winit nor wgpu,
  and must not come to.
- **Hosts:** about 1,000 of the player's 3,000 lines had nothing to do
  with movies, and every app would need them. Step 5 moved them into two
  crates ([as built](#hosts-as-built)), so winit stays at the edge
  (decided 2026-12-21):
  - *Presenters:* surfaces, the device, the pipeline cache and the choice
    of backend. They take anything with a window handle
    (`raw-window-handle`, which wgpu and softbuffer ask for) and its size
    in pixels, not a winit window.
  - *The winit host:* the event loop, opening, resizing and suspending,
    pacing, cursors, and winit's events turned into `ui-events`. It opens
    a window on a `Ui`.

  The player becomes an app on the host, keeping playback, sound, capture
  and how a movie paints. A browser or an embedded device gets a small
  host of its own beside the winit one, or calls `Ui` from its own loop.
  There is no platform trait to implement until a second host shows what
  one would need.
- **What it costs when unused:** features for what is heavy to build
  ([above](#crates-and-features)), and nothing at run time for what isn't
  used. Accessibility is a feature, on by default, and AccessKit asks for
  the tree only once a screen reader or the like is running, so until
  then it costs a check. Transitions stay in the core, in three tiers
  ([Animation](#animation)), costing a node nothing unless it declares
  one, and measured like the rest.

### Reusable components

Decided 2026-12-24, in two levels since 2026-12-25, when parts, values,
customising and themes were settled too; put together from parts since
2026-12-26. The theme, [button and
slider](#button-and-slider-as-built) are built.
Controls any application could use have crates of their own, on
`scenery_ui`'s public API alone. What a component can't do with it, an
application couldn't either, so `scenery_ui` is what to change.

| Level | Crate | As | Has |
| --- | --- | --- | --- |
| Primitives | `scenery_ui_primitives` | Bits UI, Radix, `gpui-base`, `zgui-ui-primitives` | Roles, labels, focus, keys, dragging, opening and closing. No look. |
| Components | `scenery_ui_components` | shadcn-svelte, `gpui-component`, `zgui-ui` | Those with a default look, themed by variables, with variants. |

They are two crates as an application with its own look, such as the
timeline, should need only the first.

- **Each part is a node** to style as any other: `.class(..)`, `.width(..)`
  and handlers work on it. A primitive has a type for each part that a
  person would put something in or leave out, put together with `.child`.
  What the web has the control make itself, such as a slider's fill, it
  [makes itself](#the-webs-names-first).
- **The program holds the value,** given as any other property that a
  person changes too ([bindings](#bindings-and-node-references)):
  `bind(volume)` both ways, `bind_with(get, set)` with a say in it, or a
  closure one way. A control takes `impl IntoBindable<T, M>`, or, if it sets
  values of several types as a slider does, `impl IntoBinding<M, Value = T>`.
- **Parts, states and behaviour are the web's** where it has them,
  [the newest included](#the-webs-names-first), so a stylesheet needs
  nothing of the control's own.
- **A component doesn't say where it is.** A colour picker is only its body,
  put in line or in a popover by who uses it.
- **They aren't the only way.** A primitive is made of what any node can
  do, so an application that wants a slider of another kind writes one from
  `div`s with the same events. What a primitive needs that others would
  goes into `scenery_ui`, under the web's name; what is only its own stays
  private, so that its API is its settings and parts.
- **Behaviour to use again is a function** that takes a node and returns it
  with handlers on it, or a closure to give to `on_pointer`. A node can have
  many of each handler. Svelte has attachments for this as its markup can't
  call functions; Rust needs nothing for it (looked at 2026-12-26). What is
  to end with the node goes in `on_cleanup`.
- **Copying isn't needed.** shadcn's components are copied into an
  application to be changed. A class, a variable or the primitives do here.

```rust
use scenery_ui_components::{Button, ButtonSize, ButtonVariant, Slider};

// With a look: one type for each control.
Slider::new(bind(volume)).aria_label("Volume").class(css::volume)
Button::new("Delete")
    .variant(ButtonVariant::Destructive)
    .size(ButtonSize::Small)
```

```rust
use scenery_ui_primitives::{Slider, SliderThumb, SliderTrack};

// Without: the same settings, and the parts to put together.
Slider::new(bind(volume))
    .aria_label("Volume")
    .class(css::volume)
    .child(SliderTrack::new().child(waveform()))
    .child(SliderThumb::new().child(handle()))
```

- **A component is made of the primitive's parts,** by its public API. The
  settings both have are a trait's (`SliderBuilder`), written once.
- **A part finds its control by [context](#context-as-built),** as Bits UI's
  do, so nothing is passed to it. Outside of one it panics, naming the part,
  what it goes in and the line it was made on.
- **Settings are the root's,** in any order. There is no state to make and
  pass around, as GPUI Kit's `Entity<SliderState>` is.
- **A control that holds an application's content** (a dialog, a menu) will
  have a few parts with a look too, as shadcn's do.

#### Types, traits and names

Agreed 2026-12-26, before building step 10a.

- **Each control is a type of its own,** as `Dialog` and `TextInput` are: a
  `Slider` has `.step(..)` and nothing else does. It sets its role, focus
  and keys, so nobody writes `.role(Role::Slider)`. What the tree stores
  stays a few kinds of node (box, text, field, custom, surface), as they
  are all layout and painting tell apart. Headings and lists are `Div`s
  with a [tag](#elements-as-built).
- **What HTML has as an element is a function, and a component a type**
  (agreed 2026-12-27): `div()`, `h1()`, `label()`, `svg(..)`, but
  `Button::new(..)`, `Toggle::new(..)`, `Icon::new(..)`. Never both for one
  thing. As in JSX, a capital says which it is, and layouts stay short to
  read. An application's `fn section(name) -> Div` is fine; what has
  settings of its own is a type.
- **What every builder has is a trait,** `NodeBuilder` (classes, handlers,
  what is told to assistive technology), with `Styled` as before; holding
  children is another, `ParentBuilder`. A trait rather than a macro
  writing the methods on each type: it is defined once, and a function can
  take any control.
- **A type says which node it is, once, with `AsNode`,** and has `Styled`,
  `Tailwind` and `NodeBuilder` from it. A type that takes children writes
  `ParentBuilder` too, as not all do. `AsNode` is in `scenery_ui_style`,
  beside `Styled`: Rust lets only the crate of a trait implement it for
  every type of a kind. `Style` is no node, so it has `Styled` alone. Most
  components need none of this: a function that returns a `Div` will do. A
  type is for what has settings of its own. It keeps the node it is made on
  in a named field (`node: Div`), and hands on that node's `NodeProps`: the
  style, classes, handlers and accessibility every kind of node has.
- **Methods of an application's own** go on every node with a trait over
  `NodeBuilder`, whose docs show one.
- **What only assistive technology is told starts with `aria_`,** under
  ARIA's names: `aria_label`, `aria_selected`, `aria_value_text`. What
  doesn't is seen, or changes how something behaves, as `set_disabled`. `role`
  keeps HTML's name.
- **Where names and behaviour come from,** in this order: CSS and HTML,
  where they have it and it isn't more trouble than it is worth here; Bits
  UI, for what they lack; then our own. The web is followed for what it
  settles, not for its own sake: where Rust can be simpler, it is.

#### Elements as built

Agreed and built 2026-12-27.

```rust
use scenery_ui::{div, h1, li, ul};

div()
    .child(h1().child("Settings"))
    .child(ul().child(li().child("Audio")).child(li().child("Video")))
```

```css
/* base.css */
@layer base {
  h1 { font-size: 26px; }
  li:hover { background: var(--accent); }
}
```

```rust
Window::new("Settings", (860.0, 700.0))
    .stylesheet(&theme::STYLESHEET)
    .stylesheet(&base::STYLESHEET)
```

- **A node's `Tag` says which HTML element it is.** It is one byte, and
  no other kind of node: `h1()` is `div().tag(Tag::H1)`. From it come the
  name CSS selects it by, the role assistive technology is told (with a
  heading's level) and the name devtools show. A node with none of its own
  is a `div`; text is none, as on the web.
- **`.role(..)` goes over the tag's role** and changes nothing else, as in
  HTML. A tag is for what HTML has an element for, and a role for the
  rest: a slider is a `div` with a role.
- **The elements are a fixed list** (`Tag`), so `buton {}` is an error at
  compile time that lists them. A component is no element: it has a class.
  To add an element, add it to `Tag`, with its role in `ui/access.rs`.
- **They have no look by default,** unlike a browser's: no bullets, bold or
  margins. What does have rules is in `user_agent.css`, under everything:
  `dialog {}`, for its place and size. Devtools show those rules too.
- **Rules for elements are an application's base styles.** They apply once
  the sheet is added, as `:root`'s do, and then to every such element, a
  component's too. A class is more specific and wins; in `@layer base` the
  rules also go under those a component has in a layer. A rule that names
  a class as well (`.card h1`) needs no adding.
- **Components are selected by class inside the library,** never by
  element, so what an application's elements look like is up to it.
- **`label()` names a control** and has a click on it use it: the first
  thing in it that can have focus, or with `.label_for(node_ref)` another.
  Only it has that method. A click gives the control focus and clicks it,
  unless it was on something else in the label that can have focus, or a
  handler prevented it. The control is called by the label's words rather
  than its own, but not over an `aria_label`. It is `:hover` and `:active`
  with its label, as on the web. `ui/label.rs`.

  ```rust
  label().child("Name").child(text_input())

  label().label_for(name).child("Name")
  text_input().node_ref(name)
  ```
- **`svg` is to be an element too:** planned in [svg.md](svg.md#in-the-ui).

By instruction count against 4a60178, idle frames, painting and scrolling
are unchanged. Of the rest of the `ui` harness, a pointer moving onto a row
costs most, +2.6% (843 instructions), and one moving across the editor
+1.0%; all others are under +0.5%. `ui_lists` is at most +0.17%.

#### The web's names first

Agreed 2026-12-25. Where HTML or CSS has a control, a part, a state or a
way to behave, components take it, under its name, even if few browsers
have it yet. Editors then know the CSS, and what is written about the web
holds here. Rust does what CSS can't: values, keys, dragging and choosing.
In this order:

**The web comes before Bits UI for how a control is made, too** (agreed
2026-12-26). Bits UI is a library on top of a browser, so all it has is
elements to put together. We write what the browser is, so where a standard
has the control make a part, ours does, and a stylesheet does the rest: it
can be changed while the program runs, and there is less to write. A
slider's fill, segments and ticks are so. A select is to be as well: its
icon, checkmarks and picker are its own, by the names of customizable
selects. A type for a part is for what an application puts content in, or
where the web has nothing; there Bits UI is the one to follow.

1. **CSS's own pseudo-element or pseudo-class,** from
   [CSS Form Control Styling](https://drafts.csswg.org/css-forms-1/),
   [customizable selects](https://developer.mozilla.org/en-US/docs/Learn_web_development/Extensions/Forms/Customizable_select)
   and the like.
2. **`::part(name)`** for a part that has none, such as a colour picker's
   area, and [`:state(name)`](https://developer.mozilla.org/en-US/docs/Web/CSS/:state)
   for a state that has none, such as a number field being dragged. Both
   are how the web's custom elements show theirs.
3. **A class or variable of the component's** for what is only its look.

| Control | Parts | States |
| --- | --- | --- |
| [Slider](#slider) | `::slider-track`, with `::slider-fill` and `::slider-fill-over` in it, and `::slider-thumb` beside the track; `::slider-segment(n)`, `::slider-tick`, `::slider-tick-label` | `:disabled`, `:active` |
| Switch | `::slider-track`, with `::slider-fill` in it, and `::slider-thumb` beside the track | `:checked` |
| Checkbox, radio | `::checkmark` | `:checked`; a checkbox `:indeterminate` too |
| Select | `::picker(select)`, `::picker-icon`, `selectedcontent` | `:open` |
| Its options | `::checkmark` | `:checked` |
| Number field | `::field-content`, `::step-control`, `::step-up`, `::step-down` | |
| Text field | `::placeholder`, `::field-content`, `::clear-icon` | |
| Colour field | `::color-swatch` | |
| Items of a menu that are on or off | `::part(checkmark)` | `:state(checked)` |
| Toggle | | `:state(on)` |

- **They are plain nodes,** as those of `::part()` are, matched by the
  control they are of. The names are fixed, so a misspelt one is a compile
  error, unlike a part's.
- **`:checked` is for what it is on the web** (changed 2026-12-27; it was
  to be a toggle's too): checkboxes, radio buttons and options, and by the
  draft of CSS's form controls, switches (`<input type="checkbox" switch>`).
  It finds what has such a role and `aria_checked`. A toggle is a button,
  as in HTML: it has `aria_pressed`, and its own `:state(on)`, where other
  libraries have `data-state="on"`.
- **There is no `appearance: base-select`** (or `base`). It is how a page
  gives up the system's control for one CSS can style, and ours are always
  that. `appearance` is an error, as any property we haven't.
- **The draft may change.** Names here follow it.

#### Slider

Agreed 2026-12-25, in step 10a. **The primitive has all the behaviour, as
Bits UI's does; CSS only says how its parts look.** It does what Bits UI's
does:

- one thumb or several, with a least gap between them;
- even steps, or a list of stops;
- ticks, and labels for ticks and thumbs;
- across or down. This is set in Rust, as the keys and screen readers need
  it too, and CSS's `slider-orientation` is still being reworked;
- being told when a thumb is let go, apart from each change on the way, as
  for undo.

All of it is there from the start, as several thumbs change the shape of
the API:

```rust
Slider::new(bind(volume)).min(0.0).max(100.0).step(5.0)

Slider::new(bind(trim)) // [f64; 2]
    .aria_label("Trim")
    .thumb_aria_labels(["Start", "End"]) // or "Minimum" and "Maximum"
    .step_between(1.0)
    .ticks([(0.0, "0s"), (5.0, "5s"), (10.0, "10s")])
    .thumb_label(|value| format!("{value:.1}s"))
```

```css
.trim::slider-segment(2) { background: var(--primary); } /* between them */
.trim::slider-thumb(1):hover { background: white; }
.trim::slider-tick-label { color: var(--muted-foreground); }
```

- **Where the names are from.** The track, fill and thumb are CSS Form
  Control Styling's, which has one thumb. The rest are Open UI's
  [`<rangegroup>`](https://open-ui.org/components/enhanced-range-input.explainer/),
  a proposal: if it changes, so do the selectors, and nothing else.
  Neither names a thumb's label, which is `::part(thumb-label)`.
- **Numbers** in CSS count from 1. Segment 1 goes from the track's start to
  the first thumb, so several thumbs have one segment more than they are.
  A name with no number, or `*`, is all of them.
- **`::slider-fill` is one thumb's.** With several, Open UI says that it
  "is not defined as spanning the space between thumbs", so there is none,
  only segments. Those between thumbs are in `:state(interval)`, Open UI's
  word for them, so that one rule colours them however many there are, as
  Bits UI's one range does. The CSS working group
  resolved on 2026-02-19 to add `::slider-fill-under`, another name for it,
  and `::slider-fill-over`, for the rest of the track, which the draft
  doesn't have yet. The second is taken since 2026-12-27, so that each side
  can show that it is pointed at. The component gives it no background of
  its own: the track shows through it.
- **A thumb is centred on its value** by `translate: -50%`, so it hangs
  over the track's ends by half its size, for which the component's style
  leaves room. Browsers keep it inside, which takes knowing its size, as do
  ticks that line up with it. This way nothing is measured, and thumb,
  ticks and labels are placed alike.
- **One thumb and its slider are one control,** as `<input type=range>` is:
  the root has the role, the focus and the name. With several, the root is a
  group and each thumb has its own, as in `<rangegroup>`.
- **A thumb's label** is text that is seen. The primitive has no part for
  it, as the authors of `<rangegroup>` chose on 2026-10-08: it is any node
  put in the thumb, which it so moves with, and shows by a rule such as
  `.thumb:state(active) .label`. The component's `thumb_label` does that,
  and calls it `::part(thumb-label)`. It is also what a screen reader says
  the value is. `:state(active)` is a thumb that is pointed at, focused or
  dragged, as Bits UI's `data-active` is, so that one of several can show
  alone. [Interest](#interest-as-built) wouldn't do: the slider takes the
  pointer in a drag, so its thumb is no longer pointed at. A label scrolls
  and is cut off with its slider; one that is a popover comes with the
  tooltip (10b), with the same text and part.
- **What reads them** is ours: `cssparser` only finds tokens, and cephal
  lays out boxes. They are matched as `::part()` is, with a number.
- **VS Code** says nothing against these selectors, `::part()`,
  `::picker(select)` or `selectedcontent` (tried 2026-12-25 with its own
  CSS server, which checks no pseudo-element's name). It does warn of a
  property it doesn't know, which a `css.customData` file can tell it of,
  so a property still in draft is worth avoiding.
- **Circular sliders** come later. They need `offset-path`, and dragging
  that goes by angle. So that they can be added, how a point becomes a
  value is to be something the primitive can be given: all of that is in
  `place.rs`. Wavy ones are the same, along another path.

#### Select

[Built](#popover-and-select-as-built) 2026-12-27. Agreed 2026-12-25, after
customizable selects. In step 10b, before the
menu (changed 2026-12-27), which is to move through its list the same way.

```css
.fruit { border: 1px solid var(--border); }
.fruit:open::picker-icon { rotate: 180deg; } /* with transforms (7c) */
.fruit::picker(select) {
  top: calc(anchor(bottom) + 4px);
  min-width: anchor-size(width);
  opacity: 0;
  transition: opacity 140ms, display 140ms allow-discrete,
    overlay 140ms allow-discrete;
}
.fruit:open::picker(select) { opacity: 1; }
.fruit selectedcontent { color: var(--muted-foreground); }
.option:checked { font-weight: 600; }
.option::checkmark { color: var(--primary); }
```

- **The picker is a popover,** in the top layer, whose anchor is the
  select. By default it goes below and flips where it doesn't fit.
- **`selectedcontent`** shows the chosen option. The web copies its nodes;
  here it is made again from the value.
- **What is chosen** is a binding, and options may hold anything that isn't
  itself a control.
- **The system's own picker isn't planned.** winit has none, and it could
  not be styled.

**Moving through a list** is a [focusgroup](#focusgroups-as-built) that menus
and selects share, as arrow keys do nothing in a menu yet: Up, Down, Home and End move, typing
goes to a match, Enter and Space choose, Escape closes. In a menu, Right
and Left open and close a submenu. A closed select opens on an arrow key
without changing what is chosen, as `base-select` does.

#### Tooltip

Done 2026-12-27 (`ui/tooltip.rs`). In `scenery_ui`, as `title` is the
browser's; the components' theme only gives it a look.

```rust
Button::new(PLAY).tooltip("Play")
Button::new(EXPORT).tooltip(|| div().child("Export").child(shortcut("Ctrl+E")))
```

```css
::tooltip {
  margin: 8px; /* the gap, whichever side it is on */
  opacity: 0;
  transition: opacity 120ms, display 120ms allow-discrete,
    overlay 120ms allow-discrete;
}
::tooltip:popover-open { opacity: 1; }
@starting-style { ::tooltip:popover-open { opacity: 0; } }

.delete::tooltip { background: var(--destructive); }

/* In a toolbar, only the first one waits. */
.toolbar:has(:interest-source) [interestfor] { interest-delay-start: 0s; }
```

- **A control stores the text, or a closure that makes nodes,** which runs
  as it shows, and again when a signal it read changes. Its node is made
  then, and removed once it is out of sight. Nodes aren't shared or kept for
  the next: the arena uses their slots again as it is.
- **It is a `Popover::Hint`** in the top layer, and a part of the control
  that shows it, so it is styled from that. In the tree it is **beside** the
  control: in it, a click on the tooltip would be one on the control, and it
  would have the look of a button's text. So it inherits from what the
  control is in. `:first-child` and `:last-child` don't count it.
- **It is anchored to its control** by the default styles: above, or below
  where that doesn't fit. The gap is a margin.
- **Hover, focus, long presses, delays and Escape** are
  [interest](#interest-as-built)'s code, unchanged: the control has the
  tooltip for its target as if by `interest_for`, which goes over it if it
  has both. The delays are on the control, and `[interestfor]` finds every
  control with either.
- **There is no group of tooltips.** One was planned, by an id of ours, with
  a state for when one takes over from another. Open UI does it with
  [`:has()`](#has-as-built), which needs nothing of ours. What that can't
  say is that the next is to appear without a transition when the first has
  one, as both match the same rules.
- **All else is a popover of one's own** with `interest_for`. There is no
  primitive or component of a tooltip.
- **A screen reader** is told a string as the control's description, or its
  name if it has no other, as with `title`; also while it is closed. What a
  closure makes is only told while it shows, so an icon with one is to have
  an `aria_label`. What is seen is never taken from an `aria_` name.
- **`::tooltip` is a name of ours,** as CSS has none. It isn't a `::part()`,
  as those are what a component names, and this is there for any control, as
  `::backdrop` is for any popover. Alone it is for all of them, and is found
  as an element is, so its sheet must be added to the window.

Later, and not to be made harder by this:

- **Moving from one to the next** as one box, its contents crossfading, on
  [mounting and layout animations](#motion-planned-2026-12-23) (7g, 7h).
  Asked for in a stylesheet by something general, not a thing of tooltips,
  and under a standard name: `view-transition-name` is the first to look at.
- **An arrow,** by CSS's
  [`border-shape`](https://drafts.csswg.org/css-borders-4/#border-shape),
  which the border and shadow follow. Our blurred shadows are of rounded
  boxes only, on every backend. Turning it over when the tooltip flips needs
  `@container anchored(..)`.

#### Number fields

Planned 2026-12-26, step 10d: three controls for inspectors, after Svelte
components of the user's own, themselves after Blender's number buttons and
Tweakpane's. The behaviour is in the primitives, each look in the
components.

**Before starting, ask the user for the Svelte code** (the number input,
`NumberTweak`, `VectorInput` and the native slider), or where it is. It
isn't in this repository. What follows says what they do; the code has the
details of how they feel and look. It is a reference for those, not for
structure: its `:has()` rules and effects aren't to be carried over.

**What they share** is two primitives without a look:

- *The number:* a least and most that hold always (`min`, `max`), and a soft
  range that dragging keeps to and typing may pass. One typed past the soft
  range widens it, until the value is back inside. Steps count from `min`,
  or 0, and are rounded so that no `0.30000000000000004` shows. How it is
  shown and how typed text is read are functions, so units work; text that
  can't be read leaves the value alone.
- *The scrub:* a drag that changes it by how far the pointer goes. It
  begins after 4 px, so that a click is still a click. Shift goes a tenth
  as fast and Ctrl ten times, from where the value is and not with a jump.
  Being cancelled gives the first value back. Each change is told of, and
  the last one apart, as for undo.

**The number field** (Blender's) is one box with a label, a value and an
arrow at each end:

- A click on the value edits it, all selected; a drag scrubs. A click on an
  arrow goes one step, and a drag from one scrubs too.
- While it scrubs the pointer is hidden and held in place, so that the
  screen's edge doesn't end it. Without that, where there is a soft range,
  the value follows the pointer over the field's width.
- As a *factor* it has no arrows, a fill for how far along it is, and a
  range of 0 to 1 unless told another.
- Enter and F2 edit; Enter and leaving the field keep what was typed, Escape
  doesn't; the arrow keys go a step, Page Up and Down ten, Home and End to
  the ends.

**The number tweak** (Tweakpane's) is a text field with a small grip at its
start. Dragging the grip shows a line and an arrow from it to the pointer,
which stop at the range's ends though the pointer goes on, and the value in
a tooltip that follows. They are a manual popover anchored to the grip, the
line and arrow painted by a `canvas`. The field fades meanwhile.

**The vector field** is a number tweak for each axis, joined into one box,
over a binding for the whole vector. Options are for all axes, or for one.

A slider with a filled track, the fourth, is the [slider](#slider): its fill
is a part, so it needs no gradient worked out from the value.

*Styling them needs no `:has()`.* In the Svelte ones it finds out what goes
on in one child to style another. Here the primitive knows, and says so on
the root, whose parts any rule can then reach:

```css
/* .control:has(input:hover) .step, .control:has(.step:hover) input */
.size:hover::step-up { opacity: 1; background: var(--input-soft); }
.size::step-up:hover { background: var(--input-strong); }
.size:hover::field-content { background: var(--input-strong); }

/* .control.dragging, .control:has(input.held) */
.size:state(dragging)::field-content { background: var(--background); }
.size:not(:state(editing))::field-content { cursor: ew-resize; }
.size:state(editing)::part(label) { visibility: hidden; }
```

The joined corners of a vector are variables, which `:first-child` and
`:last-child` set:

```css
.axis { --start-radius: 0; --end-radius: 0; }
.axis:first-child { --start-radius: var(--radius); }
.axis:last-child { --end-radius: var(--radius); }
```

What has to be there first:

| What | For | Where |
| --- | --- | --- |
| `:not()` and `:is()`, of the node's own classes and states | `.button:hover:not(:disabled)` | selectors, in 10a |
| `:state(name)` | dragging, editing, held | selectors, in 10a |
| Holding the pointer: hidden, kept in place, told of as movement | scrubbing | a request the host carries out; winit's grabbing differs by platform, so with a way without it |
| `color-mix()` | soft and strong forms of one colour of the theme | colours |
| A field that is read-only until edited | the number field | `text_input` |

`:has()` isn't needed for these, though there is [one](#has-as-built) now: a
state on the root says more, and costs less.

#### Customising

Agreed 2026-12-25. The library's look is all CSS, so it hot reloads and
any of it can be overridden. Restyling a control doesn't take going down to
its primitives. In order of how much changes:

1. **Its variables.** A rule reads the component's own variable and falls
   back to the theme's, so that it can be set on one control, on a panel,
   or on `:root` for every one:

   ```css
   .slider::slider-fill { /* library */
     background: var(--slider-fill, var(--primary));
   }
   .volume { --slider-fill: #ffb020; } /* application */
   ```

2. **Its rules,** with a class of the application's own, and
   [the web's name](#the-webs-names-first) or `::part()` for what is
   inside:

   ```css
   .volume { height: 4px; }
   .volume::slider-thumb { width: 8px; border-radius: 2px; }
   .volume::slider-thumb:hover { background: white; }
   .ink::part(area) { border-radius: 4px; }
   ```

   No element name stands alone, so no `select { .. }` for every select. A design used in many
   places is a function: `fn volume_slider(..)`, giving the class.
3. **The primitives,** for other parts or another arrangement.

Styles written in Rust, Tailwind's short names included, are for one-off
changes and values worked out while running. They go over stylesheets, as a
`style` attribute does, and so over a stylesheet's `:hover` too. No tool
like StyleX is planned: classes that belong to their sheet, CSS checked
while compiling and typed `Style` values do most of what it is for.

Four parts of CSS are to be built for this, first of all in step 10a:

- **`@layer`.** A layer belongs to its sheet, as a class does (agreed
  2026-12-26): two sheets' `@layer base` are different layers. In a sheet
  they go in the order first named; between two sheets' layered rules, the
  sheet whose class the node was given later wins, as before. Rules in no
  layer go over all that are, whichever sheet either is in. Specificity is compared before the order of sheets, so a
  library's `.button:hover` goes over an application's `.record`. The
  library's rules go in a layer; those in none go over them however
  specific they are, as CSS has it.
- **`:not()` and `:is()`,** of what is asked of one node, such as
  `.button:hover:not(:disabled)`. They are worked out while compiling, as
  far as they can be.
- **`:state(name)`,** moved up from 10d for a slider's thumbs.
- **The standard parts and `:checked`,** each when its first control needs
  it: the slider's in 10a. They are matched as `::part()` is, below.
- **`::part(name)`.** Who writes a component says which nodes are its parts,
  and of which root, so that a part stays its component's inside another.
  The root lists the names it may have. A class belongs to its sheet, so an application's
  `.ink .area` can't mean the library's `.area`. `::part()` is the way
  across.
  - *There is no shadow tree.* A colour picker, its area and its strips are
    plain nodes, shown as such by the developer tools, with the part's name
    beside them. On the web `::part()` works only on a shadow host; here it
    has the same syntax and reach on a component made of plain nodes.
  - *It reaches only the component's own parts,* not those of a component
    put in it: `.card::part(area)` leaves a colour picker in the card alone. It
    doesn't depend on how the parts are nested.
  - *A name no part has* can't be known while compiling, as the CSS doesn't
    say which component a class is for. A development build warns when a
    class is given to a component without a part one of its rules names,
    which finds misspellings and wrong components alike. Listing the names
    for `include_css!` was considered, and is more to write than it is
    worth.
  - *Not taken:* shadcn's `[data-slot="..."]`, which reaches into components
    inside, and needs attribute selectors.

#### Themes and variants

A theme is variables, under shadcn's names (`--background`, `--primary`,
`--muted`, `--border`, `--ring`, `--radius`), set on `:root`. The editor's
two palettes already are that list.

```css
:root { --background: #101218; --primary: #48dec2; --radius: 8px; }
.light { --background: #f6f7f9; --primary: #0b8f7a; }
```

- **An application's own theme** is a stylesheet
  [added](#stylesheets-as-built) after the library's, setting only what
  differs.
- **Switching** is a class on the root. On a panel, it is for that panel,
  and for the popovers written in it.
- **Following the system** is a class as well, `system`, which is light by
  `@media (prefers-color-scheme: light)`. Without it a theme is the same
  whatever the system's is ([as built](#the-system-as-built)).

**A variant is a named look the library ships** (`ButtonVariant::Ghost`).
All it does is pick a class that sets the component's own variables, which
the component's rules go by. States then follow without a rule for each
variant:

```css
.button { background: var(--button, var(--primary)); }
.button:hover { background: var(--button-hover, var(--primary-hover)); }
.ghost { --button: transparent; --button-hover: var(--accent); }
.small { height: 26px; padding: 0 10px; }
```

```rust
Button::new("Save").variant(ButtonVariant::Ghost).size(ButtonSize::Small)
// An application's own variant is a class.
Button::new("Record").class(css::record)
```

- **Two of one axis can't be given,** as each is an enum. The library's
  can't be added to, and needn't be: an application's class sets the same
  variables, in a function if it is used often. One that needs a set of
  them writes its own enum. shadcn's are added to by editing its source,
  which is copied into each project.
- **An application's class goes over them,** being in no layer, and so does
  a layered one, being given later.
- **A size is how large it is and whether it is square,** as shadcn's:
  `Icon`, `IconSmall` and `IconLarge` are for an icon alone.
- **A slider has none.** They are added where most applications need them.

#### The gallery

An example application, `components`, begun with the theme and added to as
each control is built. A page for each control shows its variants, sizes
and states (disabled too), the one with a look beside one made from the
primitives, the three ways to customise it, and the code of each. The theme
can be switched while it runs, to one of the example's own too.

#### To settle while building

Public API, to ask about first:

- how a component of components, such as the colour picker, lets the parts
  inside be styled (`exportparts` on the web).

#### Which, and in what order

What the editor uses comes first.

| When | Primitives | For |
| --- | --- | --- |
| 10a | the theme, button, toggle, checkbox, switch, icon, label, separator, slider | The transport and the volume |
| 10b | radio buttons, tooltip, popover, select | The volume, why it is disabled, the speed; the select for every application |
| After the player | menu | Whatever lists actions |
| 10c | colour area, channel slider, field and swatch | The dev tools' colours |
| 10d | [number field, number tweak, vector field](#number-fields) | An inspector's values |
| As an inspector needs them | tabs, split panes, dialog, colour wheel | [Beyond the MVP](#beyond-the-mvp) |

A slider needed nodes to give a number to a screen reader (built
2026-12-26). It also needed `translate`, built on its own ahead of the rest of
[7c](#motion-planned-2026-12-23) (agreed 2026-12-26): it moves a node's
recording, and what is under it is drawn again. [Layers](#layers-planned-2026-12-23)
later move a texture by the same value, so nothing of it is redone.
No `ResizeObserver` or `IntersectionObserver` is needed; each is to be
designed when something needs it. The colour parts share a model that keeps what a colour doesn't say,
such as the hue of a grey, and hold it in the space being edited. A first
picker, on stacked draws, is unfinished on the local branch `color-picker`;
its model, keys and tests are to be taken from there, its drawing isn't.

### Custom widgets

For what boxes and text can't express (the timeline's track), one trait,
every method optional but `paint`:

```rust
struct Track {
    view: TimelineView,
    clock: Clock,
}

impl Widget for Track {
    fn measure(&mut self, cx: &mut MeasureCx, available: Size) -> Size {
        Size::new(available.width, 64.0)
    }
    fn paint(&mut self, cx: &mut PaintCx, list: &mut DisplayList) {
        // Ruler, lane and playhead, in the node's local space.
    }
    fn pointer(&mut self, cx: &mut EventCx, event: &PointerEvent) {
        // Press: capture and scrub. Wheel: scroll or zoom.
    }
    fn accessibility(&self, cx: &mut AccessCx) {
        // The playhead, as an item: an AccessKit node, not one of ours.
        let mut playhead = accesskit::Node::new(Role::Slider);
        playhead.set_label("Playhead");
        playhead.set_value(self.clock.timecode());
        cx.item(0, playhead);
    }
}

custom(Track::new(clock)).w_full()
```

Paint records into a `DisplayList` rather than `impl Sink`, so the trait
stays object-safe; the list is the node's cached recording, kept until
the widget asks to repaint (`cx.request_paint()` from an event or
effect). A widget reads [the theme's
variables](#variables-in-widgets-as-built) as it paints.

#### Nodes or a custom widget

Every node carries fixed costs whatever it draws: about 300 bytes across
the columns, a cephal entry and cache, a place, flags, a recording, and
a step in every walk. A resize costs about 4,800 instructions a node on
the step 2 harness. So dense, uniform content is drawn by one widget,
as gpui's editor lays out, hit tests and paints its own visible lines
rather than making each a node. Estimated from those budgets, not yet
measured on a track: zooming 1,000 keyframes as nodes would cost about
5 million instructions, and as a widget computing x from time over the
visible ones, about 10–20 thousand.

- **Nodes** for what the user sees as a control of its own: its own
  style, states, focus or accessibility entry. Buttons, menus, popovers,
  sliders, panels, the timecode.
- **A custom widget** for dense, uniform, data-driven content:
  keyframes, ruler ticks, waveforms, the navigator's overview, and later
  text and curve editors. It lays out by its own arithmetic, draws only
  what's visible, and hit tests by search (a binary search over sorted
  times, say).
- **Both together:** nodes for layering, custom painting inside them.
  The track is two widgets, one over the other. The marks (ruler, labels,
  stripes and navigator) are recorded again only when the view or the size
  changes. The playhead, with the played range, is recorded again as time
  moves, which is a few shapes. The playhead isn't a node of its own, as was
  planned: a node's place [is snapped](#translate-as-built) to whole device
  pixels, so it would go in steps when played slowly or zoomed in. Nor is
  it an `Icon`, which is such a node. What a widget draws isn't snapped, so
  its line and knob are one path, at a fraction of a pixel.

A custom widget opts out of the general layout and per-item nodes, not
out of the framework. The `Widget` trait gets, in step 3 unless noted:

- **Two-level hit testing:** the tree routes the pointer to the widget
  with a point in its local space; the widget resolves which item is
  under it.
- **Events:** pointer, wheel, key and focus handlers, and pointer capture,
  so a drag begun on a keyframe keeps receiving moves outside it.
- **Damage within the widget:** marking a rectangle of itself, not its
  whole box, so a wide lane where one keyframe changes damages only that
  keyframe's area and the CPU presenter's partial redraw still pays.
- **Accessibility children** (step 6): items reported as AccessKit nodes
  that aren't UI nodes, so keyframes can be reached without being nodes.
- **Shared services:** the text layout cache, style tokens and theme
  colours, so drawn content matches the rest.

The editor's track was two canvases and nodes; the player's is [two widgets](#the-timeline-as-built).

### The DSL, later

The builder is the API the DSL compiles to, so nothing is lost by
starting with it. The DSL, a procedural macro in `.rs` files modelled on
Svelte (see [scenery-plan.md](scenery-plan.md)), comes after the MVP,
with scoped styles parsed at build time into the same `Style` values.

## MVP: the player at editor parity

The features of `zgui_editor`, which this replaced, were the acceptance
list:

- Transport buttons (start, previous frame, play/pause, next frame, end);
  an `MM:SS:FF` timecode and frame counter at 60 fps. Since 2026-12-29 the
  player counts in [real time](#real-time-not-frames) instead.
- The speed (0.1x to 4x), on a button that turns amber away from 1x and
  opens a popover; sound follows speed as tempo. The editor had a menu. A
  person setting a speed wants any value and a few at one press, so ours is
  a slider with a button to go a step down and up, the speed written over
  it, and presets below, as YouTube's (decided 2026-12-27).
- A volume popover with a perceptual slider, shown only with audio and
  sound events, disabled with a reason when no device opens; M mutes.
- The track: ruler with labels about 72 px apart, lane and playhead;
  exact scrubbing; Ctrl or Alt+wheel zoom around the pointer down to four
  frames across, wheel scrolling; a navigator bar while zoomed; paging
  when the playhead leaves the view; autoscroll when dragging past the
  ends, faster further out.
- Keys: Space and K play and pause even with a button focused; J and L
  shuttle (2x, 4x, 8x), K held with J or L steps a frame; arrows step a
  frame (a second with Shift); Home and End; `=` and `-` zoom, `\` fits.
- Narrow widths drop the frame counter (below 720 px), total time (560)
  and start and end buttons (440) rather than wrapping.
- Dark, light and system colour schemes from tokens.
- The editor's headless interaction tests, ported.

And beyond the editor: every backend (the CPU included), accessibility,
and the player's audio sync and startup unchanged.

**One player, two tracks** (decided 2026-12-27). There is no second player
for editing, nor an `editor` feature: `scenery_player` is what a movie is
viewed in, and all of the list above is its own. An
[editor for scripts](scenery-editor.md) is since planned as an application of
its own, which shares these controls. What can be chosen is the
track, by an option of `Window`:

- **the timeline,** with the ruler, zoom, scrolling and navigator. The
  default, as movies have no frame rate of their own and can be sampled at
  any time, so zooming in is how a person scrubs finely;
- **a plain slider,** for a movie that is only to be watched.

The clock, the transport, the speed, the volume and the keys are the same
with either; only the timeline adds the keys that zoom. The timeline is
behind a Cargo feature, on by default, for builds that never show it. The
other features stay for what brings in dependencies: the backends, `audio`,
`a11y` and `capture`.

A `scenery_editor` is another application, planned in
[scenery-editor.md](scenery-editor.md) (2026-12-30): scripts beside their
scene first, and a tree of nodes and an inspector later. It is to be built
on the player's clock, transport and timeline, so they are not to depend on
the player's window.

#### Real time, not frames

Decided 2026-12-29: the player assumes no frame rate. A movie can be shown at
any time and is written in seconds, so frames at 60 fps were neither the
movie's nor the display's, and rounded the time shown. Instead:

- the time reads `M:SS.mmm`, with no frame counter, only the zoom while
  zoomed in, which windows below 560 px drop with the total time;
- the buttons, the arrows and K with J or L step 10 ms;
- the ruler's steps under a second are 10 to 500 ms, and the nearest zoom is
  50 ms across;
- the lane shades every other 10 ms once those are wide enough to tell apart.
  They stay 10 ms, so they grow as it is zoomed in. Shading the ruler's steps
  instead, at every zoom, was tried: the stripes jumped to another layout
  while zooming, which hid how far it had zoomed.

A frame rate belongs to exporting a video, which would choose its own.

#### What is kept of the editor

Decided 2026-12-27: its maths and its behaviour are moved over, and what
holds them is written anew, as most of that is there for zgui.

- **Kept:** `viewport.rs` (zoom around the pointer, panning, pages), the
  steps and labels in `ruler.rs`, the numbers for the shuttle,
  the wheel, scrolling past the ends and the volume's curve, and the
  interaction tests as a list of what has to work.
- **The clock** is a plain struct that `Player::frame` advances, with no
  shared cell, timers or redraw calls. `Playback` gets a direction and a
  speed; the editor plays backwards by pausing and seeking.
- **The pointer** is one `Widget::pointer` with its drag in a field, not five
  listeners sharing cells. The point it gets is in the track's own space.
- **Ruler labels** are drawn with the ticks they belong to, not nodes placed
  by a CSS variable.
- **Scrolling past the ends** while dragging is a step of the player's frame,
  not a frame loop of its own.
- **The transport** is buttons and popovers of `scenery_ui_components`.

### Steps

Sizes are rough, in lines including tests. Each step lands on its own and
is measured (below) before the next.

- [x] 1. **Core** (1,500–2,000; done 2026-12-18, about 2,100): `scenery_ui`
  crate and arena; node record, links, flags; `Div`, `Text` and
  `Custom` kinds; builder; `Ui` with `frame`; headless test harness.
  Only views hold children (text and custom nodes are layout's leaves),
  and tree changes on stale keys are refused with a `TreeError`, since
  handlers will often hold keys to nodes already gone.
- [x] Between 1 and 2: **per-corner radii on every backend and in
  scenery_2d** ([render.md](render.md#per-corner-radii-2026-12-19)), so
  step 2's painter targets four radii.
- [x] 2. **Layout, text and paint** (1,000–1,500; done 2026-12-19, about
  3,400 with tests and docs; [below](#step-2-as-built)): cephal over the tree,
  modelled on zgui's engine layer (`zgui-layout`'s `tree/engine.rs` and
  `key.rs`: keys pass as `NodeId`s unchanged, the node's kind decides
  leaf or container, a `NodeCache` per node) without its inline layer;
  cephal's `block` and `flex` features; text nodes measured through
  `scenery_text`, as scenery_2d's adapter measures them, each text node
  reading a resolved text style kept per node (defaults and direct
  setters now, filled by inheritance in step 4, so nothing is
  reworked); per-node recordings, frame assembly, damage; the `Surface`
  node (then `Movie`). The player hosts a `Ui` and shows the movie through it, with its
  current controls unchanged.
- [x] 3. **Input** (1,000–1,500; done 2026-12-20, about 4,100
  lines with tests, the player and benchmarks; [below](#step-3-as-built)): `ui-events` in, hit testing with bounds
  pruning, bubbling, capture, interaction state, focus and tab order,
  key handlers; the player converts winit events with `ui-events-winit`.
- [x] 4. **Styles** (2,000–3,500 before tests; done 2026-12-21;
  [below](#step-4-as-built)): the property table and `Style`
  (CSS properties, per-corner radii included), classes over the
  interned styles step 2 keeps, with layout apart from paint and text
  styles shared, state refinements, [selectors](#selectors), width
  `@media` queries (grid, transforms and filters wait), shorthands over them (their syntax iterated on the
  player's controls), tokens and themes (the
  editor's palettes),
  text inheritance; stylesheets through `cssparser` and `include_css!`;
  the `hot-reload` feature.
- [x] 5. **Reactivity and standalone apps** (1,200–1,900; done
  2026-12-21), in this order,
  each committed and measured on its own:
  1. resolving [only the property that changed](#only-what-changed-is-worked-out)
     (done 2026-12-21), and only the nodes that use what one above passes on
     (added and done 2026-12-21);
  2. signals, memos, effects and bindings, with owners disposed with their
     nodes; closures for text, properties, `class_if` and `set_disabled`
     ([done](#reactivity-as-built) 2026-12-21);
  3. `show`, `each` and `Selector`
     ([done](#reactivity-as-built) 2026-12-21);
  4. the presenters and the winit host, each a crate, taken out of the
     player ([above](#standing-alone)), which becomes an app on them;
     showing nodes' cursors and reloading stylesheets in development
     ([done](#hosts-as-built) 2026-12-21);
  5. a to-do list on it, whose items are ticked, deleted and filtered
     (typed since step B)
     ([done](../crates/scenery_ui_winit/examples/todo/app.rs) 2026-12-21).
- [x] 6. **Accessibility** (500–800; done 2026-12-22, about 1,900 with
  tests; [below](#accessibility-as-built)): roles, labels, actions, the
  projection, `accesskit_winit` in the winit host.
- [ ] 7. **Transitions**, in two parts. The rest of motion (7c to 7i) is
  [E, alongside](#motion-planned-2026-12-23); the editor needs only these.
  - [x] 7a. **CSS transitions** (done 2026-12-24,
    [as built](#transitions-as-built)): [`transition`](#transitions-in-css)
    and its longhands; the CSS easings (`cubic-bezier()`, `steps()`,
    `linear()`) added to `motiongfx_interp`; blending by each property's
    type from the property table; reversing when interrupted, as CSS
    says; delays; on the tracks, along the cheapest path. The
    `prefers-reduced-motion` media query, read from the system. The to-do
    example's hover, press and focus states use them. Built so what
    follows needs no rework:
    - a track's value is read where the frame uses it: opacity when the
      frame is put together, as a group around the node's recording,
      never baked into it, so a layer can later take it over as a
      texture's opacity, and 7c's transforms the same way;
    - every UI motion is sampled on one animation clock, kept by `Ui`
      apart from the frame's time, so the developer tools can slow it,
      pause it and replay what ran. Its rate and anchor exist only
      with `devtools`; without it the animation time is the frame's
      time, and nothing is computed. It is the UI's alone; a movie keeps its own timeline;
    - tests read what the panel will: a node's animated value and the
      running tracks, through the same queries as the inspector's
      messages; which nodes a frame restyled, laid out or recorded
      again; and frames drawn to pixels by `vello_cpu` at chosen times,
      so a test or an agent can check motion without a window.
  - [x] **Painted pseudo-elements** after 7a:
    [`::backdrop`](#painted-pseudo-elements). Overlay scrollbars were
    their first use, and are now [a plain struct](#scrollbars-look-and-motion).
  - [x] 7b. **Appearing and leaving in CSS** (done 2026-12-24,
    [as built](#appearing-and-leaving-as-built)): `@starting-style`
    and `allow-discrete` for `display`, as the specification has them, for
    nodes that stay in the tree. They know nothing of `show` and `each`,
    whose animations are [their own](#mounting-and-unmounting). Before the
    top layer, as a closing animation decides when a popover leaves it;
    `overlay` came with that layer (step 8), which it needed to be tried.
- [ ] After 7b: **the first developer tools**, with virtualized lists (C):
  [the reading API, the lists, picking, then the docked
  panel](#the-first-version-and-its-order).
- [x] Before 8: **gradient backgrounds** (done 2026-12-25):
  [several gradients in one fill](render.md#several-gradients-in-one-fill)
  on every backend, then `linear-gradient()`, `radial-gradient()`,
  `conic-gradient()` and their repeating forms in CSS and Rust, as a list
  over `background-color` ([as built](#backgrounds)). The editor doesn't
  need them; the colour picker does.
- [x] 8. **The top layer** (done 2026-12-25,
  [as built](#the-top-layer-as-built)): [popovers and modal
  dialogs](#the-top-layer), `:popover-open`, `::backdrop`, `overlay`,
  dismissal, focus given back and kept in.
- [x] 9. **[Anchors](#anchors-as-built)** (done 2026-12-25):
  `position-area`, `anchor()`, `anchor-size()`, `anchor-center`, every
  fallback with `@position-try`, `position-visibility` and `anchor-scope`;
  and [interest](#interest-as-built), for tooltips and submenus.
- [ ] 10. **[Reusable components](#reusable-components)** (2,000–3,000), in
  two crates, primitives and what has a look:
  - [x] 10a. In this order: the `aria_` names, the builders' traits and
    `translate` ([decided](#types-traits-and-names)); `@layer`, `:not()`,
    `:is()`, `:state()`, `::part()` and the slider's parts
    ([the web's names](#the-webs-names-first),
    [customising](#customising)); the two crates, the theme and [the
    gallery](#the-gallery); button and [slider](#slider), with several
    thumbs, ticks and labels; then toggle, icon, label and separator,
    with checkbox and switch
    ([as built](#toggle-checkbox-switch-radio-separator-and-icon-as-built)).
    Built 2026-12-27.
  - [x] 10b. Radio buttons and [focusgroups](#focusgroups-as-built) (built
    2026-12-27); [tooltip](#tooltip) (built 2026-12-27);
    [a popover with a look and select](#popover-and-select-as-built) (built
    2026-12-27), with the arrow keys and typing to a match that a menu is to
    share.
  - [ ] After the player: **a menu,** with submenus and the pointer's way
    across to them. Nothing in the player lists actions.
  - [ ] Before 10c: **[tiled backgrounds](#tiled-backgrounds-planned)**
    (500–900): `background-size`, `background-position` and
    `background-repeat`. The picker's checkerboard is a tiled
    `repeating-conic-gradient()`.
  - [ ] 10c. The colour picker, in the dev tools' popover. The editor
    doesn't wait for it.
  - [ ] 10d. **[Number fields](#number-fields):** the number and the scrub,
    then the field, the tweak and the vector on them. The editor doesn't
    wait for these either.
- [x] 11. **The player's controls on `scenery_ui`** (done 2026-12-28, about
  1,200 and 700 of tests; [as built](#the-players-controls-as-built)):
  today's controls rebuilt, with the speed and volume popovers and the plain
  slider for a track; the editor's clock (direction, speed, shuttle, tempo)
  [written anew](#what-is-kept-of-the-editor) in the player, with its keys.
- [x] After the player: **laying out only what a change of style reaches**
  (built 2026-12-28; [below](#what-a-change-of-style-lays-out)), first planned
  for `absolute` boxes alone.
- [x] Before 13: **[the system colour scheme](#the-system-as-built)** (built
  2026-12-28): a `prefers-color-scheme` media query, a `system` class in the
  components' theme, and `Window::theme` for the player.
- [x] Before 13: **[frames while Windows has the
  thread](#the-system-as-built)** (built 2026-12-28), as when a window is
  moved, or its menu open.
- [x] Before 12: **[variables in custom widgets](#variables-in-widgets-as-built)**
  (built 2026-12-27), for the track to have its colours from the theme.
- [x] Before 12: **painting a part from outside an event** (built
  2026-12-28). While playing it is the frame that moves the playhead, not an
  event. `Ui::update_widget` changes a custom widget and draws again only the
  areas the change returns; `Ui::request_paint_rect` does so for any node, a
  surface's too, through which [a movie's partial
  redraw](render.md#partial-redraw-shared-planned-2026-12-27) is to say what
  changed. A test compares partly drawn frames with whole ones, pixel for
  pixel. A line moving 2.5 px along a 1200×60 track of 100 clips, with the
  pixels the CPU draws (`playhead_frame`, instructions):

  | Drawn again | Instructions |
  | --- | --- |
  | The whole track | 1,391,000 |
  | Where the line was, and where it is | 827,000 (−41%) |
  | One area around both | 614,000 (−56%) |

  `vello_cpu` goes over the drawing once for each area, about 210,000 here,
  so the playhead is to join the two while they are near.
- [x] 12. **The timeline** (done 2026-12-28, about 1,000 and 500 of tests;
  [as built](#the-timeline-as-built)): the rest of the list above, in
  [the player](#mvp-the-player-at-editor-parity); a widget for the marks and
  one for the playhead, on [what is kept of the
  editor](#what-is-kept-of-the-editor); its interaction tests ported.
- [x] 13. **Remove `zgui_editor`** (done 2026-12-28), and with it the
  facade's `editor` feature, the examples' `zgui` and the dependency on the
  zgui fork.

About 13,000–20,000 lines in all, most of it the framework rather than
the editor.

#### Alongside the steps

Moved up from [after the MVP](#beyond-the-mvp) (2026-12-22). The editor
doesn't need them, but every other application does, the to-do list
included. None waits for steps 7 to 13, so they can be built between any
of them; they are in the order they need each other. C and the start of D
are placed: after 7b and before 8.

First, what makes scrolling cheap (decided 2026-12-22), in this order:

- [x] 1. **Coordinate spaces** (done 2026-12-22): a node's place is kept
  in the content of the scroll container it is in, or its window, not
  always in its window. Scrolling then changes one offset, in whole
  physical pixels, and places nothing again. No change in behaviour by
  itself: `Ui::scroll_to` is still private, for scrolling (A) to build on.
  A node gets a space the first time it scrolls, and keeps it. Left to A:
  `position: fixed` in a scrolled node moves with it, where CSS keeps it
  still, and assistive technology is told every scrolled node's place, not
  only the container's (AccessKit takes a transform).
- [x] 2. **Culling** (done 2026-12-22): `Ui::paint_areas` is given the
  areas to draw, several as damage is several, and leaves out the nodes
  outside them, by what they draw rather than by their boxes; `Ui::paint`
  gives it the window. It keeps nothing between frames. Inside the areas
  the picture is the same as painting everything, which a test checks
  pixel for pixel over random trees: partial redraw and moving pixels both
  rest on that. Whole branches are left out by the bounds of what is drawn
  in them, kept beside the hit bounds. They may be too large, never too
  small: they grow at once and shrink when a node is placed again. By
  callgrind, painting 1,000 rows of which 40 show takes 193k instructions
  rather than 2.16M (1.27M without the branches' bounds), and the bench's
  window 101k rather than 215k; list changes take 3–5% more.
- [x] 3. **The area chosen before painting** (done 2026-12-22): the
  presenter takes a closure rather than a painted list, and says which
  areas it will draw (the damage, or more if the window's buffer is
  older), so `vello_cpu` prepares only that too, and an unchanged surface
  beside a change isn't painted. GPU backends ask for everything, which is
  where partial redraw on `wgpu` would start. A movie's background is
  known only once it is painted: when it changes, everything is painted
  again, and the next frame asks for everything at once. In the to-do
  app's window (630×840, release), moving the pointer and keyboard focus
  takes a median 0.11 ms a frame to paint and draw, rather than 0.31, and
  50 such frames matched whole ones pixel for pixel.
- [x] 4. **[Atlas text](render.md#text-methods-planned-2026-12-19-decided-2026-12-22)**
  on the `wgpu` backend (done 2026-12-22). `vello_gpu` prepared text again
  whenever it moved, and scrolling moves all of it; an atlas glyph is one
  more instance. `Text` nodes ask for the atlas; `scenery_atlas` packs
  hinted swash glyphs, origins snapped to whole pixels down and quarters
  across, so scrolling needs no new glyphs. At 1080p, 10k letters moving
  or scrolling take 0.24 ms a frame rather than 13.7 (RTX 3080), and
  planning them about 350 instructions a glyph.

**Partial redraw on `wgpu`** stays possible and optional: measured after
atlas text, and built only if whole frames then cost too much. The steps
above leave room for it: the area to draw is an argument, the presenter
chooses it, the frame is already drawn into a texture that is kept, and
atlas glyphs are kept inside an area as boxes are. Left to it are keeping
the texture's contents, clearing only the damage, and clipping what
`vello_gpu` still draws (icons, paths).

**Moving pixels** (decided 2026-12-23,
[planned below](#moving-pixels-planned-2026-12-23)): on `vello_cpu`, a
scroll copies what stays in view to its new place in the last frame and
draws only what came into view, as zgui does on `wgpu` and browsers did
before compositing. A buffer older than the last frame, as zero-copy
presenting gives (macOS's IOSurfaces, Wayland), is brought up to date by
the shifts since, kept with the damage. **[Layers](#layers-planned-2026-12-23)** are how
`wgpu` scrolls, as browsers do now, and what `will-change` and cheap
`transform` and `opacity` motion need on both backends.

- [x] A. **[Scrolling](#scrolling-planned-2026-12-22)** (done 2026-12-23): containers that
  scroll, by wheel, keyboard and scrollbar, with offsets applied in the
  compose pass; then momentum and overscroll. `zgui-scroll` (2,800 lines)
  is the reference. The to-do list scrolls once it is longer than its
  window.
- [x] B. **[Text input](#text-input-planned-2026-12-23)** (`text-input`, done
  2026-12-24):
  editing, selection, clipboard and input methods. `zgui-edit` (3,800
  lines) is the reference. Text longer than its field scrolls, so after A.
  The to-do list's items can be typed.
  The model is zgui-edit's: the buffer is split into paragraphs, and an
  edit reshapes only the paragraphs it touched. A single-line field is one
  paragraph and costs what one string would (measured), so the same field
  serves everything from a search box to a long document. It isn't meant for
  code-editor scale, such as files of hundreds of thousands of lines or one
  enormous paragraph. Those need a rope and shaping only what is visible,
  as Zed's editor does, and would be a custom widget of their own.
- [x] C. **[Virtualized lists](#virtualized-lists-designed-and-built-2026-12-24):**
  `each` over more rows than are made, only those near the view being nodes. After A. Within D's first path, before
  its panel (decided 2026-12-24), as the inspector's tree is the first
  list that needs it: an application's tree is thousands of nodes. Shown
  by an example of its own beside the to-do list, which stays a small, plain app: a list of
  many thousands of rows of differing heights to scroll, change and
  filter, with headless tests and callgrind cases on the same rows.
  Trees and tables follow later.
- [ ] D. **[Developer tools](#developer-tools)** (`devtools`): the first
  path is [built](#the-panel-as-built) (2026-12-24): the reading API,
  picking, and the docked panel. The rest comes as what it needs is built,
  in [this order](#the-first-version-and-its-order). `zgui-devtools` is
  4,800 lines; `scenery_ui_devtools` has 3,500.
- [ ] E. **[Motion](#motion-planned-2026-12-23)** beyond transitions
  (7c to 7i, 4,600–7,400 with layers): transforms, the Rust motion API,
  springs in CSS, keyframes, leaving the tree, layout animations and view
  transitions. After step 7, and layers within it after transforms.

A comes first of these, as two of the others need it.

#### Scrolling (planned 2026-12-22)

zgui's design, in `scenery_ui`'s `ui/scroll.rs` rather than a crate of its
own: scroll state is bound up with `Ui`'s spaces, places and damage, and a
crate would need a public API to reach them. Momentum and elastic edges
are plain arithmetic, and move out (a small crate, or `motiongfx_interp`
beside its springs) only if the timeline or a canvas wants them too.

In three parts, each finished and measured before the next:

1. **Scrolling** in both axes, made cheap.
2. **The scrollbar**, an overlay.
3. **Momentum and overscroll.**

Moving pixels follows, measured on `vello_cpu`, and none of the three may
stand in its way.

**What scrolls.** `overflow-x` and `overflow-y`, with `overflow` setting
both from one value or two; each `visible`, `hidden`, `clip`, `scroll` or
`auto`. As CSS computes them, an axis that is `visible` or `clip` beside
one that isn't becomes `auto` or `hidden`. `hidden` scrolls only when the
program asks (`Ui::scroll_to`, a node brought into view); `scroll` and
`auto` also by wheel, keys and scrollbar. With overlay bars the two lay
out alike, as cephal's `hidden`, so no space is kept for a bar and
nothing shifts when one appears. A box clips both axes when either clips:
`overflow-x: clip` beside `visible`, which clips one axis alone, is left
for when something needs it.

**How far.** cephal works out each box's scrollable overflow as CSS does,
from the padding box's corner and with the container's end padding, so
how far a container scrolls is that less its padding box, never below
zero. An offset is clamped when it is written, and again when layout
moves the end past it (zgui's rule: never move a reader who is still
inside the content). Offsets are kept in logical pixels; what is drawn
moves by whole physical pixels, as the spaces already do.

**Input**, after listeners, who can prevent it:

- **Wheel**: the innermost container under the pointer that can scroll
  that way takes what it has room for, and passes what is left outward,
  each axis on its own (zgui's chain). A line is the container's own line
  height, and a wheel's notch three of them; a page is the visible height
  less one line, as in zgui; pixels pass as they are. Shift turns a
  vertical wheel horizontal, as on Windows and Linux.
- **Keys**, with nothing focused that takes them and no modifier: arrows
  move three lines, Page Up and Page Down or Space and Shift+Space a page,
  Home and End to the ends. They scroll the nearest container that can,
  from the focused node or else what was last pressed.
- **Focus**: moving it by keyboard brings the focused node into view, by
  as little as shows it, in each container it is in. `Ui::scroll_into_view`
  does the same for a program.

**What it costs.** A scroll writes one offset and marks one node: no
style is resolved, nothing is laid out or recorded, and only the
container's space is settled again. Culling leaves out what is outside
the container's view. Measured by callgrind on a list of 1,000 rows
scrolled by one notch, painting included.

**Fixed boxes and assistive technology.** `position: fixed` in a
scrolled container should stay where it is in the window, as in CSS
(left for later, below). AccessKit is told a container's
scroll position and range; its descendants' places are given relative to
it, through the container's transform, so scrolling sends one node rather
than every one in it.

**Part 1 as built (2026-12-22).** As planned, with `Ui::scroll_to`,
`Ui::scroll_offset` and `Ui::scroll_into_view` public. Layout reports a
scroll container whose content changed how far it reaches without the
container moving, so its offset is clamped and assistive technology told
its range. AccessKit can also scroll a container (`SetScrollOffset`) and
bring a node into view (`ScrollIntoView`). The to-do list scrolls
(`overflow-y: auto`). Two things are left:

- `position: fixed` in a scrolled container still moves with it. Keeping
  it still means painting, hit testing and culling each leaving the
  container's shift out for it, as they add it in walking down; nothing
  needs it yet.
- A container's first scroll places all in it again, and tells assistive
  technology of all of it, as each moves to the container's new space;
  each scroll after tells of the container alone.

Measured by callgrind (`scripts/callgrind/ui`, `scroll_frame`): a notch of
the wheel over 1,000 rows, 40 in view, takes 257k instructions with the
window painted, of which painting is about 193k (as `paint_long`), so the
event and its frame about 64k. Against the commit before, an idle frame
takes 16 instructions more (1,588 → 1,604), a restyle 1.0–1.9% more, list
changes 0.3–0.6%, building 0.05%; painting and hit testing are
unchanged.

**Part 2 as built (2026-12-22)**, in `ui/scrollbar.rs`. Each axis a person
can scroll, with something to scroll, has a bar in a 12 px strip at the
padding edge (8 px when `thin`); where both are, the one across stops
short of the corner. The thumb is drawn 6 px thick (4 thin) in the middle
of the strip, as a capsule, and never shorter than 20 px; the track is
clear. The default thumb is grey at 60% (`#80808096`), seen on light and
dark. Bars aren't recorded: they are drawn over what is in the container
as it is painted, inside its clip and not moved by its scrolling, so
scrolling records nothing again. A press on a bar is the bar's, not the
content's: on the thumb it drags it, which draws it 8 px thick (6 thin)
while held; on the track it pages toward the press, once. What changes a
bar damages
[what it draws](#what-a-changing-bar-draws-again): scrolling damages the whole container already,
content that reaches further its strips, and a new `scrollbar-color` the
same. `scrollbar-width: auto | thin | none` and `scrollbar-color: auto |
<thumb> <track>` are CSS's, the colours inherited; in Rust,
`scrollbar_width` and `scrollbar_color(thumb, track)`, with the two halves
also apart as `scrollbar-thumb-color` and `scrollbar-track-color`.

Measured by callgrind against part 1: the notch over 1,000 rows, its bar
now drawn, takes 0.4% more (257k → 258k); painting a window with nothing
that scrolls 0.08% more, as only a node that can scroll calls the bars'
painter, kept apart from the rest (drawn inline, building their shapes
for every node cost painting 4–8%). Styles reaching many nodes take
1.2–1.7% more and building 0.4%, as the inherited text style carries the
bars' colours; hit testing is unchanged.

**Remaining work**

- A press on the track still pages once. It could repeat as a held arrow
  does.
- Inline bars would need layout to account for their space. The overlay
  stays inside the padding edge. No space is reserved when a bar fades.

#### Scrollbars' look and motion

How bars look and when they show is a plain struct, `ScrollbarStyle`, that
the application sets for the whole `Ui`. CSS goes over it for a box:
`scrollbar-width` and `scrollbar-color`, which are standard, and
variables for sizes, colours under the pointer and the time a bar stays. See
[the README](../crates/scenery_ui/README.md#styling-overlay-scrollbars).

Until 2026-12-27 bars were made of `::scrollbar` and three more
pseudo-elements, with states and transitions of their own and defaults in
the user-agent sheet. That took about 500 more lines, for rules only that
sheet used, and it isn't standard CSS either. What it could do and this
can't: a transition for each property, a look for each axis, one for a
thumb that is dragged apart from hovered, and arrows in a colour of their
own.

**What CSS doesn't set.** Whether bars always show, how long they fade and
whether they have arrows are only in Rust. Variables are cheap to add, as they
parse and inherit already: one that is a length is a line in `bar_look`.
What a bar reads is noted among what its box uses, so changing a variable
styles that box again, and its bars.

**Motion.** A bar moves two numbers between 0 and 1: how much of it shows,
and how far it is to its look under the pointer. Each is a `Fade` in
`ui/scrollbar/animation.rs`, which eases out and turns from where it is, in
the part of its time that the way back is of the whole. They aren't in the
shared motion list, so devtools doesn't list them, but they go by the same
clock, `skip_transitions` and reduced motion.

- **Hidden, a bar isn't there,** so the hit test passes through it, and
  hovering its area does nothing. All through a fade it still is, so the
  pointer can catch it.
- **The wait before a fade isn't part of the fade.** Content that moves
  and a pointer that leaves the bar or lets go of it set until when the
  bar stays, 800 ms on unless set and at least 100 ms. With no delay in a fade, each change turns it at once.
- **What appears under a still pointer is hovered in the same frame.** A
  bar that turns has the pointers looked at again, once a frame.
- **The bar's thickness is that of its widest thumb,** so what can be
  grabbed, the arrows and the corner stay still as the thumb widens. The
  thumb keeps its distance from the edge and grows toward the content, so
  it is centred in a track that comes with the hover.

A held arrow repeats by a frame deadline, 400 ms after the press and every
100 ms from then on, while the pointer is over it.

**Storage.** Only axes with something to scroll have a state, and only
those that move or wait to are looked at each frame. A size, a colour or
an input that changes queues its box. The painter emits rectangles over the
content, inside its clip, so a fade lays out and records nothing again. A
test compares partial redraws against a fresh render over 160 frames, with
turned fades and changed styles.

#### Painted pseudo-elements

`::backdrop` is something a node paints besides itself. It adds no
children, layout boxes, tab stops, recordings or textures. A
pseudo-element selects a style target; its owner determines what draws and
where.

`scenery_ui_style` parses a terminal pseudo-element separately from the
classes and states of its owner. The rule stays indexed under the owner's
class, including its ancestor and media dependencies. During matching the
node and each part accept only their own rules. Variables, font-relative
lengths and `currentcolor` resolve in the owner's inherited context.

A `Target` in `ui/pseudo.rs` identifies the owner by its generational ID
and the part by name. `Target::transition` shares the node transition code
for easing, delays, interruption and reversal, and `Moves::Pseudo` exposes
the part and property to devtools. After owners have resolved their parts,
`Ui::sample_parts` visits the shared motion list and hands each its values.
Removing a node invalidates its ID.

To add another: name it in `PseudoElement` and the selector parser, resolve
its `Target` when its owner's style changes, retain only painted fields,
and take its samples in `Ui::sample_parts`. Highlights such as
`::selection` would also need ranges from the text engine. Generated
content that participates in layout would need boxes. Tooltips and popovers
remain ordinary nodes in the [top layer](#the-top-layer).

#### What a changing bar draws again

A bar that fades, or whose thumb widens under the pointer, damages its thumb
alone, before and after (2026-12-24). It damages its whole strip only if
something behind the thumb has a colour or it has arrows, before or after:
a background that comes and goes with a hover is drawn whole. Before, it was
always the strip. Working out where the thumb is costs a fade 1,460
instructions a frame, and a scroll about as many for each bar it wakes. A scroll still damages all it scrolls, until
[pixels are moved](#moving-pixels-planned-2026-12-23) or there are
[layers](#layers-planned-2026-12-23).

#### Scrollbar instruction counts

**As a plain struct (2026-12-27)**, against `773e3d8`: moving onto a thumb
and its frame takes 80,693 to 53,643 instructions (-33.5%), a frame during a
fade 3,831 to 4,117 (+7.5%), as it looks up the bar's variables again, and a
variable changing throughout the tree 213,396 to 211,424 (-0.9%). The other
40 cases are within 0.6%. What follows is of the pseudo-elements before it.

Callgrind in WSL, `23f16c3` against `3700ab3`, using the same UI harness
on both sides. The 38 cases count CPU instructions, not time or GPU work.
Reproduce from the repository root in WSL with

```sh
bash scripts/callgrind/ab.sh ui-scrollbars 23f16c3 scripts/callgrind/ui \
    scenery_ui scenery_ui_style scenery_ui_macros scenery_text \
    scenery_render scenery_render_vello_cpu scenery_render_vello_common
```

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Build the editor with classes | 17,264,441 | 17,270,890 | +0.04% |
| Idle editor frame | 1,128 | 1,119 | ?0.80% |
| Change a variable used throughout the tree | 204,948 | 201,448 | ?1.71% |
| Paint the window | 97,886 | 97,886 | unchanged |
| Ordinary opacity transition | 2,137 | 2,137 | unchanged |
| Wheel notch and paint over 1,000 rows | 247,641 | 248,619 | +0.39% |
| Mid-glide frame and paint | 246,877 | 248,498 | +0.66% |
| Move onto a thumb and frame | 67,615 | 82,937 | +22.66% |
| Frame during a fade | 1,128 | 2,604 | +1,476 instructions |
| Caret blink in 1,000 paragraphs | 25,189 | 26,498 | +5.20% |
| Select in 1,000 paragraphs | 36,061 | 38,085 | +5.61% |

The two new cases exercise the same pointer or clock input before and
after. Neither includes paint. The earlier UI has no response to thumb
hover beyond ordinary pointer handling, and its fade frame is idle.
The largest hit-testing entries in the hover profile are unchanged.
The new path resolves the parts and starts their transitions on entry.
The fade profile includes writing the sampled value and marking damage.
The extra work matters for text fields with scrollbars too. On a short
field the blink takes 6,539 instructions against 6,541.

An earlier version checked whether each node getting inherited values
needed scrollbar styles. The variable case rose to 217,075 instructions.
After inspecting the style pass in the profile, the check moved to
nodes resolving their own box. Part dependencies on inherited values
are recorded on the owner. Only axes with recent movement need checking
for the end of scrolling.

**Inward growth and interrupted reveals.** The same 38 cases with
`ad7acf1` as the baseline measure the edge margin and hover delay
together with the changes to sampling, damage and hit testing.

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Idle editor frame | 1,119 | 1,120 | +1 instruction |
| Mid-glide frame and paint | 248,498 | 248,706 | +0.08% |
| Move onto a thumb and frame | 82,937 | 83,821 | +1.07% |
| Frame during a fade | 2,604 | 2,378 | -8.68% |
| Caret blink in 1,000 paragraphs | 26,498 | 26,078 | -1.59% |
| Select in 1,000 paragraphs | 38,085 | 37,416 | -1.76% |

The long selection case moves the pointer and paints while the bar is
waiting to fade. A pointer well inside the field skips thumb geometry.
A waiting transition keeps its displayed value unless the part styles
were refreshed. The profile still includes 430 instructions in
`bar_at` and 1,624 in `paint_scrollbars`. These are inclusive totals,
including work the field already did before animated bars.

Entering a thumb changes the matched rules and starts transitions.
The entry profile includes 63,082 instructions in ordinary hit testing
and 2,457 in `Target::transition`. A subsequent fade frame can write
opacity directly and damage the known strip without looking up its
width again.

**Clock-based reversal and per-property delays.** The same 38 cases
against `8abc207` include the shared timing lookup, immediate hover
reveal and sampling independent of scrollbar refreshes.

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Idle editor frame | 1,120 | 1,123 | +3 instructions |
| Ordinary opacity transition | 2,138 | 2,169 | +31 instructions |
| Mid-glide frame and paint | 248,706 | 248,698 | -8 instructions |
| Move onto a thumb and frame | 83,821 | 84,902 | +1.29% |
| Frame during a fade | 2,378 | 2,360 | -0.76% |
| Caret blink in 1,000 paragraphs | 26,078 | 26,160 | +0.31% |
| Select in 1,000 paragraphs | 37,416 | 37,498 | +0.22% |

The entry profile still includes 63,082 instructions in ordinary hit
testing. `Target::transition` now accounts for 3,389 instructions.
The part pass checks the shared list whenever motions run, even for
an ordinary opacity transition. This keeps the lifecycle independent
of the presence of scrollbars and avoids a second list of tracks.
The long selection profile has no part write during the delay.

**Visibility, arrows and states alone.** The same 38 cases against
`ad8f080`. Bars now start hidden and take a visibility track beside the
opacity's, so the hover and fade cases do other work than before.

| Case | Before | After | Change |
| --- | ---: | ---: | ---: |
| Idle editor frame | 1,123 | 1,145 | +22 instructions |
| Change a variable used throughout the tree | 201,454 | 207,126 | +2.82% |
| Paint the window | 97,886 | 97,886 | unchanged |
| Ordinary opacity transition | 2,169 | 2,255 | +86 instructions |
| Wheel notch and paint over 1,000 rows | 248,822 | 254,997 | +2.48% |
| Mid-glide frame and paint | 248,698 | 251,967 | +1.31% |
| Move onto a thumb and frame | 84,902 | 92,787 | +9.29% |
| Frame during a fade | 2,360 | 3,527 | +1,167 instructions |
| Caret blink in 1,000 paragraphs | 26,160 | 26,532 | +1.42% |
| Select in 1,000 paragraphs | 37,498 | 37,667 | +0.45% |

The variable case first rose by 9.30%: every node resolved asks whether
its visibility turns. That check is now inlined, and the rest is called
only where it does or something moves.

A later tidy of the painting against `1be2fec`: a box that scrolls but
shows no bar, as a text field, skips painting bars, and the rest paint
in one pass over each bar, placed once. A caret blink in 1,000
paragraphs takes 25,013 instructions (-5.73%), a notch over 1,000 rows
254,936 (-0.02%), moving onto a thumb 92,380 (-0.44%), an idle frame 12
more, and a frame during a fade the same.

**Part 3, planned (2026-12-22)**, on the
[animation foundation](#the-foundation-agreed-2026-12-22), each committed
and measured on its own:

1. *The clock* (done 2026-12-23): `Ui::frame(now)`, `Ui::next_frame()`
   in place of `needs_frame`, and the winit host's frames on a phase
   (`Cadence`, in `scenery_ui_winit`). The host's clock counts from when
   its screen was made; the harness keeps its own, moved on by
   `Harness::wait`; capturing stills passes no time, as a seek goes back
   and the UI's time doesn't. Measured by callgrind (`AB_OWN_HARNESS=1`,
   as the harness's calls changed): every frame takes 16 instructions
   more, keeping the time (idle 1,603 → 1,619); nothing else changed.
2. *The store, and glide* (done 2026-12-23, in `ui/motion.rs`): a
   wheel's notch, a key's step and a press on a scrollbar's track glide
   to where they ask over 240 ms (zgui's duration); a notch while one
   glides adds to where it goes and keeps its speed. Pixel deltas, from a
   touchpad, still move at once, from what shows: the fingers are the
   motion. `Ui::scroll_to` goes at once and stops a glide; the offset is
   clamped as it moves, as `scroll_to` clamps. `Harness::settle` runs
   frames until nothing moves. Measured by callgrind: a frame with
   nothing moving takes 4 instructions more (1,619 → 1,623); a notch over
   1,000 rows up to its first frame that moves them 1.3% less than the
   notch did at once (256k), as it moves less; each frame of the glide
   about what that notch took (255k, painting about 193k of it), some 15
   to a notch, which moving pixels is to cut.
3. *The phase, and momentum* (done 2026-12-23): `Input::Scroll` carries
   a scroll with its `ScrollPhase` (`Discrete`, `Started`, `Moved`,
   `Momentum`, `Ended`), for hosts that know it; a scroll sent as
   `ui_events`' alone is a notch for lines and pages and fingers moving
   for pixels (`ScrollPhase::of`), as before. The winit host reads the
   phase from winit's `MouseWheel`, a line delta being a notch whatever
   its phase. A gesture's first movement latches it to the container
   that takes it, as browsers and AppKit do: the rest of it moves that
   alone. Its speed is measured from the events' times (theirs, not the
   frames' clock: only gaps are used), averaging each with the last, and
   a gap over 100 ms means none (zgui's). Letting go coasts from that
   speed, spent exponentially to 0.2% a second (zgui's rate), worked out
   in closed form to where it stops (below a pixel a second) or meets an
   end, which overscroll will take past; new fingers or a press catch
   it. `Ui::set_coasting(false)` leaves it to the system, which the winit
   host does on macOS, where the system's momentum arrives as scrolls
   (step 5). Measured by callgrind: a
   notch takes 0.16% more (256k to 257k), passing through the gesture's
   bookkeeping; nothing else changed.
4. *Overscroll* (done 2026-12-23): while a gesture pulls past an end,
   the content follows by a twentieth of the pull, as AppKit's rubber
   band does (`scroll::STIFFNESS`, below). Back toward the end it
   moves as far as the fingers do, as WebKit's does on newer macOS:
   unwinding the pull first swallowed a flick the other way. The
   stretch is kept
   apart from the offset, as zgui's is: a sparse list of the containers
   stretched (`scroll::Edge`), while layout always clamps the offset and
   the scrollbar and `Ui::scroll_offset` read it alone. The space keeps
   the offset exactly; the stretch is added only where its shift is
   worked out (`Spaces::settle`). At first the space kept the sum and
   the offset was read back as the sum less the stretch, which for some
   lengths rounds to just short of the end: a later scroll then seemed
   to move the list and threw its edge again, the Mac's jumpy flick
   (c1831a5 covered it by ignoring moves under 1e-6, since removed). The scrollbar's thumb is squeezed
   against the end pulled past, by the share of the view left empty, as
   macOS's is: worked out from the stretch as the bar is painted, in the
   whole pixels the content moves by, so it needs no state or damage of
   its own. A gesture with nothing left to
   scroll stretches the outermost container that scrolls its way, as a
   page does. Fingers hold the edges they touch; when they lift, a
   gesture goes stale or a notch arrives, every edge not already going
   back springs back to its end with no bounce (`motion::RUBBER`,
   from the fork's `SpringCurve::moving`, which starts from where it is
   and moving, settling within a quarter pixel and under 4 px/s), so no
   edge is left stretched. New fingers grip an edge still going back.
   A coast meeting an end throws the edge past it, springing from there
   at 0.31 of its speed (AppKit's, zgui's): 3,000 px/s goes about 27
   past. Wheel notches and keys never overscroll.

   *Matched to macOS 26.3 (2026-12-23)*: AppKit's own
   `_NSElasticDeltaForReboundDelta` divides the pull by 20, and
   `_NSElasticDeltaForTimeDelta` moves an edge `x` past, let go at `v`,
   by `(x + 0.31·v·t)·e^(−12.5·t)`: a critically damped spring (stiffness
   12.5²) started at `0.31·v − 12.5·x`, so it falls back at once rather
   than from a standstill. An `NSScrollView` given the same made-up
   gesture (840 px in steps of 60) peaks 61.5 px past and is 24 past
   after 203 ms; ours, 63 and 28, about a frame behind. That view was
   on AppKit's older scrolling path, as made-up events don't move one on
   the newer. The band before (`d·(1 − 1/(0.55·x/d + 1))`) is UIKit's,
   and gave up to eleven times as easily. WebKit's source names a newer,
   hyperbolic band in AppKit, which 26.3 doesn't have.

   *Fixed 2026-12-23*: at first the stretch was the offset itself, left
   unclamped while the fingers held it or a spring moved it. On a Mac, a
   fast flick past an end snapped back instead of springing: after the
   lift, a scroll the host reported as a movement rather than momentum
   stopped the spring, nothing restarted it, and the next layout clamped
   the offset at once. Keeping the stretch apart makes that state
   impossible: an offset past its end can't exist, and an edge the
   fingers don't hold always has a spring. Measured by callgrind: a
   notch 0.02% more (256,529 to 256,593), a glide 0.008%, an idle
   frame one instruction. Off by default (`Ui::set_overscroll`); the winit host
   turns it on for macOS, where the system's momentum arrives as a
   second gesture after the fingers' and stretches the edge the same
   way. The spring brings `motiongfx_interp` into `scenery_ui`, as step
   7's easings will: curve maths with no timeline, which the
   independence test now allows (no other MotionGfx crate). Measured by
   callgrind: a glide frame takes 0.13% more (254,855 to 255,177),
   asking whether layout may leave each scrolled container stretched; a
   notch 0.08% less; idle frames and the rest the same, within 0.07%.
5. *Rails and the system's momentum* (done 2026-12-23): a gesture's
   first movement, at least twice as far along one axis as the other
   over its first 10 px (its first event alone let a stray pixel across
   lose a whole flick down), keeps the rest of it, its coast included, to that axis (zgui's, as
   AppKit's `usesPredominantAxisScrolling` and Windows' touchpads do);
   otherwise it moves both ways. On macOS, the winit host reads
   AppKit's two phases back with an `NSEvent` local monitor
   (`scenery_ui_winit/src/macos.rs`, zgui's), matched to winit's event
   by its delta, so the system's momentum arrives as
   `ScrollPhase::Momentum`. With coasting left to the system, a gesture
   outlives its fingers lifting, and its momentum moves what the
   fingers moved, on their rail, up to an end: there the edge is thrown
   past by its speed and the rest dropped, never passed on to the page
   around it; fingers that let go of a stretched edge drop it all
   (AppKit's), unless they were moving back from it. A gesture's first
   event moves too, as an `NSScrollView`'s does. A movement after the lift is taken as momentum, and
   momentum with the fingers still down lifts them first (zgui's). The monitor and its two dependencies (`block2`,
   `objc2-app-kit`, the versions already in the lock) are compiled only
   for macOS; clippy checks it for `aarch64-apple-darwin`, and it ran on
   an M4 Mac (macOS 26.3) on 2026-12-23, with momentum read as such.
   Measured by callgrind: no change (a notch 3 instructions more). The
   Mac's fixes and tuning that followed (c1831a5 to 4865d93) cost a
   notch and a glide 0.02% each, and nothing else. Windows sends every
   scroll, a touchpad's included, as wheel lines with no phase (winit
   0.30), so none of the gesture code runs there.
6. *A notch that jumps* (done 2026-12-23): `Ui::set_wheel_glides(false)`
   makes a wheel's notch jump to where it scrolls, as terminals and code
   editors do (VS Code's `editor.smoothScrolling` is off by default),
   rather than glide; keys and the scrollbar glide either way. A glide
   it catches goes on from what shows. Overscroll and momentum stay
   macOS's: as winit is read, Windows sends a precision touchpad as
   fractional wheel lines with no phases (unconfirmed on hardware), so
   there a touchpad glides or jumps as a notch does. Turning overscroll
   on without phases would also need a gesture to time out on the
   frame clock, not only at the next scroll.

   *Content that fits* (noted 2026-12-23): a container that scrolls a
   way stretches that way even when its content fits, as macOS's lists
   (Finder, Notes, Mail) and Safari's pages rubber-band vertically when
   short. zgui stretches only content that overflows, as iOS does unless
   told to always bounce. Across, only content wider than its container
   stretches, as AppKit's lists: CSS turns the to-do list's
   `overflow-y: auto` into scrolling across too, which first let a
   sideways swipe stretch it. A container that never bounces would take
   CSS's `overscroll-behavior: none`.

**Left room for:**

- *The scrollbar*: an overlay at the padding edge on each axis that
  scrolls, the thumb slimmer than where it can be grabbed, the track
  clear. Drawn and hit from one struct of paint settings, which later
  styling fills. `scrollbar-width: auto | thin | none` (`none` scrolls
  with no bar) and `scrollbar-color` are the container settings.
  [`ScrollbarStyle`](#scrollbars-look-and-motion) holds the rest. Inline placement remains future work.
- *Momentum and smooth scrolling*: tracks in the
  [animation store](#the-foundation-agreed-2026-12-22), which keep frames
  coming while they move as transitions (step 7) will, so there is one
  such path and not two.
- *The phase of a scroll*: whether a gesture started, moves, coasts or
  ended, which momentum and overscroll need. ui-events' scroll event has
  no phase and ui-events-winit drops winit's, so the winit host reads it
  from winit's `MouseWheel` itself. As zgui does, a line delta is a
  discrete wheel notch whatever its phase (winit reports notches as
  `Moved` on X11, Wayland and Windows), and a pixel delta takes winit's
  phase.
- *Moving pixels*: [planned below](#moving-pixels-planned-2026-12-23).
- *Scroll events* for listeners: `on_scroll`, built with
  [virtualized lists](#virtualized-lists-designed-and-built-2026-12-24)
  (C).

#### Moving pixels (planned 2026-12-23)

A scroll damages its whole scrollport, so everything in it is painted and
drawn again, though all but the strip that came into view is already in
the last frame, a whole number of pixels from where it now goes. Copying
it there is the cheapest frame a scroll can have: one copy of the port, no
memory kept. zgui does it on `wgpu` (`zgui-runtime/src/window/scroll/shift.rs`
decides, `zgui-render-wgpu/src/frame/shift.rs` copies), as WebKit and
Firefox did before compositing. Here it is for `vello_cpu`, where drawing
is the whole cost; `wgpu` scrolls by [layers](#layers-planned-2026-12-23),
as browsers now do. A frame that can't be moved is drawn as now, so a
refusal costs the saving, never the picture.

**When.** A copy moves every pixel in the port, so it is wrong only where
a pixel in the port shouldn't move. One case can't be put right after the
copy, and refuses: what shows behind the content isn't one flat opaque
colour (the container's own background, or, walking up as zgui's
`zgui-paint/src/shiftable.rs` does, an ancestor's with nothing painted
between), as a gradient, an image or translucency stays while the content
moves. Layers draw that case. The rest is damage drawn after the copy:

- something outside the container drawn over the port: its area, and its
  area moved by the shift, where the copy put its pixels;
- rounded corners: the four corner squares;
- two containers moved: a copy each when their ports don't overlap,
  otherwise the outer one's alone and the inner one drawn;
- changes inside the container before it moved (a row removed in the
  same frame): their damage moved by the shift with them; changes after
  it, where things now are;
- the strip that came into view, and the container's scrollbars.

Each frame, `Ui` gives each window its shifts (the scrollport in
physical pixels and how far it moved, in whole ones; the spaces snap
offsets, overscroll included) with the damage they leave, or why it
refused, as an enum developer tools show. The same record gives scroll
events to listeners.

**Presenting.** `scenery_present`'s `Frame` gains `shifts`, with `damage`
holding the rest. A presenter that keeps no pixels adds the ports to the
damage itself, so falling back is in one place. `vello_cpu` copies rows
in place (`copy_within`, from the end the move goes toward), then draws
the damage as now.

**Older buffers.** Presenting without a copy can't give back the frame
just presented, which is on screen, so its buffers are 2 or more frames
old: macOS's IOSurfaces (2 when the compositor keeps up, from the
softbuffer change below) and Wayland's. Windows and X11 copy on present
and give the last frame (age 1). `vello_cpu` already keeps the last few
frames' damage to bring an older buffer up to date (`scenery_present`'s
`cpu.rs`); each frame's shifts are kept with it. For a buffer `n` frames
old the shifts since are added, the port copied once by their sum, and
each frame's strip and damage drawn, moved by the shifts after it. That
holds while the same containers moved in each frame; when they differ,
the ports are drawn as a refusal. Keeping a copy of the last frame
ourselves, a frame's memory and a copy each present, is the fallback if
adding shifts proves messier than measured.

**softbuffer on macOS.** Its released backend (0.4.8) makes a new buffer
each frame and reports age 0, so on macOS partial redraw does nothing
there: every CPU frame is drawn whole. Upstream has it in two parts:

1. On master, unreleased (0.5), which `scenery_present` uses from a
   checkout beside Scenery's (done 2026-12-23, tried on a Mac): one
   buffer kept across frames
   ([#343](https://github.com/rust-windowing/softbuffer/pull/343)), age 1
   after a present, so partial redraw and moving pixels work there as on
   Windows and X11. QuartzCore still copies the whole buffer on each
   present (1.3–4.2 ms in #329's benchmark), a cost per frame whatever
   changed. 0.5 also gives rows a stride: the presenter draws a whole
   frame straight into the buffer when rows are as wide as the frame, and
   through its scratch buffer when they aren't. Pixels are written
   opaque, as 0.5's default `AlphaMode::Opaque` asks (debug builds check
   every pixel), in the order `PixelFormat::default()` gives: BGRA8, or
   RGBA8 on the web and Android.
2. A draft, [#329](https://github.com/rust-windowing/softbuffer/pull/329)
   (madsmtm): the buffers are IOSurfaces the compositor reads directly,
   in a pool each with its own age, as the Wayland backend's are; present
   takes 50–150 µs. Its review found two blockers, both fixed on the
   fork (2026-12-23) and tried on an M4 Mac (macOS 26.3):

   - *A surface a frame, never freed*: `next_buffer` checked only the
     back buffer, and while a window is minimized, hidden or on another
     Space the compositor keeps an older one, which became the back
     buffer again after each present: 2,650 surfaces and 9.9 GB in a
     minute, minimized at 60 Hz, with 2 in use. Now any free buffer is
     drawn into, never the front one, at most 5.
   - *The age overflowing* after 255 presents, panicking in debug builds:
     it saturates.

   A third commit draws into the free buffer presented most recently
   rather than the oldest, answering #329's question whether double
   buffering makes sense: two buffers when the compositor keeps up, ages
   of 2 rather than 3, spares freed after 60 unused presents. It trusts
   `is_in_use()`, which #329 calls a weak signal, for the buffer before
   the front one; it was as bounded and pixel-for-pixel correct as the
   rotation, with no tearing seen by eye.

   Offered upstream as a draft PR (2026-12-23, branch `iosurface-pr`):
   #329's commits unchanged, one merge of master, then these, the third
   separate so it can be dropped. Open there: the alpha modes after
   [#356](https://github.com/rust-windowing/softbuffer/pull/356) (#329's
   Opaque and Premultiplied kept; Premultiplied with a transparent window
   untested). Scenery builds against the same code on the checkout's
   `iosurface-fixes` branch (#329 squashed onto master, then the same
   commits).

   With these, in the to-do app every frame matched a whole one pixel for
   pixel. Ages are 2 to 5 while scrolling fast, so with only the last
   frame's changes kept nearly every frame was drawn whole; keeping four
   brings a hovered row's median from 3.9 ms to 1.0 at 840×1120 (release,
   one thread), and a ticked one's from 3.9 to 1.2. Scrolling gained
   little (1.7 ms to 1.6), as a scroll damages its whole port: what
   moving pixels is for.

**Tests and measurement.** Moved frames are compared with whole ones
pixel for pixel over random scrolls and changes, as culling's test does,
and the refusal has a test. Callgrind counts the record's cost on the
`ui` harness; release timings of the to-do list scrolling at 1080p and
4K on `vello_cpu`, on Windows and on a Mac, show the saving.

**Order and size.** softbuffer master in `scenery_present` and #329's
fixes are done. Left: the record and its damage (400–600 lines with
tests); `vello_cpu`'s copy, with shifts kept for older buffers (200–350);
and the pixel test (150–250), measured. First, release timings of a
scroll frame at 1080p and 4K on `vello_cpu` say how much there is to
save.

#### Layers (planned 2026-12-23)

Browsers no longer copy a scrolled frame. Chrome rasterises a scroller's
content into tiles reaching past what shows, and a scroll moves the tiles
when the frame is put together; only tiles coming into view are drawn.
WebRender caches content tiles the same way. As the content is never
mixed into the frame until then, what moving pixels refuses works:
translucent backgrounds, what is drawn over it, transforms. The same
textures are what `will-change`, `transform` and `opacity` motion move or
fade without painting again, and what a second thread could present.

**What.** A layer is a node's content drawn into a texture of its own,
then composed into the frame with its offset, transform and opacity.
Content is drawn into tiles (256 px, Chrome's size) as far past the view
as a scroll reaches before more are drawn, kept while their content is
unchanged; damage inside the layer draws again the tiles it touches.
A node gets one when:

- it scrolls, on `wgpu`, and its content reaches past the view;
- it has `will-change: transform` or `opacity`, on either backend;
- later, as browsers find, when it is animated so; never by guessing on
  the CPU, where each layer costs a composite each frame.

**Composing.** On `wgpu` composing textures is almost free, so scrolling
there is a layer's offset and new tiles, not partial redraw; partial
redraw stays optional, for power, measured. On `vello_cpu` a layer costs a
pass over its area each frame (a blend if see-through) and its tiles'
memory, so scrolling there stays moving pixels where it may, and a layer
where it refuses. The frame's display list gains a layer item: a texture,
its place and its opacity, which each backend draws its own way.

A scroller's round corners are cut as its layer is composed: the content
is one picture by then, so they are cut once. Until it has a layer,
`overflow` with a `border-radius` is a clip, which cuts each thing drawn
in it alone, and stacked contents can show faintly along the curve.

**A movie's too.** The layer item is `scenery_render`'s, so that an object of
a scene can have one as a node can: see [what is
shared](render.md#partial-redraw-shared-planned-2026-12-27).

**Left room for.** A thread presenting layers' transforms, opacity and
scroll offsets from copies of their tracks (above); `position: fixed` and
`sticky` as layers kept still or held at an edge as their container
scrolls.

**Order and size.** After moving pixels, transitions (step 7) and
transforms ([7c](#motion-planned-2026-12-23)), which give it its motion:
the layer item in `scenery_render` and its drawing on `wgpu` and
`vello_cpu` (500–800 lines); tiles and their damage (400–700);
scrollers and `will-change` choosing them (200–400); each measured
against whole frames, pixel for pixel in tests.

#### Virtualized lists (designed and built 2026-12-24)

`each` with `.virtualized()` makes nodes only for the rows near what can be
seen:

```rust
div().overflow_y(Overflow::Auto).child(
    each(move || items.get(), |item| item.id, row).virtualized(),
)
```

The web has no such list, so what it does have is followed: scroll
anchoring (`overflow-anchor`), sizes remembered from when a row was last
laid out (`contain-intrinsic-size: auto`), the `scroll` event, and ARIA's
`aria-posinset` and `aria-setsize`. zgui's `VirtualList` is told one height
for all its rows; ours measures them.

**What is made.** The rows that can be seen and half a view more each way.
Nothing changes until a row next to the view is missing, so most frames of
a scroll make nothing. Also made, wherever the view is:

- the first and last rows;
- the row with keyboard focus and four on each side, and a row a pointer
  holds or whose text is selected.

An empty box stands in for each run of rows that isn't made, as tall as
they are. These boxes are ordinary children, so layout, the scroll range
and `:first-child` need to know nothing new. An item must be `Clone`, as
its row may be made more than once. What a row keeps for itself goes when it
scrolls away, so lasting state belongs in the item.

**Heights.** A row's height is how far it is from its top to the next
thing's, which takes in `gap` and margins. Those not yet measured are taken
to be the average of those that were. The average is worked out again only
when twice as many are measured as last time, so the total settles rather
than changing with every row. A height stays known when its row is taken
out, and follows its item when the list changes. Sums of heights are kept
in a Fenwick tree: finding the row at an offset takes a few steps however
many there are, and only a change of the items, or a new average, walks
them all.

**Nothing visible jumps.** After each layout, the first row in view both
now and in the last frame is where it was, to the pixel, as the scroll
offset is moved by as much as that row was. The rows after it can be a
pixel off if heights have fractions, as text's do. A glide or coast under way is moved along with
it; one going to either end still goes to the end. As in CSS, a list at its
very top isn't held, so rows added there show. If that row is gone, the
next that is left takes its place.

**When.** After layout and placing, in the same frame: rows missing from
the view are made and the passes run again, until none is. That is one more
round for most, two the first time. Nothing is drawn in between, so an empty
box is never seen, however fast the scroll. A list still unsettled after
eight rounds goes on in the next frame.

**The keyboard.** Tab goes from the focused row to the next though it was
scrolled out of view, as both are made. Tab into the list goes to its first
row, and Shift+Tab to its last, as if all were there. A run of more than
four rows with nothing to focus is passed over; this is a limit.

**Assistive technology** is told each made row's place and how many there
are. It reads on past the view because the rows around the view are made,
and bringing one into view makes more.

**Going to a row** that isn't made needs a call of its own, as there is no
`NodeId` to give `scroll_into_view`: `Ui::scroll_to_row(list, index)`.

**Scroll events.** `on_scroll` tells a node of its own offset and how far
it can go, once a frame, after it was placed and only if it changed. As on
the web it doesn't bubble. What a listener changes shows in the same frame.
The list itself doesn't use them: it asks after layout, which a listener
can't. They are for applications, as to load more near the end.

**Limits.** Down only, in a block or a flex column. Layout is in `f32`, so
past about 4 million pixels (100,000 rows of 40) places are exact to a
quarter pixel or worse. Each row starts its `@starting-style` when it is
made, so also when it is scrolled back to.

##### As built

`reactive/virtualized.rs` is the list, `heights.rs` its sums, and
`ui/rows.rs` what it asks of the tree and the rounds of a frame.
`Contents::fill` is what a region does after layout. The `messages` example
of `scenery_ui_winit` has 50,000 messages of wrapped text to scroll, star,
filter, add and delete, and go to the first or last of.

What was settled while building:

- **`Each` has type parameters now** (`Each<I, F, R>`, its three closures,
  as the standard library's `Map<I, F>`), as only a list of `Clone` items
  can be `virtualized`. What builds with `each` is unchanged.
- **The view is found from a row that is in it,** not from the list's top.
  When the average is worked out again, the boxes are still laid out by the
  old one; measured from the top, the view then seemed to be hundreds of
  rows from where it was.
- **The average is a whole number of pixels,** so rows of whole pixels stay
  at whole pixels.

By callgrind (`scripts/callgrind/ui_lists`, on the example's own rows, in a
window 640 px tall):

| Case | 1,000 rows | 50,000 rows |
| --- | --- | --- |
| First frame, items included | 13,568,454 | 112,378,477 |
| Idle frame | | 3,167 |
| Scroll by 1 px, no rows made | | 12,470 |
| Ten scrolls of 60 px, rows made in some | 3,556,422 | 2,916,497 |
| Scroll to where every row must be made | | 24,001,510 |
| Add a message above the view | 1,877,001 | 31,373,528 |

What grows with the number of rows is making, filtering and cloning the
example's items, and matching their keys. The two that scroll differ only
by which messages are there. Windows without such a list pay 28
instructions a frame: an idle one went from 1,162 to 1,190.

#### Motion (planned 2026-12-23)

Animation is meant to be one of the framework's strengths, so motion goes
beyond CSS transitions. Every part adds tracks to the [store the
foundation keeps](#the-foundation-agreed-2026-12-22), not a second path,
and takes the cheapest path for what it writes. Where the ideas come from:

- the web, for what can be declared;
- Framer Motion and Svelte, for how it is used, leaving and layout
  animations above all;
- SwiftUI and Core Animation, for springs and speed kept through
  interruptions;
- zgui, for the three paths and keyframes;
- Rune, for motion values.

The editor needs only step 7 (7a and 7b). The rest follows it, in this
order, as each needs the one before:

- [ ] 7c. **Transforms** (500–800): `transform`, `scale`, `rotate` and `transform-origin` as properties, which step 4 left out;
  hit testing and clipping through them. Their transitions only move what
  is drawn, as zgui's placement path does. Most motion that looks good is
  transforms.
- [ ] 7d. **The Rust motion API** (400–700), in the spirit of Framer
  Motion's `animate` and motion values and Svelte's `tweened` and `spring`
  stores:
  - animating a node's property from code, to a value, with a tween or a
    spring;
  - motion values bound to properties, keeping their speed through
    interruptions, with a gesture handing over its speed when let go;
  - waiting for one to finish.

  The same tracks as CSS.
- [ ] 7e. **Springs in CSS** (100–200). `linear()` can sample a spring,
  as the web does, but forgets its speed when interrupted; a spring easing
  keeps it. CSS has none, so this would be Scenery's own extension. Open:
  whether that breaks following CSS, or springs stay in the Rust API.
- [ ] 7f. **Keyframes** (500–800): `@keyframes` and `animation-*`, as zgui
  has them.
- [ ] [**Layers**](#layers-planned-2026-12-23) (1,100–1,900):
  `will-change`, and `transform` and `opacity` motion moving or fading a
  texture rather than painting again, on both backends. After 7c, which
  gives them what to move.
- [ ] 7g. **[Mounting and unmounting](#mounting-and-unmounting)**
  (600–900), as Svelte's transitions do: what `show` and `each` add and
  remove animates in and out. Fades need only 7b's groundwork, so it can
  come right after that; moving and scaling need 7c. The to-do list's
  deleted rows animate out.
- [ ] 7h. **Layout animations** (800–1,200), as Framer Motion's `layout`
  and `layoutId` do, by FLIP:
  - after layout, a marked node's old and new boxes are compared;
  - the difference becomes a transform track, so a move costs one layout
    and then frames that only move what is drawn;
  - children's scale and corner radii are corrected, as Framer Motion
    does, so text doesn't stretch.

  The to-do list's rows slide when filtered or reordered.
- [ ] 7i. **View transitions within a page** (800–1,200):
  - `startViewTransition` and `view-transition-name`;
  - the old view captured as layers, the new one live;
  - each named pair moved and resized by 7h's FLIP and cross-faded;
  - the `::view-transition-*` pseudo-elements, styled with 7f's keyframes.

  Needs layers, 7f and 7h, so it comes last.

Later: scroll-driven animations (`animation-timeline: scroll()`), and a
thread presenting layers' motion while the main thread is busy, which
layers leave room for.

Each part is measured, with budgets in the benchmarks:

- a colour transition among 1,000 nodes (step 7;
  [3,143](#transitions-as-built) instructions, a fade 2,136);
- a frame that only moves what is drawn (7c);
- a FLIP move of 100 rows (7h);
- a view transition's frame (7i).

#### Text input (planned 2026-12-23)

zgui-edit's model on parley's layouts: the text is a list of paragraphs,
each with a layout of its own, an edit says which it touched, and only
those are shaped again. Measured before building, with prototypes since
removed (`scripts/callgrind/text_input`, last in 33432c5); the field itself
is in `scripts/callgrind/ui`.

**What typing a letter costs**, in instructions, for the text, its layout
and where the caret is:

| | Short field (22 letters) | 100 paragraphs of 90 letters | 1,000 |
| --- | --- | --- | --- |
| Paragraphs in a list | 85,949 | 296,294 | 309,924 |
| The same, the first kept inline | 85,929 | 296,199 | 309,815 |
| One string, parley's `PlainEditor` | 86,777 | 28,190,240 | not run |
| One string, `FontSystem::layout` (no caret or undo) | 96,444 | 31,457,533 | not run |

- **A short field costs what one string does,** 1% less, undo included.
  Nearly all of it is parley's layout: the model's own share is 375.
- **Keeping the first paragraph inline isn't worth it.** It saves about 20
  instructions a letter and one allocation of 304 bytes a field, and every
  use of the list would have two cases.
- **A long field costs what its paragraph does.** One of 90 letters takes
  3.4 times one of 22 however many are beside it; finding the paragraph
  adds about 15 for each one in the field. A single very long paragraph is
  still shaped whole.
- **Size:** the prototype's editor is 64 bytes (`PlainEditor` is 472), and a
  paragraph 304, 280 of them parley's `Layout`. Laid out, 22 letters hold
  2.4 kB in 7 allocations, as `PlainEditor`'s do. A letter typed makes 12
  allocations, all parley's, the same as there.

**Where the paragraphs go in the tree** decides the rest. The same letter
with a `Ui`'s frame, the text not drawn:

| | Short field | 100 paragraphs | 1,000 |
| --- | --- | --- | --- |
| One `Text` node, as now | 110,337 | 63,524,665 | not run |
| A `Text` node for each, zgui's way | 110,337 | 808,150 | 2,120,456 |
| One node keeping its paragraphs | 99,165 | 311,237 | 333,162 |

With a node for each, layout visits every paragraph beside the one typed
in, about 1,450 instructions each. (`Text` nodes also shaped text that wraps
twice then; now that they don't, 100 take 470,966 and 1,000 take 1,775,608,
which doesn't change the choice.) So a field is **one leaf node
that keeps its own paragraphs**, in a box that scrolls.

**How it fits:**

- **`scenery_text` gets a `Paragraph`:** parley's `Layout`, kept, where
  `PreparedText` keeps only glyphs. `PreparedText` has no lines, directions
  or carets inside ligatures, and has to be shaped again for each width;
  breaking a kept layout to another width takes 10,382 instructions for 90
  letters, not 296,000. It answers in our types: its size at a width,
  the offset at a point, the caret of an offset, a range's rectangles, the
  next offset along or up and down a line, and its glyphs.
  `FontSystem::layout` is built on the same code. `Text` nodes keep one too;
  scene text keeps `PreparedText` and `LayoutCache`.
- **Hit testing and carets are parley's `Cursor` and `Selection`,** which
  work on any `Layout`, clusters and affinity included, with no
  `PlainEditor`. zgui-edit's `hit` (about 600 lines) isn't ported; its
  tests for text of mixed direction are, against ours.
- **The model is a private module of `scenery_ui`** (`src/edit/`), behind
  `text-input`. Nothing else uses it, and a crate would need a public API.
  It is tested without a window or a tree.
- **The text is drawn while the window is painted,** not recorded, as
  scrollbars are: only paragraphs in the areas asked for, straight from
  their layouts. A recording would hold every paragraph, and be made again
  for each letter. Glyphs ask for the atlas as `Text` nodes' do; it keys
  them by font, size and glyph, so paragraphs share them.
- **The caret and selection are drawn there too.** A blink then records
  nothing and damages the caret's rectangle alone; a selection dragged
  damages the lines it changed on; a letter, its paragraph, and what is
  below only if its height changed.

**Changed from zgui-edit:** deleting and moving there join the whole text
into one string first, so they cost its length. Here they look only at the
paragraph the caret is in. Typing inserts into the paragraph's string
rather than building it again. Graphemes come from
`unicode-segmentation`, which `scenery_text` has, not a table of ranges.

**In order,** each part finished, tested and measured before the next:

1. **The model** (done 2026-12-23; [as built](#the-model-as-built)):
   `Paragraph` in
   `scenery_text`; then text, selection, movement by grapheme, word and
   line, deletion, undo and composition. Left and right follow parley's
   clusters, so they go the way the arrow points in text of mixed
   direction. A paste's line endings become `\n`.
2. **The field** (done 2026-12-24; [as built](#the-field-as-built)): `text_input()`, a focusable box that
   scrolls around the leaf, on one line or, with `.multiline()`, several.
   - *Keys* by platform: Ctrl, or Cmd and Option on macOS, and where a
     word's step stops (its end on macOS, the next word's start on
     Windows). What the field uses goes no further, so an application's
     Space or arrows don't act while someone types.
   - *Pointer:* click, drag, double-click a word and triple-click a line,
     with shift to extend, and an I-beam.
   - *The caret* moves into view through the box's own scrolling, and a
     drag past an edge scrolls on the frame clock.
   - *The blink:* zgui's, 500 ms on and off, 20 phases, then on.
     `Ui::next_frame` returns when it next changes, which the host already
     sleeps until; once settled nothing is asked for.
   - *Programs* read and set the text, and are told when it changes or
     Enter is pressed on one line.
3. **The platform** (done 2026-12-24, in `scenery_ui_winit`): winit's preedit and
   commit as `TextEvent`s, input methods allowed only while a field has
   focus, and their window placed by `Ui::caret`; the clipboard through
   `arboard`, asked for by the `Ui` and answered by the host on a later
   turn; the text field's role, value and selection. AccessKit wants a run
   for each line, which we write: parley's helper is built on AccessKit
   0.24 and we use 0.25.
4. **Selecting plain text** (done 2026-12-24): `user-select: text | none`, over
   the `Paragraph` each `Text` node keeps.

`text-input` is on by default, and off in the player.

**Budgets,** to become cases of `scripts/callgrind/ui`: a letter in a short
field under 110,000 instructions, today's text change; the same paragraph
among 1,000 within 10% of it alone; a blink and a dragged selection
measured first in part 2; the idle frame unchanged.

**Left out:** passwords, spell checking and styled text. Selecting across
`Text` nodes was too, until 2026-12-27.

##### The model, as built

`scenery_ui/src/edit/` (2026-12-23), an `Editor` that takes commands and
answers where things are. It follows the plan above; what that left open:

- **A command is refused while an input method composes,** and says so.
  A pointer may still move the caret: what is entered goes where it was
  composed all the same.
- **An empty composition ends it,** and what was selected before it is
  back. X11 and Wayland clear a composition before entering its text, and
  also when it comes to nothing, without saying which. What is entered next
  replaces the selection, so both come out right, and a field can't be
  left refusing keys.
- **Left and right go the way they point** within a paragraph. Past its end
  they come into the next one from that same side, whichever way it reads.
- **Words** come from Unicode's rules, so "don't" and accents stay whole,
  with neighbouring marks as one run. On Windows a step stops at the start
  of the next word or run of marks; elsewhere at a word's end, passing
  marks. A line break is a stop of its own.
- **Deleting to a line's end** when already there deletes a letter, so the
  key always does something.
- **Undo** keeps 1,000 steps. Typing goes on as one until a line break, a
  move, a paste or a composition.
- **Every line break Unicode has** becomes `\n`, or a space in one line.

Its cost, in instructions, laying out and finding the caret included. The
field is wrapped to 400 px, its paragraphs of 90 letters on two lines:

| | Short field | 100 paragraphs | 1,000 |
| --- | --- | --- | --- |
| A letter typed | 91,482 | 302,560 | 327,919 |
| of it, the model alone | 1,357 | | 5,944 |
| Enter | | | 344,410 |
| Left, a word, up, or 30 lines down | | | 28,335–30,135 |
| Nothing changed | | | 19,150 |

Nearly all of a letter is shaping its paragraph. What grows with the number
of paragraphs is adding up their heights, so each keeps its size beside its
text: reading it from the layouts took about 45 instructions more for each.

##### The field, as built

`text_input()` (2026-12-24): `src/field.rs`, `src/ui/typing.rs`,
`src/ui/select.rs` and `src/ui/access/typed.rs`.

- **It is one node,** where the plan had a leaf in a box that scrolls. The
  node keeps its editor and is also the box: it scrolls its text inside
  itself with the scrolling every container has. An application styles,
  focuses and asks one node, and nothing has to keep two in step.
- **What it does with an event comes after its own handlers** and before
  those of what it is in. A handler on the field can
  `prevent_default` to keep a key for itself; a key the field used, down or
  up, goes no further. While an input method composes, keys are its own and
  are passed on unused.
- **`on_change` tells of what a person did,** and `Ui::set_value` isn't
  told, so a signal can both be set by a field and set it. Setting the text
  it already has does nothing, and so keeps the undo.
- **What is damaged:** a letter, its paragraph; a caret moved, both places
  it was; a selection extended, the lines between; all of the box if the
  text's height changed. A test makes 6,000 random edits, in one line, in
  several and at a scale of 1.5, and compares drawing only the damage with
  drawing everything.
- **Letters may reach out of their line,** as accents do and other fonts'
  letters. A field allows a quarter of the font size above and below, both
  in what it damages and in which paragraphs it paints.
- **Long words break** in a field of several lines, as in a browser, so it
  never scrolls sideways (`LayoutStyle::break_words`).
- **It shows focus however it got it:** `:focus-visible` applies after a
  click too, as in browsers.
- **The clipboard is asked for, not read:** `Ui::take_clipboard_request`
  gives the host what to write or that someone pasted, and the answer
  arrives as a `TextEvent::Paste`. `scenery_ui_winit` does so with
  `arboard`, behind `clipboard`.
- **Input methods are allowed only while something has a caret,** and
  switched off and on again between two fields, so that what was composed
  in one doesn't go on in the other. Their window goes by `Ui::caret`.
- **Selecting plain text** (`user-select: text | none`) goes by letters,
  words or the paragraph, and across `Text` nodes, as on the web
  (2026-12-27, `src/ui/select.rs`):
  - It goes from one place to another in the order of the tree, and takes in
    all the text between that can be selected. Text in something to click
    can't, so a button needs no style for it. There is one selection, and it
    stays in the page, popover or dialog it started in.
  - A press beside text starts from the nearest, unless it is for something
    else: what is clickable, `user-select: none`, a custom node, or a node
    whose handler captures the pointer or prevents the default. Nearest is in
    what is under the pointer, or else in what that is in, and a line at the
    same height before any above or below. A finger only starts on text.
  - A click alone highlights and draws nothing. A drag draws again only the
    nodes in which another part is selected.
  - Each node's text is copied on a line of its own.
  - A drag past the edge of what scrolls scrolls it. Nodes put between the
    ends are taken in, so rows of a virtual list are highlighted as they come
    back; the rows at both ends are kept. Rows that aren't made aren't copied,
    as on the web.
  - It is dropped if the text at either end changes or goes.
  - **There is no setting for a whole application** besides `user-select`,
    which is inherited. One made of controls puts `none` on its root and
    `text` on what is to be read; a second setting could only disagree.
  - **Cost** (callgrind, against `44b4881`): on a page of 1,000 texts with 31
    of them selected, a move of the drag and its frame take 185,058
    instructions within one text and 214,779 on to the next, where selecting
    in one text took 138,969. With nothing being selected, every case of
    `scripts/callgrind/ui` is within 0.4%.
- **Assistive technology** reads a field by lines: AccessKit's text runs,
  with each letter's length and place and where words start, and the
  selection. It can select, replace what is selected and set the text, which
  is an edit like any other. All the runs are made again after each change,
  but only while something listens. A line of both directions says no places,
  which AccessKit has one direction a run for.

**Two of parley's answers are replaced** (`Paragraph::caret` and
`highlight`). At the start of a wrapped line, where either it or the line
above reads right to left, parley puts the caret at the end of the line
above, and then highlights nothing up to it. Ours goes by the letter the
caret belongs to. Tested on every letter of 300 random texts of both
directions; worth offering upstream.

**Fonts** are handled as browsers and native toolkits do:

- `font-family` is a list, `Inter, system-ui, monospace`, and each letter is
  drawn with the first family that has it. `system-ui` and `sans-serif` are
  tried after every list, then the font the system has for that script, or
  for emoji. A stylesheet that names none gets `system-ui`.
- An application bundles a font by its file, `Window::font` (or
  `FontSystem::register_font`), as `@font-face` does, and names it in
  `font-family`.
- The system's fonts are `scenery_ui_winit`'s `system-fonts` feature, on by
  default. Finding one took 3–4 ms the first time on Windows. On Linux
  they are found by fontconfig, linked as GTK and Qt do, so building needs
  its development files. Without the feature, the first font registered
  stands for `system-ui`.
- No font is built in. Windows also have the fonts registered for the whole
  application (`scenery_text::fonts::register`), which its scenes start
  from. Movies are to look the same everywhere, so those use the system's
  only once `fonts::use_system_fonts` is called. The player turns on
  `scenery_text`'s `fira-sans` feature, which makes Fira Sans Regular
  (440 KB) one of the application's fonts, for its controls and movies;
  the other styles are held only if registered.
- The list is the process's because scenes measure text while they are
  built, before there is a window or anything else to ask for fonts.
- Tests that measure or draw letters register Fira Sans; the rest need no
  font.

**What it costs,** in instructions, painting what changed included:

| Case | Cost | Budget |
| --- | --- | --- |
| A letter in a short field | 102,827 | 110,000 |
| A letter in a paragraph of 90 | 329,548 | 340,000 |
| The same, with 999 more below | 351,324 | 10% over alone (it is 6.6%) |
| A blink, short field | 7,089 | 7,500 |
| A blink, 1,000 paragraphs | 25,723 | 27,000 |
| A selection dragged on, one paragraph | 24,076 | 25,500 |
| The same, among 1,000 | 36,588 | 38,500 |
| A short field's text set | 95,703 | 100,000 |

A blink beside another paragraph paints that too, as its letters may reach
into the caret's line; that is most of the difference between the two.

What doesn't type pays little, against the commit before: an idle frame 65
instructions more (1,611 → 1,676), one node's change 0.5–1%, building and
list changes 0.1–0.3%, painting 0.4–0.8%, and a variable read by many nodes
1.4%.

In a release build for the CPU, `text-input` adds 216 kB, used or
not, a field 6 kB more, `clipboard` 8 kB and `system-fonts` 77 kB.

**Not tested by hand yet:** input methods, screen readers, and the clipboard
on macOS and Linux.

### Measurement

By instruction count with callgrind on the headless harness (no window, no
GPU), against budgets set when step 2 lands:

- an idle frame does no work;
- a hover change restyles and repaints one node;
- a playing frame of the player re-records only the playhead's widget and
  the timecode text;
- building the editor's tree, and one full frame of it;
- hit testing at the editor's node count.

The CPU backend's presented area per frame is checked too, since partial
redraw is where it saves most.

Budgets from step 2 (2026-12-19), `scripts/callgrind/ui`: an editor-sized
tree of 503 nodes (a movie above 100 flex rows, each a label, a swatch, a
value and a spacer) at 1280 × 800. The second column is after styles
were interned, and the third (the budgets) after the harness boxed its
`Ui`, so that moving it in and out of each case copies a pointer, not
about 340 instructions of `Ui` (all three the same day).

| Case | Step 2 | Interned | Budget |
| --- | --- | --- | --- |
| Idle frame | 1,235 | 1,214 | 876 |
| Playing movie (its box damaged, nothing else) | 1,725 | 1,690 | 1,352 |
| A swatch's colour (paint only) | 15,083 | 17,489 | 17,225 |
| A value's text, same width | 91,705 | 91,225 | 90,888 |
| A new window size (everything laid out and placed) | 3,273,430 | 2,398,795 | 2,398,492 |
| Assembling the window from recordings | 722,867 | 727,631 | 727,595 |
| Building the tree and its first frame | 31,808,900 | 30,580,963 | 30,534,624 |

An idle frame's 876 are about 450 of checks (damage swapped and
clipped, the font revision, each root's dirty bits, removals) and about
420 of `frame` moving its reused `Work` out of the `Ui` and back, which
lets the passes borrow both. Both are fixed costs, a fraction of a
microsecond; what keeps an idle player cheap is not waking at all
(step 7).

Step 3 (2026-12-20) changed the same cases, and added its own. These are
the budgets now:

| Case | Step 2 | Step 3 |
| --- | --- | --- |
| Idle frame | 876 | 1,054 |
| Playing movie | 1,352 | 1,628 |
| A swatch's colour | 17,225 | 16,871 |
| A value's text | 90,888 | 90,644 |
| A new window size | 2,398,492 | 2,472,402 |
| Assembling the window | 727,595 | 729,116 |
| Building the tree and its first frame | 30,534,624 | 30,802,347 |
| Hit testing a value label, 503 nodes | | 7,090 |
| Hit testing the first of 10,000 siblings | | 580,900 |
| The pointer moving inside a node, and a frame | | 9,514 |
| The pointer moving to the node beside it, and a frame | | 11,749 |

Hit bounds are most of the 3% on a resize, where every node moves. Hit
testing is 58 instructions for each sibling looked at, so even 10,000 in
one parent take a fraction of a millisecond; the spatial index isn't
needed yet.

Step 4's first part, the style pass (2026-12-20), in the same cases:

| Case | Step 3 | Style pass |
| --- | --- | --- |
| Idle frame | 1,054 | 1,124 |
| Playing movie | 1,628 | 1,776 |
| A swatch's colour | 16,871 | 21,314 |
| A value's text | 90,644 | 93,206 |
| A new window size | 2,472,402 | 2,476,007 |
| Assembling the window | 729,116 (with dropping the `Ui`) | 184,420 |
| Building the tree and its first frame | 30,802,347 | 31,568,313 |
| The pointer moving inside a node, and a frame | 9,514 | 9,586 |
| The pointer moving to the node beside it, and a frame | 11,749 | 11,870 |

Assembling didn't change: until now its case also counted dropping the
whole `Ui`. A swatch's colour now goes through a declaration. Storing
layout apart from paint then took it to 19,974 and building to
31,438,141, with the rest within about 1%. That is less than hoped: most
of a small change is walking past the 100 rows beside it, not making its
style.

The rest of step 4 (2026-12-21): `position` to `z-index`, painting, the
inherited `Presence` and `text-overflow`. These are the budgets now:

| Case | Before | Step 4 |
| --- | --- | --- |
| Idle frame | 1,146 | 1,132 |
| Playing movie | 1,782 | 1,796 |
| A swatch's colour | 19,177 | 20,535 |
| A value's text | 93,397 | 93,503 |
| A new window size | 2,473,596 | 2,493,154 |
| Assembling the window | 184,420 | 206,019 |
| Building the tree and its first frame | 31,563,656 | 32,220,436 |
| The same, styled by classes | 31,585,326 | 32,192,304 |
| Hit testing a value label | 7,090 | 6,840 |
| Hit testing the first of 10,000 siblings | 580,900 | 550,936 |
| The pointer moving inside a node, and a frame | 9,606 | 9,340 |
| The pointer moving to the node beside it, and a frame | 12,326 | 11,686 |
| The pointer moving onto a row that restyles | 35,733 | 37,453 |

Assembling is 12% more, about 43 instructions a node: whether each is
faded, has an outline, or is painted out of its siblings' order.

Step 5, resolving only what changed (2026-12-21). Alone it saved less than
hoped: a swatch's colour, with three properties to resolve, cost 4% more
for finding which changed, and a node styled as a button (a new case) 10%
less. Most of both was the style pass visiting the 100 rows beside the one
that changed, so it now passes over those with nothing to do by their
flags. Together (the other cases are within 1.3%):

| Case | Step 4 | Now |
| --- | --- | --- |
| Idle frame | 1,132 | 1,145 |
| Playing movie | 1,796 | 1,743 |
| A swatch's colour | 20,535 | 12,674 |
| The colour of a node styled as a button | 24,696 | 13,531 |
| A value's text | 93,503 | 86,021 |
| The pointer moving onto a row that restyles | 37,453 | 29,835 |

The pass still reads the flags of every sibling of what changed, so a
change in a very long list costs more the longer it is. A list of the nodes
that changed would avoid that, if such lists aren't virtual by then.

Noting what each node uses (2026-12-21) took a variable changing at the
root, with one of the 503 nodes using it, from 884,094 to 174,943. What is
left is visiting the nodes to hand it on. An idle frame is 1,182, the
playing movie 1,802, and the rest within about 1%. It also fixed
`inherit` on a box property, which didn't follow the parent's changes.

Interning makes a resize 27% cheaper: the roots' styles, and every style
with no percentage, carry cephal's `StylePlan`, so their lengths resolve
once rather than on each question. A colour the tree hasn't used before
costs a new entry (its cephal style and plan, built once); assembly
looks each node's style up in the store.

Text shaping is most of the text change and of building. Assembly copies
every recording into the frame (about 370 instructions a node here,
mostly glyph runs); a GPU frame pays it while the UI redraws whole
frames.

### Step 2 as built

- **Layout** (`layout.rs`): cephal's `LayoutTree`, `CacheAccess` and
  `Incremental` over the arena, keys passed as cephal's IDs unchanged.
  Views are containers; text, custom and movie nodes are leaves (text
  and empty boxes as `LeafIgnoringHeight`). A changed style marks [what it
  reaches](#what-a-change-of-style-lays-out), a changed size or content the
  node, children changed the parent, as cephal's own tree does; the scheduler takes it from
  there. Each window's two roots fill its viewport.
- **Styles:** computed `BoxStyle` (every node) and `TextStyle` (text
  nodes, the per-node text slot), set directly for now; step 4 computes
  them, so the passes don't change. Each distinct `BoxStyle` is
  interned once (`style_store.rs`), with its cephal style, what cephal
  derives from it, its container kind and its `StylePlan`, reference
  counted and freed by the last node to let go; a node holds a 4-byte
  ID. cephal's `LayoutTree::style` returns a stored `cephal::Style`, so
  some store is needed; interning makes it one per distinct style, as
  zgui's layout store and cephal's own `StyleTable` do. A window's root
  holds a second entry, its style with the window's size. A style change
  relays out only if the cephal styles differ. About 300 bytes a node
  across the columns, down from 900.
- **Text:** measured on one line (max-content), wrapped to a width only
  when it doesn't fit, and at its narrowest (min-content) once per
  change. Lines line up with each other in the block; the block lines up
  in its box when painted.
- **Compose:** a node's place is its parent's plus its layout location;
  edges snap to device pixels one by one, so touching boxes keep
  touching. Only moved nodes and their subtrees are placed again.
- **Paint:** each node records its background, border and content in its
  own space and keeps the recording until its paint or size changes;
  nodes that draw nothing allocate nothing. Assembly replays recordings
  through `scenery_render::Transformed`, clipping `overflow: hidden`
  boxes to their padding box.
- **Damage** lives in the UI, which knows what changed: the old and new
  areas of what moved, was re-recorded or was removed, kept as a few
  merged rectangles per window. The CPU presenter starts using it in
  step 3, the first step where anything but the movie changes between
  frames.
- **Movie:** a leaf box the host paints into during assembly
  (`Ui::paint`'s callback), clipped to its box: a movie draws with no
  bounds of its own (anything past its canvas, or a camera pan), and the
  box is its boundary, as a browser clips a `<video>`.
- **Player:** its window is a `Ui`: a column of the movie over the space
  the current controls take.

### Step 3 as built

- **One way in:** `Ui::input(window, &Input)` takes pointer, key, text,
  drag and window-focus events, and returns an `Outcome` (the target, and
  whether the default was prevented). `Ui::needs_frame` says whether to
  draw.
- **Hit bounds** (`ui/hit.rs`): a subtree that moved gets its bounds from
  the bottom up. Its ancestors grow in place. One that may shrink, as
  what moved held up its edge, looks at its children once, after all
  that moved have said so: 10,000 siblings moving cost one look, not
  10,000. A random test checks them against bounds worked out from
  scratch.
- **Dispatch** (`ui/input.rs`): capture, target, bubble. At the target,
  capture handlers run first, then the widget's own method, then the
  rest. `Enter`, `Leave` and focus events go to their node alone.
- **A popover's events go up the tree to the content root,** as any
  node's do, so an open one doesn't cut off the root's shortcuts.
- **Hover** is checked again inside `frame`, after compose, when any node
  moved. What its handlers change is done in the same frame, once: a
  hover that moves what it hovers settles, and never asks for a frame.
- **State bits mark nothing dirty:** step 4 marks a node when its style
  depends on the state, and step 6 marks focus for accessibility.
- **Capture** works while a button is down. Losing the pointer (to another
  node, the window losing focus, being hidden or disabled) sends
  `Cancel`. Leaving the window with a button down keeps the press until
  its release, which still arrives. The wheel goes to what is under the pointer regardless, as
  the W3C's. A touch is captured by what it started on, and clicks only
  if it ends there.
- **Focus** (`ui/focus.rs`) is kept per window, and goes with a subtree moved to another.
  Tab goes from what was last focused or pressed, and stays in the nearest
  `focus_scope`, or in an open dialog.
- **Enter and Space** click a focused node that has a click handler,
  Enter when pressed and Space when released. A handler that prevents the
  press prevents the click, so the root can take Space for playing even
  with a button focused (`on_key_capture`). One that captures keys gets
  them before a text field does, so it must leave a focused field's alone;
  `on_key` hears only what the field didn't use.
- **Disabled** subtrees get no events but are still hit, and hovered, so
  a tooltip can say why.
- **Leaving the tree:** hover, presses, capture and focus are let go of
  as a node is removed, so nothing names one that went.
- **Player:** winit's events go to its `Ui`, which handles none yet; the
  controls still work by hand. The CPU presenter shows only what changed:
  the UI's damage, and the controls' bar when the playback state changed.
  It shows everything after a resize, a new background, or a redraw the
  system asked for.

### Step 4 as built

Built 2026-12-20: the property table, `Style` and its builder methods,
states, inheritance and variables, and layout stored apart from paint.
Then stylesheets: `include_css!` and `css!`, classes,
[selectors](#selectors) and `@media` ([below](#stylesheets-as-built)).
Then `position`, insets, `auto` margins and `z-index`
([below](#positioning-as-built)), and `opacity`, `box-shadow` and
`outline` ([below](#painting-as-built)).
Then `visibility` and `cursor` ([below](#showing-and-the-pointer)).
Then `text-overflow` ([below](#text-that-doesnt-fit)) and
[hot reload](#hot-reload).

- **One table** (`style/property.rs`): a line for each property gives its
  method, its value type, where its computed value goes and whether it
  inherits. `Styled` has the methods, for the builders and for `Style`;
  `Tailwind` has Tailwind's names over them.
- **A style is a list of declarations,** each with the states it needs,
  those needing more later. So `.hover(..)` beats the base in whatever
  order they were written, as `:hover` does in CSS.
- **Storage** (`style_store.rs`): a style's entry holds an entry for what
  layout reads of it, which styles that differ only in paint share. Layout
  sees that nothing changed for it by comparing two IDs.
- **The style pass** (`ui/restyle.rs`) is the walk that gathers dirty
  nodes: it resolves those marked, parents first, and walks on into a
  subtree only while what it passes on changes. A node that overrides
  nothing inherited shares its parent's by pointer.
- **States restyle only what uses them.** A node whose style names no
  `:hover` isn't marked when hovered, and needs no frame.
- **Disabled inherits,** so disabling a panel styles all in it as
  disabled. `.disabled(|s| ..)` styles that state, as `:disabled`, and
  `.set_disabled(bool)` sets it, as HTML's `disabled` attribute: CSS and
  HTML can share the name, one Rust builder can't. Floem names them the
  same way.
- **Borders** are the text's colour unless set, as in CSS.
- **A variable** holds a colour, a length, a number or what another
  variable does. One that isn't set, or holds the wrong type, leaves the
  property unset.

`cargo run -p scenery_ui --example transport` draws the editor's bar from
a stylesheet, in both themes. It was first written with Rust styles; the
two images are the same to the byte.

#### Stylesheets as built

```rust
mod css {
    scenery_ui::include_css!("controls.css");
}

div().class(css::button).class(on.then_some(css::selected))
```

- **Three crates,** so that a macro and the UI share one table of
  properties: `scenery_ui_style` (properties, values, resolving, and
  behind its `parse` feature, reading CSS), `scenery_ui_macros` (the
  macros; the only user of `parse`) and `scenery_ui`. Programs name only
  the last, and hold no parser.
- **A row of the table is enough** for a property to be read from CSS:
  its method's name gives its CSS name, and its type reads its value.
  Only shorthands (`padding`, `border`, `flex`) are written by hand.
- **The macros write statics,** with rules already filed by class and the
  classes each is asked for around, so nothing is set up when a program
  starts. `cssparser` finds tokens, blocks and declarations; the rest of
  the reading is ours.
- **Constants are named as in CSS,** in its case, with `_` for `-`, so
  Rust reads like the stylesheet. `STYLESHEET` stays upper case, which
  sets it apart from the classes. Import the module, not its classes: a
  lower-case constant in scope makes `let row = ..` a pattern that
  matches it.
- **Every mistake is an error at compile time,** all at once, each with
  its file, line and column. Two classes that would be one constant
  (`.a-b` and `.a_b`) are one too. Rust's unused warnings don't reach
  what a macro from another crate writes, so a class nothing uses isn't
  reported.
- **`.class(..)` takes anything that iterates over classes:** one, an
  array, or an `Option`. `Ui::set_class` gives or takes one away later.
- **A class belongs to its sheet,** as in CSS modules: two files' `.row`
  are different. Sheets have no order of their own, so between two, the
  one whose class the node was given later wins.
- **Rules that name no class (`:root`, `h1`) apply once the sheet is
  added** with `Ui::add_stylesheet`; classes need no adding. A theme is a class on the
  root that sets the variables again.
- **Restyling** (`ui/cascade.rs`): a class or state that changes marks the
  node if its own rules ask about it, and those in it only if some rule
  asks for that class around them. `:first-child` and `:last-child` mark
  the children that were or became so, and a new width the nodes with an
  `@media` whose answer changed.
- **In an editor,** rust-analyzer (0.3.3154) can't tell a macro which file
  it is in, so there `include_css!` looks through the package for the
  Rust file naming the stylesheet. It can't choose between two folders
  whose Rust files name the same path, and says so; the compiler always
  knows. On Windows it also keeps the macros' DLL open, so after a change
  to `scenery_ui_style` or `scenery_ui_macros` Cargo can't write the new
  one while they share a target folder; `rust-analyzer.cargo.targetDir`
  set to `true` gives the editor its own.
- **Left out so far,** each an error: rules inside rules, `!important`,
  and percentages outside sizes, margins and insets.

Instructions, on the benchmarks' 503 nodes (2026-12-20):

| Case | Styled in Rust | By classes |
| --- | --- | --- |
| Build and first frame | 31,563,656 | 31,585,326 |
| The pointer onto a row whose rule colours a swatch in it, and the frame | | 35,733 |

The rest moved little from before stylesheets: an idle frame is 1,146 (it
was 1,134), a colour 19,177 (19,974), the pointer to a sibling 12,326
(11,876).

**Each rule's declarations are a static of their own** in what the macros
write. At first they were one nested literal, which Rust refuses for
values with a destructor, so a sheet with `font-family` (and later
`box-shadow`) read well but didn't compile. A test now compiles a value of
every type.

#### Positioning as built

`position` (`static`, `relative`, `absolute`, `fixed`), `top`, `right`,
`bottom`, `left`, `inset` and its logical forms, `auto` and percentage
margins, and `z-index` (2026-12-21). cephal places out-of-flow boxes as CSS
does, against the nearest positioned ancestor or the window. Boxes stay
children of where they were declared, so places, events and styles needed
no change.

Where it differs from CSS, on purpose:

- **A clip cuts off everything in it.** In CSS, `overflow: hidden` on a box
  that isn't positioned lets `absolute` boxes placed against something
  further out escape, and `fixed` ones nearly always. Here what escapes
  clips is [the top layer](#the-top-layer), as in GPUI, Floem and Masonry,
  which clip by the tree too. Escaping would need a second set of hit
  bounds on every node.
- **`z-index` orders siblings only,** as if every node made a stacking
  context: a `z-index` can't lift a node over its parent's siblings.
  Positioned siblings are painted over those in the flow, as in CSS.
- **`position: sticky`** waits for scrolling containers, and is an error in
  a stylesheet until then.

A test compares laying out only what changed against laying out afresh,
over random changes. It found a bug from step 2: a node both restyled and
changed in content wasn't laid out again if its style came out the same.

#### Layers, `:is()` and `:not()` as built

2026-12-26, for step 10a.

- **They are worked out while compiling.** A selector with `:is()` or
  `:not()` becomes the plain ones that together match what it does:
  `.a:is(.b, .c)` is `.a.b` and `.a.c`, and `.a:not(.b.c)` is `.a` without
  `.b` and `.a` without `.c`. A plain one names the classes and states a
  node must have, and those it mustn't. They share one static of
  declarations, as do selectors with commas between them, which each had a
  copy before.
- **Restyling needs nothing new:** what a selector must not find is filed
  as what it must, so a change to either marks the same nodes.
- **A layer is a number,** its place in its sheet, held by each rule. A
  matched rule's place in the cascade is still one integer to sort by.
- **As specific as CSS says:** `:is()` and `:not()` count as the most
  specific they list. A class named twice counts twice, and a
  pseudo-element counts below classes, neither of which was so before.

Where they differ from CSS:

- `:is()` and `:not()` take what is asked of one node, not `.a .b`
  (`:not(.a .b)`), and can't follow a pseudo-element.
- Whichever of `:is()` matches, a part of a selector must name a class, as
  rules are found by a node's classes: `:is(.a, .b)` does, `:is(.a, :hover)`
  doesn't.
- A mistake in `:is()` is an error, where CSS leaves out what it can't
  read. So is a selector no node can match, and one that comes to more than
  64 plain ones.
- A `@layer` in an `@media` has its place in the order whether or not the
  window is in it. CSS counts it only while it is.
- `revert-layer` isn't there, nor `!important`, which turns the order of
  layers round.

Instructions against the commit before, over all 38 cases of the `ui`
harness: from -0.12% to +0.17%, and +0.45% for the pointer onto a row whose
rule colours a swatch in it (31,905 to 32,047).

#### Parts and `:state()` as built

2026-12-26, for step 10a. For who writes a component:

```rust
let root = NodeRef::new();
div()
    .node_ref(root)
    .parts(&["area"])
    .child(div().part_of(root, "area"))
    .child(div().part_of(root, Part::SliderThumb(1)))
```

- **A part knows its root and its name;** the root holds a list of its
  parts. `Ui::set_part` does the same without signals. Both are behind one
  pointer in what a node is styled with, so other nodes pay eight bytes, and
  only those with a style.
- **Rules for parts are filed apart,** under the root's last class. Only a
  part looks at them, after those of its own classes, and matches the
  selector up to the `::` from its root. They go over the part's own rules
  where neither is more specific, as those from outside a shadow tree do.
- **What restyles a part:** its own states, if a rule for parts asks about
  any; a class or `:state()` of its root; a state of its root, if a rule for
  that very part asks about it; and what its root is in, as for the root.
- **A part's name is typed** (`Part`), where CSS has one. A number of 0 in a
  rule is for all.
- **`:state(name)`** is numbered as if it were a class of its sheet, so
  matching, `:not()`, and restyling what is inside needed nothing more. The
  node holds the names it is in: `.state("active", ..)`, or
  `Ui::set_state`.
- **The warning** is on standard error in development builds, once for each
  class and name, for any node given a class with a `::part()` rule, so also
  one that is no component.

Where they differ from CSS:

- There is no shadow tree: any node can have parts, and one with a class of
  the component's own can be styled by it too.
- A part has one name and `::part()` takes one, where the web's can have
  several. Nothing needs more yet; taking them later breaks nothing.
- `:first-child`, `:last-child` and `:root` after a part are errors. CSS has
  them match nothing, so an error only says so sooner.
- There is no `exportparts`: a part of a component in another is reached
  only from its own.

Instructions against the commit before, over the `ui` harness, which has no
components: from -0.5% to +0.2%, and +0.9% for the pointer onto a row whose
rule colours a swatch in it (32,047 to 32,348).

#### Toggle, checkbox, switch, radio, separator and icon as built

2026-12-27, for step 10a.

```rust
Toggle::new(bind(looping)).aria_label("Loop").child(LOOP)
label().child(Checkbox::new(bind(snap))).child("Snap to the beat")
Switch::new(move || muted.get()).on_change(move |_, on| muted.set(on))
```

| | Role | Is on by | In a stylesheet | Keys |
| --- | --- | --- | --- | --- |
| `Toggle` | button | `aria_pressed` | `:state(on)` | Space, Enter |
| `Checkbox` | checkbox | `aria_checked` | `:checked` | Space |
| `Switch` | switch | `aria_checked` | `:checked` | Space |
| `Radio` | radio | `aria_checked` | `:checked` | Space, arrows |

- **Each takes a value, a closure or a binding** (`bind`, `bind_with`), as
  a slider does, and tells `on_change` what a person did. With a closure it
  is only ever as that says.
- **Enter does nothing to a checkbox or switch,** as with HTML's. ARIA
  leaves it to the control for a switch.
- **A toggle's words stay the same** whether it is on or not, as a screen
  reader is told that too. A button whose words change, such as Play and
  Pause, is a `Button`.
- **The styled toggle has the button's sizes,** and two looks: with an
  outline and without.
- **The separator's primitive is HTML's `hr()`,** so the styled one is the
  only type.
- **[`Icon`](svg.md#icon) is a primitive,** as it has no look but the
  text's colour. The styled crate gives it again.

An icon is drawn again when its text's colour changes, and other widgets
aren't: one that asks its `PaintCx` for the colour is marked. Neither that
nor labels cost other nodes anything to speak of: at most 0.7% more
instructions over the `ui` harness.

- **`Checkbox::indeterminate`** is apart from whether it is checked, as in
  HTML, and a click clears it. It is `aria_checked`'s `Toggled::Mixed`, so
  that one is `:indeterminate` and not `:checked`, where a browser's can be
  both.
- **`RadioGroup` has the value,** of any type that is `PartialEq`, and each
  `Radio` the one it chooses, in anything that is in the group.
- **`user-select: none`** is for a class on a label, as browsers have none:
  a double click on it selects a word.

#### Focusgroups as built

2026-12-27 (`focusgroup.rs`, `ui/focusgroup.rs`): how arrow keys go through
several controls, by Open UI's proposed
[`focusgroup`](https://open-ui.org/components/scoped-focusgroup.explainer/).

```rust
div().focusgroup(Focusgroup::Toolbar).aria_label("Drawing").child(..)
```

- **Tab stops at a group once,** at what had focus last there, or else the
  first. What is in a popover in it or in another group isn't of it.
- **`Toolbar`:** Left and Right, stopping at the ends; Home and End.
- **`Radiogroup`:** any arrow, going round. It clicks what it comes to, and
  Tab goes to the one that is checked. The proposal leaves both to the page;
  they are what HTML's own radio buttons do.
- **It gives a role,** unless the node has one.
- **A text field in a group** keeps its arrow keys.
- **`Listbox`** came with [selects](#popover-and-select-as-built): Up and
  Down, stopping at the ends; Home and End; and typing to a match, which the
  proposal hasn't.
- **To come with menus:** the proposal's `menu`.

With hovering through labels, instructions over the `ui` harness, which has
neither: up to +0.6%, for a pointer moving from one node to another (10,289
to 10,348).

#### Popover and select as built

2026-12-27, for step 10b.

```rust
let panel = NodeRef::new();
Button::new(SPEAKER).aria_label("Volume").popover_target(panel);
PopoverContent::new().node_ref(panel).child(Slider::new(bind(volume)));

Select::new(bind(format))
    .aria_label("Format")
    .child(SelectOption::new(Format::Mp4, "MP4"))
    .child(SelectOption::new(Format::Gif, || div().child(FILM).child("GIF")))
```

- **`PopoverContent` is only a look,** on a `Popover::Auto`. There is no
  primitive of it, as any `div` can be a popover. It isn't called `Popover`,
  which is the kind of one in `scenery_ui`.
- **A select is one node** with what its button shows and its picker in it, as
  on the web, so `.fruit option` finds its options. All of Chrome's names
  work: `:open`, `selectedcontent`, `::picker-icon`, `::picker(select)`,
  `option:checked` and `option::checkmark`. `select`, `option` and
  `selectedcontent` are elements for that ([`Tag`](#elements-as-built)).
- **What an option shows is a string or a closure,** as a tooltip is, since it
  is made twice: in the list, and in `selectedcontent` while it is chosen.
  The web copies the nodes.
- **`.button(..)`** puts other things in the button, with a
  `SelectedContent` among them or not.
- **For nothing chosen,** the value is an `Option`, and an option for `None`
  says so. There is no placeholder of its own.
- **Values of another type than the select's** panic as the option is put in
  the tree, naming the type, as options are found by context. `1..=40` is of
  `i32`s where nothing says otherwise.
- **The keyboard** is `Focusgroup::Listbox`, in `scenery_ui`. A popover that
  is such a group has focus go to what is chosen as it opens. Letters typed
  within a second of each other are one word, and the same one again goes to
  the next that starts with it. Up and Down open a closed select, and choose
  nothing. Letters do nothing there, where some browsers choose by them.
- **Tab** closes the list and goes on from the button; with Shift it goes
  back to the button.
- **`Ui::show_popover_from(popover, source)`** is HTML's
  `showPopover({ source })`, for a popover opened by a key.
- **Where the list goes** is as in Chrome for the primitive: wherever there is
  more room, as high as fits. The styled one goes below unless it doesn't fit,
  and is 280 px high at most.
- **Assistive technology** is told of a combo box with the words in its button
  for a value, whether it is open, and a list box of options.
- **The icon doesn't turn** as the list opens, which waits for transforms
  ([7c](#motion-planned-2026-12-23)).
- **Its words are centred by their letters,** as a
  [button's](#text-boxes-as-built). An option of other nodes, such as a dot
  and a name in a row, sets `text-box` on what the name is directly in.
- **A slider now shrinks in a row.** It was as wide as the row whatever was
  beside it, which pushed the rest out of a popover.

The gallery has the volume and the speed as [the
player](#mvp-the-player-at-editor-parity) is to have them.

Screens with neither pay nothing for them: instructions over the `ui` and
`ui_lists` harnesses are within 0.1% of before.

#### The player's controls as built

Built 2026-12-28, in `scenery_player`'s `controls/`.

- **One signal holds the clock,** a `Playback` that is plain data. Buttons,
  sliders and keys change it, text follows it, and `Player::frame` advances
  it, then the sound by as much. The controls know nothing of the player or
  its window, for the timeline and an editor to use.
- **What changes seldom is read through a memo:** the speed, whether it
  plays. The clock changes at every frame, and each closure that reads it
  then runs. The volume is an effect, which runs only when it is changed.
- **Keys that play win over what has the keyboard:** Space, J, K, L and M are
  heard on the way down from the window's root. So Space doesn't press the
  button last clicked; Enter does. Arrows, Home and End are heard on the way
  up, and the popovers keep those, which their sliders have.
- **The time's slider** steps a frame by keys, but a hundredth of the way for
  assistive technology, to which a frame is nothing. It is told of the time
  once a second.
- **Whatever stops playback ends the shuttle too,** reaching an end included,
  so the speed shown is the one it will next play at.

A playing frame of the controls takes 23 µs, for 6 µs when they were one
widget drawn by hand, which had no nodes to lay out. About 9 µs is layout,
with two texts laid out again, and 9 µs the closures and what they set. That
is 0.14% of a frame at 60 Hz, without drawing the pixels, which wasn't
measured: fewer change than the whole strip that did before. The
`moving_square` example is 0.39 MB (2.3%) larger. Both are release builds.

#### The timeline as built

Built 2026-12-28, in `scenery_player`'s `controls/timeline/`, as the default
`Track`. `Track::Slider` is the other.

- **Two widgets, one over the other.** The marks (ruler, lane, frames,
  navigator) are drawn again only when the view changes. The playhead is what
  a playing frame draws: one area around where it was and is, with what it
  has played between them, and while zoomed another on the navigator.
- **The playhead hears the pointer for all of it,** so there is one drag, in
  a field of the widget. Its box is 8 px longer at both ends, for the knob
  not to be cut off there.
- **`Player::frame` moves it on,** after the clock and before the sound:
  scrolling past an end while dragging changes the time, and playback
  leaving the view turns the page. Scrolled away from while paused, the view
  stays there.
- **A drag ends when the window loses the keyboard,** as the rest of what is
  held does, or it would go on scrolling past an end.
- **It pauses to scrub, not to navigate.** Playback goes on while the
  navigator is dragged, and the view comes back to it on letting go.
- **The thumb is at least 16 px wide,** to be held by. All that is drawn of it
  counts as the thumb, or a press beside its true length would move the view.

Two things were added to `PaintCx` for it, for any widget to use.
`layout_text` and `paint_text` set text in the node's own font, size and
colour, and `scale_factor` gives lines one physical pixel wide. A widget that
asks for either is painted again when it changes, as with
[variables](#variables-in-widgets-as-built).

A playing frame of the controls, 1,200 px wide, takes 21 µs with the timeline
(23 µs zoomed in) and 28 µs with the slider, whose thumb is laid out at each.
Neither counts drawing the pixels. The `timeline` feature adds 65 KB (0.4%) to
the `moving_square` example, in a release build.

#### The system as built

Built 2026-12-28, in `scenery_ui_winit`.

- **Which colours the user prefers** is winit's `ThemeChanged` on Windows and
  macOS, and the settings portal's `color-scheme` on Linux, where it needs
  the `a11y` feature as `reduced-motion` does. `Ui::set_color_scheme` tells
  the stylesheets. As in CSS, no preference is light.
- **Following it is chosen.** `Window::color_scheme` has a window keep to one
  scheme, title bar included. The player does, dark, unless `Theme::System`
  says otherwise.
- **The light variables are written twice** in the components' theme, for
  `.light` and for `.system`, and a test holds them to each other. CSS's
  `light-dark()` would need them once, and is worth having if another theme
  wants it.
- **While Windows has the thread** nothing woke winit: moving or sizing a
  window by its frame, and opening its menu, run a loop in `DefWindowProc`.
  A timer runs around those now, whose message that loop does hand out, and
  the host draws what is due.
- **A window no one can see is not drawn, but an app that moves goes on,** for
  its sound: `App::frame` is still called, at the display's rate. The player
  no longer pauses as it loses the keyboard, so this is what plays on while
  it is minimised.

Frames in a second, on a display of 160 Hz:

| | Before, GPU | Before, CPU | Now, GPU | Now, CPU |
| --- | --- | --- | --- | --- |
| Being moved | 160 | 0 | 160 | 64 |
| Its menu open | 0 | varied | 64 | 64 |
| After the menu closed | 0 | 160 | 160 | 160 |
| Minimised, not drawn | 0 | 0 | 160 | 160 |

64 is as often as Windows' timers run. No drag by a real mouse was measured:
the loop was started by a message.

#### What a change of style lays out

Built 2026-12-28 (`Stale` in `layout.rs`). A changed style had the node and its
parent laid out again. Now it goes by who reads what changed, as in cephal's
own tree:

| Changed | Laid out again |
| --- | --- |
| `inset` of an `absolute` or `fixed` box | Its containing block's step that places such boxes |
| Anything else of one, but its alignment and `position` | That, and the box |
| `inset` in the flow (`relative`), `align-self`, `flex-grow`, `-shrink` | Its parent |
| All else | The box and its parent |

- **The rules are cephal's,** but not its code: it has them in its ready-made
  tree (`Tree::set_style`), private, and we lay out our own nodes. zgui
  doesn't have them. Were they public, `Stale::between` could go.
- **What isn't known is laid out.** A property that cephal adds counts as one
  that the box itself reads, until it is listed.
- **Whether a container scrolls further** follows by itself: cephal gathers how
  far its content reaches after placing it.
- **`scenery_2d` keeps the simple rule:** nothing in it sets an `inset`. Its
  objects move by their own position, or by a shift after layout.

Instructions for a frame, of 101 boxes in a block, one of which changes
(`move_frame`):

| | Before | After |
| --- | --- | --- |
| `left` of an `absolute` box | 307,420 | 26,911 |
| The same of an empty one, as a slider's thumb | 297,601 | 23,264 |
| `width` of one | 309,292 | 34,771 |
| `left` of a `relative` box | 303,969 | 298,081 |
| `margin-left` in the flow | 306,353 | 306,868 |

Comparing the styles costs a moving `width` 427 instructions a frame (1.7%), and
building a tree 0.2%.

A `relative` box still has its parent place all of its children, from sizes it
has. Browsers shift the box alone. That would need the parent's reach gathered
again without placing them, which cephal does but doesn't let others ask for.
`translate` moves a box without layout.

#### Against zgui

Measured 2026-12-28, just before `zgui_editor` was removed: the CPU's part of one frame,
up to the list of what to draw, with no window and nothing drawn. Medians of
300 in microseconds, release builds, in the same process where both have the
same tree: rows of a label, a swatch, a value and a spacer, under the same
stylesheet, text by signals, in a window of 1280×800. Both drew one frame for
each step.

| | zgui, 100 rows | Ours | zgui, 1,000 rows | Ours |
| --- | --- | --- | --- | --- |
| One label's text | 33 | 6 | 133 | 12 |
| One swatch's class | 19 | 2 | 94 | 7 |
| The pointer from a row to another | 24 | 3 | 90 | 11 |
| The window 80 px narrower | 780 | 64 | 8,500 | 670 |
| Opening, first frame included | 9,200 | 3,000 | 63,000 | 22,000 |
| Nothing changed | 0.2 | 0.1 | 0.2 | 0.1 |

The two applications, playing at 1,200 px wide: 86 µs a frame in
`zgui_editor` and 24 µs in the player (92 and 26 zoomed in). `moving_square`
is 37.4 MB with the editor and 17.6 MB with the player. Four seconds after
opening, the editor has used 660 to 1,160 ms of the CPU and the player 360 to
420. Both reserve about as much memory, the player 194 MB and the editor 197 to
219, and their working sets are alike (147 to 181 MB, and 159 to 200). The
player reserved 360 to 370 until 2026-12-28, by wgpu's default block sizes (see
[GPU.md](../crates/scenery_present/GPU.md)).

zgui does more for that: all of CSS through Stylo, grid, filters and
animations among it. This says nothing of drawing on the GPU, nor of what
only zgui has.

#### Variables in widgets as built

2026-12-27. A widget has the theme's colours and lengths as it paints:

```rust
let primary = cx.color_var(var("primary")).unwrap_or(Color::WHITE);
let rim = cx.length_var(var("rim")).unwrap_or(1.0);
```

- **They are what CSS says for its node:** set by the nearest node over it or
  by its own rules, through other variables, with `em` by its font.
- **It is painted again when one it read changes,** and not for others. What it
  read is kept beside the widget, from its last painting; the text's
  colour, `cx.color()`, is one of those now rather than a flag of its own.
- **Names share bits** in what is kept, as they do for
  [styles](#styles), so a widget is sometimes painted when it needn't be.
- **A variable of its own,** such as `--timeline-stripe`, lets an application
  change a part of it.
- **The dev tools' graph keeps its colours in Rust.** It has one look, and no
  one restyles it.

Instructions, over the `ui` harness: screens that read none are between
-0.24% and +0.03%. A frame that paints one widget of two shapes, in a tree of
504 nodes under a theme of 24 variables: 3,507 with its colours in Rust,
3,508 with the text's, and 4,772 with the theme's last two variables. That
is about 630 for each, as they are looked for from the first, and well under
a microsecond. A widget that draws many things looks each up once.

#### Button and slider as built

2026-12-26, for step 10a, in [the shape above](#reusable-components).

- **`Slider`, `SliderTrack` and `SliderThumb` are the primitive's types.**
  The track makes `::slider-fill` and `::slider-fill-over`, or
  `::slider-segment(n)` for several
  thumbs, then the marks of `.ticks(..)`, then has what is put in it. A
  thumb that is left out isn't there; the keys still work, as they are the
  slider's if it has one.
- **A thumb sets the first number that has none.** They come and go with
  `show`, and one that comes back takes the number that is free. More of
  them than numbers is a panic.
- **What is said for a value** without a label is `thumb_aria_value_text`,
  a function of the value; `aria_value_text`, which any node has, is one
  text.
- **What it is set to** is a number or an array, `f64` or `f32`
  (`SliderValue`), so how many thumbs there are is known while compiling.
  One thumb has none of what several need: no segments, no names for
  nodes, and no looking for neighbours.
- **Only where things are along the track is set on nodes** (`left`,
  `width`, or `bottom` and `height`). The rest is a stylesheet in a layer of
  its own, which any rule of an application goes over.
- **Its events are `on_change`,** all the way through a drag, and
  **`on_commit`,** when it is done: HTML's `input` and `change`. A text
  field's `on_change` is already the former, so HTML's names would have
  said the opposite on two controls. Bits UI's are the same two.
- **Keys and steps are Chrome's:** arrows a step, or a hundredth for
  `Step::Any`; Page Up and Page Down a tenth or a step, whichever is more;
  Home and End to the ends. Steps count from the least, and a most that is
  no whole number of steps away can't be reached.
- **A thumb pushes the next along** (`ThumbCollision::Push`), and that one
  the one after, keeping the least gap, until they are at the end. Pushed
  thumbs stay where they were pushed to: they don't come back with the drag,
  nor stick to a thumb they began it beside. With `ThumbCollision::Stop` a
  thumb stops there instead, which suits the ends of a clip, where moving
  one shouldn't change the other. Keys, assistive technology and dragging
  what lies between two do the same.
- **Thumbs never pass each other,** so "Start" stays the start. Of those
  that cover each other, the one that can go the way of the drag is
  dragged, as only the topmost can be pressed. Whether they do is asked of
  where they are, not of how the slider is styled; any other thumb is the
  one dragged once it is pressed.
- **A thumb taken off its middle doesn't jump.** A press elsewhere brings
  the nearest there.
- **A value past the ends** is shown at the end and left as it is, until a
  person changes it. HTML would change it.
- **`:state(active)`** counts focus only where it shows
  (`:focus-visible`), so a label goes when the pointer lets go.
- **What lies between two thumbs is dragged as one,** and takes both along,
  as far apart as they were, up to the end or as `thumb_collision` has it
  at a neighbour; stops keep as many of them between the two. A press
  anywhere else brings the nearest thumb. Open UI's
  [`<rangegroup>`](https://open-ui.org/components/enhanced-range-input.explainer/)
  has an attribute for this, `interaction="range"`, where a press outside
  moves the nearest interval; here both are to hand with nothing to set. The
  keys are its prototype's: Shift with an arrow or a Page key moves the
  interval beside the thumb, on the side it goes to if there is one.
- **What a press would do can be seen before it.** `:state(target)` is the
  thumb a press here would bring, or the interval it would take and both
  its thumbs. It is also the segment pointed at before the first thumb or
  after the last, so one side of the track can light up; with one thumb it
  is `::slider-fill` or `::slider-fill-over`. On a thumb it is only the
  thumb. `:state(dragging)` is
  what is being dragged. Neither is in a standard, and `:hover` can't tell:
  the pointer is in the slider's box, seldom on the thin track itself.
- **What can be pressed is the slider's own box,** so its `height` says how
  far from the track that is. The theme has 20px around a track of 4px, and
  `cursor: pointer`.
- **Thumbs can take room of the track.** Centred on their values, those at
  one value cover each other, and those at the ends hang over them. With
  `--slider-thumb-room` set to how long one is, each takes that much: with
  `N` of them in a track `L` long, a fraction `p` is at `p(L - Nr)`, past the
  room of the thumbs before. So any number lie side by side, all within the
  track, as browsers keep their one thumb. It is 0 in the primitive. The
  component sets it to its thumb's size, and squares corners that meet by
  `:state(joined-start)` and `:state(joined-end)`; an application that wants
  them to cover each other sets it to `0px`. Ticks go where the thumbs
  before and after a value meet. One thumb takes no room yet.
- **A thumb changes its colour when used,** and has nothing drawn around it
  but the outline of keyboard focus: a ring would cross the thumb next to
  it, or need the order they are painted in to change.
- **Dragging is the web's:** `capture_pointer` when pressed, then moves
  while `has_pointer_capture`. The latter was missing, and a touch had no
  button, where the W3C gives it the primary one; so each control that is
  dragged had code of its own for both. Now
  `press.button == Some(PointerButton::Primary)` is right for all. It adds
  18 instructions to a pointer's move (7,889 to 7,907, against `2ed23f7`).
- **All of where things are is in one file,** `place.rs`: a value's place in
  CSS's `calc()`, and a pointer's value. For the latter it has to know how
  much of the track is left, which only layout does: `EventCx` got
  `content_box_size`, which is what a browser's `ResizeObserver` calls
  `contentBoxSize`. It costs what doesn't ask at most 0.09% (a pointer's
  move, 10,173 instructions to 10,182, against `ba7ac34`).
- **A thumb's label is placed by its thumb's edges** (`bottom: 100%`), being
  in it, so nothing is anchored and it can go past the slider's ends.
- **A slider that goes up** is in `:state(vertical)`, as CSS has nothing to
  tell by.

`scenery_ui` got, for any node: `aria_value_now`, `aria_value_min`,
`aria_value_max`, `aria_value_text` and `aria_orientation`; `on_access`, for
what assistive technology asks; `Number`, a number or a closure;
`Binding::get` and `set`; and `var(--a, var(--b))` for what isn't a length
or a number, which could already. `child` takes one node or any number of
them, as `class` does.

Instructions against `b142dfb`, the commit before `translate` contained boxes
and `child` took any number, over harnesses with none of these controls:
the `ui` harness from -0.4% to +0.9%, the most being 149 more for changing
the colour of a node with a transition on its opacity (16,456 to 16,605);
building its movie +0.2%, and replacing a thousand rows +0.15%. The
`ui_lists` harness is at most +0.06%.

#### Context as built

2026-12-26. What a control of several parts needs, for anyone's own:

```rust
fn tabs() -> Div {
    div().provide_context(Tabs { chosen: RwSignal::new(0) })
}

fn tab(number: u32) -> Div {
    div().with_context(move |tabs: Option<Tabs>, tab| {
        let chosen = tabs.expect("a tab is in tabs").chosen;
        div()
            .aria_selected(move || chosen.get() == number)
            .on_click(move |_| chosen.set(number))
            .merge(tab)
    })
}
```

- **`provide_context` gives a value to all in a node,** and `with_context`
  finishes a node with it when that is put in a tree. Rust builds a child
  before what it goes in, so a part can't ask for it any sooner. It is
  called once; what follows a signal does as ever.
- **`merge` puts what a user set over a component's own.** Classes are kept
  in that order, the component's first, so that a user's layered rules win
  too; styles, `aria_`, flags and states give way; handlers of both are
  called, the component's first.
- **It is found through the tree,** from the node up, nearest first. So it
  is right for what [`show`](#reactivity-as-built) and `each` add later,
  needs nothing kept for the nodes between, and goes with its node.
- **Not by `reactive_graph`'s owners,** which have a context too: it is for
  `Send` values, and our regions' owners have no parent. Giving them one
  would leave a weak reference in it for each row ever built.
- **It adds no node,** and nothing in the tree for those that don't use it.
  A builder is four bytes larger, for which flags it was given. Nodes are now linked to their parent before their children
  are built rather than after, for those to look up through.

Instructions against `bdf946c`, over harnesses that use none of it: building
the `ui` harness's movie +0.09% (18,128,143 to 18,144,567), replacing a
thousand rows +0.08%, and the rest from -0.08% to +0.01%, with every idle
frame, paint, scroll, pointer and typing case the same. The
`ui_lists` harness is at most +0.05%.

#### Text boxes as built

2026-12-26, for centring a button's words.
[`text-box`](https://drafts.csswg.org/css-inline-3/#leading-trim),
`text-box-trim` and `text-box-edge` cut a line's box down to its letters.
A font's line has more room above its capitals than below its baseline, or
less, so centring lines doesn't centre letters: in Segoe UI at 13px,
capitals are 0.8px too low, in browsers as well. The theme's buttons have
`text-box: trim-both cap alphabetic`.

A sign such as `+` is where its font has it, still 0.8px low in Segoe UI:
the property goes by the font's measures, not by what is written. An icon
is exact.

Every keyword is taken but `ideographic` and `ideographic-ink`, whose
measures aren't read from fonts. Where it otherwise differs from CSS:

- Text directly in a flex box is trimmed by that box's `text-box-trim`. In
  CSS it is in an anonymous box that the property doesn't reach, so a
  button needs a `span`, or to be a block.
- A box trims the text directly in it, each piece by itself. CSS trims the
  first and last lines in a block, however deep they are.
- The measures are of the font the line starts in, where CSS has the first
  font of the list.

Instructions against `5e79260`, over harnesses that don't use it: from -0.9%
to +0.2%, the most being 28 more for a frame that changes one colour (14,781
to 14,809).

#### Translate as built

Built 2026-12-26, alone, ahead of the rest of
[7c](#motion-planned-2026-12-23), as centring a slider's thumb needs it.

- **A box's corner is moved as it is placed,** in compose, so what is in it,
  its bounds, clips, hits and damage are all of where it is seen. Nothing is
  laid out or recorded again; a transition of it only places the subtree
  each frame. It is kept in `BoxStyle` behind one pointer, as few boxes
  have it.
- **It is painted as if it were positioned,** over siblings that aren't, as
  CSS has it.
- **What it is an anchor for follows it,** on its way too, as
  [the spec](https://drafts.csswg.org/css-anchor-position-1/) has it: an
  anchor's place "includes transforms". Here it does so in the same frame.

Where it differs from CSS:

- One or two lengths; a third, towards the reader, is refused, as nothing
  here has depth.
- A box that is moved is what the `absolute` boxes in it are placed against,
  as in CSS, but not the `fixed` ones, which still go by the window. Layout
  takes popovers for `fixed`, and those have to go by the window.
- How far something scrolls counts what is in it where it was laid out. In
  CSS it follows, for which layout would run for each frame of a transition
  that now only places boxes.
- Where it lands is in whole device pixels, while it moves too, as all
  boxes are until there are layers.

Instructions against `de87e7d`, with the traits of
[NodeBuilder](#types-traits-and-names), which cost nothing by themselves
(at most +0.12%): over the `ui` harness from -0.7% to +0.5%, and up to +1.4%
for a frame in which only colours change (a swatch's 14,612 to 14,721; all
of a fade's 16,243 to 16,469). Lists of 50,000 rows, from -1.0% to +0.1%.

#### Painting as built

`opacity`, `box-shadow` and `outline` (2026-12-21), and borders whose sides
have different widths, which were drawn as wide as the widest.

- **`opacity`** fades a node and all in it as one picture, through the
  renderer's mask. The mask covers only what is drawn in it, within the
  window, worked out as it is painted: a node that isn't faded pays one
  comparison. At 0 nothing is painted, but as in CSS it can still be
  clicked.
- **`box-shadow`** is CSS's, in all its parts. Each part can be a variable,
  but not the whole: a theme sets the colours, and a class the shape. The
  `var()` after two lengths or more, with nothing but `inset` after it, is
  the colour.
- **`outline`** is drawn over the node's siblings in its layer, so a
  neighbour doesn't cover a focus ring. Its colour is the text's unless
  set. CSS draws it over the whole stacking context, so there a parent's
  next sibling doesn't cover it either. Its corners follow the border's.
- **Each side of a border has its own width and colour** (2026-12-24):
  `border-bottom: 1px solid red` leaves the other three alone, and
  `border-color` takes one to four colours. A border all of one colour is
  drawn as before. Otherwise there is a path for each colour, and two
  sides meet along the line from the box's corner through its padding's;
  with round corners, each path clips the whole border.
  Four colours to keep and compare add about 300 instructions to a frame
  that restyles one node (2%), about 700 where it has as much style as a
  button (4.6%), and 0.5% to building a tree.
- **Only `solid` lines,** for outlines as for borders; `auto`, the
  browser's own focus ring, is an error.

#### Text that doesn't fit

`text-overflow: ellipsis` (2026-12-21), with the conditions CSS has:
`overflow` cuts the text off and `white-space: nowrap` keeps it on one line.
Tailwind's `truncate` sets all three.

- **It works from the text's own style or that of the block around it,**
  where CSS is usually written. In a flex container the text is an item of
  its own, so there it must be on the text, as in CSS.
- **The cut** falls between letters, after as many as fit beside the
  ellipsis, and keeps at least the first. Layout doesn't change, so it is
  worked out only when the text is drawn again.
- **`overflow: hidden` now lets a flex item shrink below its content,** as
  in CSS; it didn't before. `overflow: clip` has the old behaviour.
- **Wrapped text** isn't cut short: CSS has no standard property for it yet
  (`line-clamp`), and it can wait for one.

#### Showing and the pointer

`visibility`, `pointer-events` and `cursor` (2026-12-21) inherit, as in CSS,
in a small group passed down beside the text style (`Presence`). So a node
knows whether it is found under the pointer without asking its ancestors.

- **`visibility: hidden`** keeps a node's place and draws nothing; what is
  in it can still be `visible`. It can't have focus or the pointer.
- **`cursor`** takes every keyword of CSS's, through the `cursor-icon` crate
  winit uses, but no images. `auto` is the I-beam in a field and over text
  that can be selected, and the arrow elsewhere, also in the room a text
  node's box has beside its lines. Selecting makes no difference, as in
  Chrome and Firefox (Safari keeps the I-beam until the release).
- **The host asks** `Ui::cursor(window)` after input and frames, rather than
  being told: a pure function of what is hovered needs no state to keep in
  step. The player does so once it uses `scenery_ui` (step 5).

### Reactivity as built

Step 5's second part (2026-12-21), in `scenery_ui/src/reactive` and
`scenery_ui_style`'s `prop.rs` and `follow.rs`. What differs from the
design, or was settled while building:

- **`Ui::mount_view(parent, component)`** is new. A signal belongs to what
  is being made when it is, so the component has to be called by the `Ui`,
  not before `mount`. Its signals, memos and effects go when its nodes do.
  `show` and `each` do the same for what is in them.
- **Signals made in a handler** belong to the nearest component the
  handler's node is in, found as the event is delivered, and to the `Ui` if
  it is in none. What the handler defers makes its signals there too. The
  first version left them to nothing, so they were never freed.
- **`ArcRwSignal` for signals kept in data,** such as a todo that a button's
  click adds to a list, which may outlive the button. It lives while
  something holds it, as Leptos's does; `RwSignal::from` gives a row a
  handle that copies. An `RwSignal` there would panic once its component
  went. Like the rest it stays on its thread, so it isn't `Send`.
- **Components' owners aren't nested.** `reactive_graph` drops what is below
  an owner with it, so a component mounted by another's handler would have
  died with that one. Each goes with its own nodes, the innermost first.
- **Two queues, not one.** An effect is made where no `Ui` is at hand, so
  effects wait in the thread's queue and bindings in their `Ui`'s. A frame
  runs effects until they settle, then bindings, so a node is set once to
  what it ends as. After 100 rounds the rest waits for the next frame: two
  effects that set each other don't stop the window. Standard error then
  says once where those effects were made.
- **`show` and `each` leave a marker** among their parent's children, as
  web frameworks leave a comment, and put their nodes before it. No pass,
  `children` or `:first-child` sees it, so they make no box, nest in each
  other, and nodes put beside them by hand stay where they are. The rejected
  alternative was a node like CSS's `display: contents`: moving one is a
  single step, but then layout, `inherit`, selectors and `parent` would all
  have to look through it.
- **What goes in a div is an `IntoChild`,** new: any `IntoNode`, or `show`
  and `each`, which have no node of their own to return from `mount`.
- **From the outside in.** `show` and `each` wait in a queue of their own,
  run before anything else and after each effect, the outermost first. So
  a closure in `show(move || user.with(Option::is_some), ..)` can unwrap the
  user: when there is none it is gone before it would run. In the order
  signals tell them, it could run first.
- **`each` moves the fewest rows** it can (the longest run already in order
  stays), and skips the rows before and after a change without a map. Items
  with the same key are told apart by their order, where zgui panics.
- **`Selector` forgets a key** with the last component that asked about it,
  as zgui's does. For that a node's closures run in their component's owner
  each time, not only the first, which also frees what they make.
- **A closure runs once when its node is made,** so its text and style are
  there before the first frame.
- **What is set last wins,** closure or value: each closure knows which
  properties it sets and leaves those set again after it, down to one side
  of a padding.
- **`Memo::new(move |previous| ..)`** is given what it returned last, as
  Leptos's and Floem's are: the memo keeps it anyway, to compare.
- **Closures work on sides, `gap` and variables** too, each calling the
  closure once for all it sets.
- **`reactive_graph` without its `effects` feature:** we run effects
  ourselves, so need no executor. The feature would also print a warning
  for each signal a handler reads, in debug builds.
- **`set_text` and `set_disabled`** now do nothing when nothing differs.

A signal that one node's colour follows costs 15,537 instructions a frame
among 504 nodes, where setting it by hand costs 13,417. The queues take an
idle frame from 1,182 to 1,537 and building the tree up 0.7%.

In a list of 1,000 rows, each a box around a label, adding one in the
middle costs 3.34 million instructions, removing one 3.24 million and
moving the last to the front 4.37 million. Adding is 99% laying
the list out and placing the rows that shift, and moving 83%: matching the
rows costs `each` about 700 for each then. Markers cost each walk over children a comparison:
1.7% of a resize, 1.8% of painting a window, and 2 instructions a sibling in
hit testing.

### Hosts as built

Part 4 of step 5 (2026-12-21). The player went from about 3,000 lines to
1,700, tests included, and no longer depends on winit, wgpu or
softbuffer.

- **[`scenery_present`](../crates/scenery_present/README.md)** (about
  1,300 lines, nearly all moved): `Presenter::open(window)` takes anything
  with `raw-window-handle`'s handles, `present(&Frame, paint)` a size in pixels, its
  damage and a closure that paints the areas asked for. It keeps the startup report
  itself, so hosts needn't know of it. It depends on neither winit nor
  `scenery_ui`.
- **[`scenery_ui_winit`](../crates/scenery_ui_winit/README.md)** (about
  800): `Window::new(title, size).run(component)` for an app that is nodes
  and signals, `run_app(app)` for one that also has time pass or paints
  surfaces. Its `App` trait names nothing of winit's; it can move when a
  second host needs it.
- **Frames:** the host draws one when an event or a stylesheet left
  something to do (`Ui::needs_frame`), and after a frame whose
  `App::frame` returned `Next::Frame`. `App::frame` is told the time since
  the last frame only if that one asked for this; otherwise none passed, so
  an app never jumps by however long it waited.
- **Least size:** `Window::min_size` is the window's, in logical pixels,
  and none by default. It isn't taken from the content's CSS
  (`min-height` and the like), as browsers and GPUI don't either.
- **Cursors:** set after each event and frame, when `Ui::cursor` changed.
- **Hot reload:** with the feature, every window watches its stylesheets;
  the watcher wakes the event loop, and errors go to stderr.

What differs from the plan:

- **The player's controls moved into the tree now,** as one custom widget
  holding the clock, rather than waiting for step 11. Left out of it, the
  host would have needed a hook for winit's raw events, a second display
  list drawn over the first, and damage of its own, all for one user. Step
  11 still rebuilds them from nodes and widgets. Captured frames are the
  same to the byte.
- **Sections.** That second list also kept the movie's paths from being
  prepared again each time the controls' time changed
  ([`PathRuns`](../crates/scenery_render_wgpu/src/paths.rs) prepares a
  whole run again if any of it changes). `Sink::section` marks where
  content that changes apart begins; the wgpu backend starts new runs
  there, and others ignore it. `Ui::paint` marks one either side of a
  surface, so this holds for any app and not only the player.
- **A surface the system calls outdated is set up and asked again at
  once,** where the frame used to be dropped. A movie draws another; an
  interface waiting for a click wouldn't, and would show what it was
  before.
- **Losing the window's keyboard stops the sound at once** rather than
  with the next frame, which a minimised window may not draw.

**The to-do list** is `scenery_ui_winit`'s `todo` example: about 200
lines of Rust and 190 of CSS, with two themes, and tests that click and type
through it without a window. Writing it
changed nothing in `scenery_ui`, but showed what an app soon misses:
scrolling, for a list longer than its window, and the system's fonts for
characters another lacks, such as "✓". Built for the CPU
alone (`vello_cpu`) it is a 5.0 MB program (2026-12-24) that shows its first frame in 30
ms, where the GPU takes about 380 ms, nearly all opening the device (this
machine, release build, single launches).

Left: several windows, files dragged in, and waking the
window from another thread, which nothing needs while signals stay on one.

### Accessibility as built

Step 6 (2026-12-22). `Ui` keeps the tree and `scenery_ui_winit` hands it
to the platform.

- **What a node is** follows from what it does, so most need nothing
  said: text is a label, what is both focusable and clickable a button,
  and a plain div is left out while what is in it isn't. The builders add
  `.role(..)`, `.aria_label(..)`, `.aria_checked(..)` and `.aria_selected(..)`; all but
  the role also take closures. `Ui::set_access` changes a node already
  made.
- **Names:** buttons, checkboxes, tabs, headings and the like are called
  by the text in them, worked out here. AccessKit does so for some roles,
  but then tells no one when that text changes. The text is then left out
  as a node of its own, so it isn't read twice.
- **Custom widgets** describe themselves in `Widget::accessibility`, with
  *items* for what isn't a node: the player's button and its bar are two.
  What is asked of an item arrives in `Widget::access` with its key. A
  widget is described again when it is painted again, and sent only if it
  says something else, so it should round a value that keeps changing: the
  player's time is told once a second.
- **Updates:** the passes list the nodes that changed as they go, and the
  end of the frame describes those alone. AccessKit panics on an update
  that names a node it wasn't sent, so one the host didn't take is made up
  for by a whole tree. A random test sends 6,000 changes to two windows
  through AccessKit's own consumer, and compares what they add up to with
  the windows described anew.
- **Requests** arrive as `Input::Access`. A press is the same click a
  pointer makes. Those for nodes disabled, hidden or gone since do
  nothing.
- **When nothing listens** nothing is listed or built. The host starts it
  when the platform asks for the tree.

What differs from the plan:

- **The feature is the host's.** `a11y` is on `scenery_ui_winit`,
  `scenery_player` and `scenery`, on by default, and switches the
  platform's adapter. `scenery_ui` always depends on `accesskit`, which is
  only the vocabulary (it and `uuid`), so a component can say
  `.role(..)` without asking whether the feature is on.
- **Relations wait for step 8.** A builder has no way to name another
  node yet, and popovers need one too.

Checked on Windows through UI Automation, which Narrator reads: the to-do
list's tree, its places at 150% scale, and pressing, ticking, deleting and
focusing. Not yet listened to in a screen reader, nor run on macOS or
Linux.

**Costs** when nothing listens, by callgrind against the commit before:
an idle frame takes 12 instructions more (1,537 → 1,549) and a movie's 21.
Building 1,000 rows takes 0.3% more at most, list changes 0.5–2.2%, one
node's change 1.9–2.6%, and a variable read by many nodes 4.8%, the most
of any case. Painting and hit testing are unchanged. `a11y` adds 0.49 MB
to the to-do list's release build (6.43 → 6.93 MB). A frame while
something listens hasn't been measured.

Left: more of ARIA's states, such as expanded, as widgets need them.

## Decisions fixed now

Built later, but shaping the core, so decided before step 1 to avoid
rework:

| Later feature | What the core does from the start |
| --- | --- |
| Docking, tear-off and multiple windows | One arena, several roots; subtrees move between them with their state |
| Scrolling containers | Scroll offsets applied in the compose pass, so scrolling never re-runs layout (zgui's design); clips per node |
| Virtualized lists and trees | Constant-time insert and remove; keyed `each` reuses nodes; a widget may create children as it is laid out |
| Text input and IME | Text and composition events dispatched to the focused node; a caret rectangle query for the IME window |
| Drag and drop | Drag events in the dispatch from the start; the top layer for drag previews and drop zones |
| Custom title bars | Nodes can mark a window region (caption, resize edge, window button) that the host maps to the platform's window hit testing |
| Developer tools | Debug names, style provenance and pass reports behind `devtools`; an inspector API as messages |
| Several monitors | Scale factor per root (per window), not per `Ui` |
| Parallel passes | Stable addresses and `Sync`-safe node records |

## Beyond the MVP

Not in the MVP, in a rough order of what a fuller editor needs first.
Scrolling, text input, virtualized lists and developer tools were here,
and are now [alongside the steps](#alongside-the-steps).

1. **Resizable panels:** a splitter widget, capturing the pointer and
   setting its panes' flex basis; small on the MVP core. Then [container
   queries](#container-queries-planned) (500–800), so a panel's content
   follows its width, and `@container anchored(..)` with them.
2. **Inspector widgets,** as [components](#reusable-components): tabs,
   curve editor.
3. **Context menus,** on the popover.
4. **Trees and tables,** virtualized.
5. **Multiple windows,** then **docking:** a layout of splits and tabs,
   with drag and drop and drop-zone previews; tear-off panels become
   windows.
6. **Custom title bars:** the window without the OS frame, with drag and
   resize regions. Per platform: Windows 11's snap-layout menu on the
   maximise button needs Windows' own hit testing (`WM_NCHITTEST`), which
   winit doesn't expose; Wayland asks for client-side decorations
   differently.
7. **Images** (loading and decoding for `Image` nodes), **drag and drop
   with the OS,** **commands** (shortcut maps, a command palette,
   application undo and redo), **right-to-left layout** and
   **internationalisation.**
8. **The DSL.**

Render work the UI benefits from, tracked in [render.md](render.md): the
bitmap glyph atlas ([text](#text)). Per-corner radii, which came before
step 2, are done.

With these, `scenery_ui` is a full-featured toolkit; the MVP is its core
and the editor's widgets.

## Open questions

- **Style overrides:** computed styles are interned (step 2); whether
  step 4 keeps per-node overrides beside a class's style, as zgui does,
  or interns each node's computed result whole, is measured then. Hot
  reload relies on classes being referred to by ID either way.
- **One parsing path or two:** development builds could parse stylesheets
  at run time from the start instead of at compile time, which keeps
  `include_css!` simpler, but then development and release behave a
  little differently.

## References

- zgui: the fork at `../zgui`, module docs of `zgui-arena`, `zgui-dom`,
  `zgui-runtime`, `zgui-input`, `zgui-anim`, `zgui-a11y`, `zgui-scene`,
  `zgui-scroll` and `zgui-reactive`.
- Masonry: [crate docs](https://docs.rs/masonry/latest/masonry/),
  [pass system](https://docs.rs/masonry_core/latest/masonry_core/doc/internals_01_pass_system/index.html),
  [concepts](https://docs.rs/masonry_core/latest/masonry_core/doc/internals_02_masonry_concepts/index.html).
- GPUI: [crate docs](https://docs.rs/gpui/latest/gpui/),
  [GPUI Kit element guide](https://gpui-kit.com/docs/element/).
- Floem: [crate docs](https://docs.rs/floem/latest/floem/).
- [`ui-events`](https://docs.rs/ui-events/latest/ui_events/),
  [cephal](https://docs.rs/cephal/latest/cephal/).
