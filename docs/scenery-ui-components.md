# Restructuring the UI controls

Agreed 2026-12-26; not built yet. This replaces what
[scenery-ui.md](scenery-ui.md) says of the two crates' structure: "The shape
agreed", the paragraph on context after it, "Themes and variants" where it
says a variant is only a class, and the `side_by_side` class under "Button
and slider as built". The rest of that document still holds, and what a
slider does doesn't change. When this is built, put the result in
scenery-ui.md and delete this file.

All code here is proposed unless it says otherwise.

## What is wrong now

- **`scenery_ui_components` has no components.** It is CSS files, and two
  functions (`controls.rs`) that call a primitive and add a class. There are
  no props or variants, only exported class names.
- **The slider primitive isn't made of parts.** `slider(value)` puts itself
  together in `into_element`. Its parts are methods of the slider
  (`s.track()`, `s.thumbs()`), so using them means holding a value and calling
  `s.root()` first. They are untyped `Div`s, which can't be named or nested
  like anything else in the library.
- **Settings panic if they come after a part is made** (`Rc::get_mut` in
  `settings()`), which follows from the same shape.
- **`side_by_side` is a class to remember.** It is only a look, and should
  be what the styled slider does by default.

## The two layers

| | `scenery_ui_primitives` | `scenery_ui_components` |
| --- | --- | --- |
| Like | Bits UI, `gpui-base` | shadcn-svelte, `gpui-component` |
| Gives | one unstyled type for each part | one finished control |
| Has | value, settings, roles, focus, keys, dragging, states | layout, theme, props, variants |
| CSS | only what positions the parts | the whole look, in a `@layer` |
| Made with | `scenery_ui`'s public API | the primitives' public API |

If either needs something it can't reach, the layer below gets it publicly.
There are no private back doors, so anyone's own controls can do the same.

### Primitives

```rust
use scenery_ui_primitives::{Slider, SliderFill, SliderThumb, SliderTrack};

Slider::new(bind(volume))
    .max(10.0)
    .class(css::volume)
    .child(SliderTrack::new().child(SliderFill::new()))
    .child(SliderThumb::new())

// The first thumb takes the first number, and so on.
Slider::new(bind(trim))
    .step(0.5)
    .child(SliderTrack::new().child(waveform()))
    .child([SliderThumb::new(), SliderThumb::new()].map(|t| t.child(handle())))
```

- Each part is a type with `new`, implementing `Styled`, `ParentBuilder` and
  `IntoNode` (so `NodeBuilder` too), as `Button(Div)` already does.
- `.child` takes one node or any number. There is no `.children`.
- The value and settings are on the root. There is no public `SliderState`.
- A part finds its slider through context. Outside of one it panics, with a
  message that names the part, what it must be in, and the caller's line.
- A primitive never adds parts by itself. A part left out is just not there.
- For a completely different control, people use `div`s, events and context,
  which is all the primitives use.

### Components

```rust
use scenery_ui_components::{Button, ButtonSize, ButtonVariant, Slider};

Slider::new(bind(volume)).max(10.0).class(css::volume)
Button::new("Delete")
    .variant(ButtonVariant::Destructive)
    .size(ButtonSize::Small)
```

- A real type for each control, putting the primitives together.
- They have the primitive's settings, defined and documented once in a trait
  that both sliders implement, as `Styled` is, not copied.
- `.class`, handlers, `aria_*` and `set_disabled` on a component reach the
  primitive's root.
- A simple control is one type. Later controls that hold the user's content
  (dialog, menu) keep a few styled parts, as shadcn's do.

### Variants

A variant is a named look that the library ships. Inside, it picks one class,
and that class sets the control's own variables, so hover, focus and disabled
follow without rules for each variant:

```rust
match variant {
    ButtonVariant::Primary => None, // the base look
    ButtonVariant::Ghost => Some(css::ghost),
    // …
}
```

```css
.ghost { --button: transparent; --button-hover: var(--accent); }
```

- `ButtonVariant`: `Primary` (default), `Secondary`, `Outline`, `Ghost`,
  `Destructive`. `ButtonSize` has a default, `Small` and `Large`.
- The slider has no variants. Add them only where most applications need them.
- **An application's own variant is a class** that sets the same variables,
  `Button::new("Record").class(css::record)`, in a function if it is used
  often. An application that needs a set writes its own enum. The library's
  enums can't be added to, and don't need to be.
- shadcn's variants are used the same way, but added to by editing its source,
  which it copies into the project. Ours is a crate, so a class does that.

### Changing the look, from least to most

1. The theme's variables: `--primary`, `--radius`.
2. The control's: `--button`, `--slider-thumb-width`.
3. A class with rules for the control and its parts:
   `.volume::slider-thumb { .. }`. It is in no layer, so it beats ours.
4. The primitives, for another structure.

### Thumbs side by side

This is a look, with no prop and no class. The styled slider's own rule sets
it, and the class `side_by_side` goes:

```css
.slider { --slider-thumb-room: var(--slider-thumb-width, 16px); }
```

It only affects several thumbs. A vertical slider uses the thumb's height, and
the `joined-start` and `joined-end` corner rules move to `.slider`. An
application that wants thumbs to overlap sets it to `0px`. Behaviour never
depends on it: the slider asks where its thumbs are.

## What `scenery_ui` needs

**Context.** `reactive_graph` 0.2.14, which our signals are built on, has
`provide_context` and `use_context`: a value is kept in an `Owner` and found
from any owner below. Its `provide_context` needs `Send + Sync`, and our state
is `Rc`, so wrap it for one thread, as zgui's `provide_local_context` does.

**Building a part after its parent.** Rust builds `.child(SliderThumb::new())`
before the slider it goes in, so a part can't look anything up in `new` or in
an eager `into_element`. `Ui::build` already builds from the parent down, and
`show` and `each` are already built late (`ChildKind::Region`). What is missing
is a node whose description is made when it is mounted, and an owner for the
root to put context in, which its children are then built under. The design is
open. Prefer the smallest that:

- adds no marker node, unlike a region, and nothing to nodes that don't use it;
- works through `Ui::mount`, `mount_view`, `show` and `each`, including parts
  that a `show` adds later (`Owner::default()` takes the current owner as its
  parent; check that the owner is still right when a region reruns);
- frees the owner with its node;
- is public and documented, so an application's own controls can use it.

The lookup happens once for each part, when it is built. Dragging and drawing
must cost what they do now.

**Traps in finishing a part late:**

- The primitive's base class must be the node's *first*: between two sheets'
  layered rules, the class given later wins. That covers `.vertical` too,
  which is only known once the slider is found.
- What the user set on a part (`aria_label`, a handler, a style) must not be
  replaced by the primitive's defaults added at mount.
- A thumb's number has to be right when thumbs come and go, not only count up.

## Files

```text
scenery_ui_primitives/src/        scenery_ui_components/src/
  lib.rs                            lib.rs
  button.rs                         theme.css
  slider/                           button/  mod.rs  button.css
    mod.rs    root and settings     slider/  mod.rs  slider.css
    parts.rs  track, thumb, ..
    input.rs  keys and pointer
    place.rs  geometry
    value.rs  numbers and steps
    slider.css
```

`input.rs`, `place.rs` and `value.rs` are sound: keep what they do.
`controls.rs` goes.

## Libraries to follow

Read the source before designing a part. zgui is for reading only: don't
build it.

| Library | For | Where |
| --- | --- | --- |
| Bits UI | the primitives: which parts, their names, context | [slider](https://bits-ui.com/docs/components/slider), [source](https://github.com/huntabyte/bits-ui) |
| shadcn-svelte | the components: how they put Bits UI's parts together; `variant` and `size` | [slider](https://www.shadcn-svelte.com/docs/components/slider), [source](https://github.com/huntabyte/shadcn-svelte) |
| GPUI Kit | both layers in Rust: a type for each part, `.child` | [slider](https://gpui-kit.com/base/primitives/slider/), [source](https://github.com/longbridge/gpui-kit), `crates/base/src/slider.rs` and `crates/component/src/slider.rs` |
| zgui | context in Rust | `../zgui/crates/zgui-ui/src/{tabs,dialog,select}` |
| Leptos | names for context | [context](https://book.leptos.dev/15_global_state.html) |

GPUI Kit passes an `Entity<SliderState>` to every part. We chose context
instead, so that the settings stay on the slider and no state type is public.

Names come from CSS and HTML first, then Bits UI, then our own.

## To settle while building

Ask with real code before building these:

- **Ticks, their labels, segments and thumb labels** as types. Now they come
  from settings on the slider (`ticks`, `thumb_label`). A tick could take its
  own value instead, `SliderTick::new(5.0).child("5")`.
- **`SliderFill` with several thumbs.** Now there is none, only segments. Bits
  UI's `Range` goes from the first thumb to the last.
- **The public names** in `scenery_ui` for building late.
- **An icon-only button:** another size, as shadcn has it, or its own setting.

## Order

1. **Finish the change in the working tree** ("Ask whether a slider's thumbs
   overlap, not how they are styled"): its slider tests pass, but the full
   checks were stopped before they ended. Check and commit it on its own.
2. **`scenery_ui`:** context and building late, with tests. Measure what it
   costs existing programs with `scripts/callgrind/ab.sh`.
3. **Primitives:** button and slider as parts. Port every slider test, and add
   ones for a part outside a slider, parts in `show`, a part left out, and the
   traps above.
4. **Components:** button and slider, then the gallery and its tests. Include a
   slider with a look of its own made from the primitives, to show that they
   are useful alone.
5. **Docs:** scenery-ui.md, with the measurements.
6. **Stop,** and say how to run the gallery. After that, in the same shape:
   toggle (with `:checked`), icon, label and separator, which end step 10a.

Menus and select (10b), the colour picker (10c) and number fields (10d) come
later. They will use the same context, so read their sections in scenery-ui.md
before settling it, but don't build them.
