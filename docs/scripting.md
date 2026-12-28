# Expressions and scripting

Status: plan, 2026-12-20. Nothing here is implemented. Code marked
*proposed* shows intended syntax, not an existing API; sizes are estimates.

## Goal

Write a scene in a script, save the file and see the open window update,
with no Rust build. A script runs once per change and only describes the
scene; Rust plays it, so no frame calls into the script.

Rhai is the first language. Nothing but its own crate may know about it, so
that JavaScript/TypeScript, Python or Lua can be added as a crate each. The
expression layer also stands alone, for a node editor and for native Rust.

Not in this plan: browsers and WebAssembly, scene documents, the node
editor, an in-app text editor, sound, and reloading Rust code.

## Crates

```text
scenery_expr            expressions, graphs and their evaluator
     ↑
scenery_motiongfx       feature `expr`: an expression drives a property
     ↑
scenery_script          the scripting API, described once for every language
     ↑
scenery_script_rhai     Rhai: conversions, operators, closures, errors
```

- `scenery_expr` depends on no Scenery crate. A node editor needs only it.
- `expr` is off by default. Off, `scenery_expr` isn't built. On but unused,
  it should cost nothing per frame, as an expression is one more binding
  source; step 2 measures that.
- `scenery_player` depends on none of these. It gains a way to replace the
  movie it plays, whoever made the new one.

## Expressions

### Three forms

| Form | Used by | Is |
| --- | --- | --- |
| `Expr` | Rust and scripts | An immutable value, `Arc` nodes pointing at their operands. Needs no arena or scene, like `Animation` |
| `Graph` | Files and the node editor | A list of nodes with stable IDs and named operations |
| `Program` | Sampling | The checked, flattened instructions an expression or graph compiles to |

Types are a fixed set: number (`f64`), bool, 2D vector, colour and text.
They are plain Rust types, so the crate needs no geometry dependency; the
adapter converts them. Editor-only data, such as where a node is drawn,
stays out of `Graph`.

`Graph` can wait until something saves or edits one. The prototype builds
`Expr` and `Program`, with operation names that can be stored later.

### Inputs

A leaf names an input by an opaque ID, and the adapter connects the ID to a
signal, property or time. A signal can therefore *be* an expression, which
removes any separate recording step:

```rust
// Proposed, in Rhai. Both give the same expression.
radius * SCALE
radius.map(|r| r * SCALE)
```

`map` calls its closure once with the expression itself. Expressions may
read several signals, which covers `computed!`.

### What can't be recorded

A calculation that needs an answer while the script runs:

- `if`, `&&` and `||` on an animated value: use `select(condition, a, b)`,
  `and(a, b)` and `or(a, b)`.
- A loop whose length depends on an animated value.
- Turning an animated value into a string: use `fmt("r = {:.2}", r)`.

Each must be an error naming the replacement, never a silently frozen value.

### Evaluation

- Compiling checks types once, works out constants, merges repeated
  operations and drops unused ones.
- Sampling runs a flat list, reading and writing numbered slots: no hashing,
  and no allocation except for text results.
- The binding system already reruns only what reads a changed input.
- An expression used in two places is worked out in both at first. Sharing
  one result, as `Computed` does, waits for a measured need.
- Running one program over many objects an operation at a time is the next
  step for large scenes. Keep instructions free of per-object data so it
  stays possible. Compiling to native or GPU code is not planned.

## The scripting API

### Described once

Each function is an entry in one list: name, parameters and their types,
result, documentation and the Rust function that does the work.

```rust
// Proposed.
api.function("circle")
    .doc("A circle of the given radius.")
    .param("radius", Type::Number)
    .returns(Type::Object)
    .call(|cx, args| cx.object(Kind::Circle).set("radius", args.next()?));
```

A language crate walks the list and registers every entry, so a new
function needs no change in any language crate. The list is also what
declaration files for editors (`.d.ts`, `.pyi`, Rhai definitions) are
generated from later.

- **`Value`** is what crosses the boundary: nothing, number, bool, text,
  list, expression, object, animation, duration, ease or callback.
- **Every operation has a plain function form**, such as `mul(a, b)` and
  `gt(a, b)`. Operators are a convenience of languages that can overload
  them; JavaScript can't, and Lua turns comparisons into booleans.
- **Points are lists**, `[x, y]`, which every language can write.
- **Objects stay data until added:** a kind and its properties. Scripts
  need values they can copy, and the same data suits documents later.
- **Misuse returns an error.** Builders that panic with `#[track_caller]`
  must be checked before they are called: a script typo can't end the app.

### Animations and their timing

Typed animation timing is [parked](animation-typestate.md), and may be
adopted later. These keep scripting independent of that:

- **One animation type.** `Value` holds a plain `Animation`, with no separate
  kinds for timed and untimed ones. Mixed lists need no conversion.
- **One module makes animations.** Every call to `over`, `ease`, `spring`,
  `back`, `chain`, `all`, `flow`, `wait` and `compile` goes through it, so a
  change to the Rust API reaches nothing else in `scenery_script`.
- **Timing rules return errors.** `wait(s(1)).over(s(2))` panics in Rust; in a
  script it is an error at the script's line. `scenery_motiongfx` gets
  checked forms of `over`, `ease` and `spring`, and the ones authors call panic
  on their errors with today's messages, so each rule is written once.
- **A second `.over` replaces the first,** as in Rust, so a script function can
  return an animation with timing its caller changes.

`set_timing` and `TimingError` on the branch `prototype/typed-timing` are a
starting point for the checked forms. Leave its types and `Stage` behind.

### What a language crate does

1. Converts values both ways.
2. Registers the list, with operators where the language allows them.
3. Calls the language's closures when the API asks.
4. Reports errors with the script's file, line and column.

### Keeping languages equal

- A test calls the API through `Value` with no language at all, so the
  neutral layer can't come to rely on Rhai.
- Each language runs the same set of scenes, which must sample and paint
  identically.
- A new kind of value needs work in every language crate. A new function
  doesn't.

## Rhai

Checked with Rhai 1.27.0 in a throwaway crate, 2026-12-20:

| Question | Result |
| --- | --- |
| Can operators build expressions? | Yes, for numbers on either side |
| Can comparisons? | Yes: `r > 3.0` and `r == 3` can return an expression |
| Does Fast Operators Mode interfere? | No, with it on or off |
| Can Rust call `\|r\| r * SCALE` at once? | Yes, and it captures constants around it |
| `if r > 3.0`, `&&` | An error: "expecting bool". Add the hint to use `select` |
| `` `r = ${r}` `` | **Silently gives fixed text**, even if `to_string` returns an error. `to_string` must record the misuse, and the run fail at the end |
| `Circle::new(..)` | Impossible: `new` is reserved, so `circle(..)` |
| `ease::cubic::ease_in_out` | Works, as nested modules |
| Integers | Not converted: `signal(3)` finds no `f64` function. Register both |
| A constant used in a script's `fn` | Not visible: pass it in. Closures do see it |
| Error positions | The outermost is the `.map(..)` call; show the innermost |

Use Rhai's `sync` feature, so scripts run on a worker thread.

`radius_area.rs` in a script (*proposed*):

```rust
const SCALE = 100.0;
const RED = rgb(225, 50, 56);
const INK = rgb(36, 36, 36);

let scene = scene();
let radius = signal(3.0);
let area = PI() * radius * radius;
let style = text_style().font_size(32.0).align("center").tabular_numbers(true);

scene.add(circle(radius * SCALE).fill(RED));
scene.add(
    line([0.0, 0.0], [radius * SCALE, 0.0])
        .line_dash([20.0, 20.0])
        .start_tip(rounded_triangle(24.0, PI() / 3.0, 2.0))
        .end_tip(rounded_triangle(24.0, PI() / 3.0, 2.0))
        .end_offset(8.0)
        .stroke(INK, 8.0)
);
scene.add(
    text(fmt("r = {:.2}", radius))
        .style(style)
        .position([radius * SCALE / 2.0, -20.0])
        .fill(INK)
);
scene.add(
    text(fmt("A = {:.2}", area))
        .style(style)
        .position([0.0, -radius * SCALE - 20.0])
        .fill(RED)
);

scene.defaults(s(2), ease::cubic::ease_in_out);
scene.compile([radius.to(4.0), wait(ms(100)), radius.to(3.0), wait(s(1))])
```

## Live reload

1. A worker thread checks the script's contents a few times a second.
   Polling one file needs no dependency and copes with editors that save by
   replacing it.
2. On a change it runs the script in a fresh engine and compiles a new
   `CompiledScene`, which is `Send` (checked).
3. It hands the scene to the window and wakes it, since a paused window
   draws nothing.
4. The window swaps it in at its next frame. Time and play state are kept,
   and time is clamped to the new duration.
5. If anything fails, the old scene keeps playing and the error is printed
   with its line. Showing it in the window comes later.

If the first run fails there is nothing to show: print the error and keep
watching, then open the window once the script works.

The player needs: an event that wakes it, a movie it can replace, and
`Playback` accepting a new duration (today fixed when it is made). Ping-pong
and `LoopFrom` need care, as their position depends on the duration.

A script that never ends would stall reloading, though not the window, so
Rhai's operation limit is set.

## Errors in compiled animations

`AnimationError` holds a `&'static Location`, which can only be Rust source.
For a script every one would point into `scenery_script`. Worse, overlap
errors are merged when their locations match, so separate mistakes would be
reported as one.

Replace it with an origin that is either a Rust location or a script
position, carried the same way. This changes a public type and `Timing`'s
size, so it is its own commit, with compile cost measured. The prototype can
run before it, as `radius_area` has no such errors, but the API shouldn't
grow before it.

## Steps

Each is its own commit, or a few, and useful before the next.

| Step | Adds | Done when | Lines |
| --- | --- | --- | --- |
| 1 | `scenery_expr`: types, `Expr`, Rust operators, `Program`. Operations: add, sub, mul, div, neg, vector, format, compare, select, lerp, sin, cos | Tests cover every operation, type errors, and simplifying giving the same values | 600–800 |
| 2 | `expr` in `scenery_motiongfx`: inputs read signals and properties; `Expr` accepted by builders | `radius_area` built with expressions paints the same display lists as the closure version, forwards and backwards. Callgrind: scenes without expressions unchanged; cost against closures recorded | 150–200 |
| 3a | Checked forms of `over`, `ease` and `spring` in `scenery_motiongfx`, returning a typed error | Every rule is tested both ways: the error, and the same panic message at the caller's line as before. `Animation` is still 48 bytes | about 100 |
| 3b | `scenery_script`: `Value`, the function list, circle, line and text, signals, `chain`/`all`/`flow`/`wait`, `.to`/`.over`/`.ease` | `radius_area` built through `Value` alone, with no language; `wait(..).over(..)` is an error, not a panic | 400–500 |
| 4 | `scenery_script_rhai` | `radius_area.rhai` paints the same as the native example; each "can't be recorded" case is an error with its line | 250–300 |
| 5 | Live reload, and an example that opens a script | Tests cover swapping to shorter and longer scenes, playing and paused, and a broken script keeping the old scene. The window checked by hand. Save-to-picture time recorded | 200–300 |

Steps 1 and 2 are worth having without scripting. Step 2 is the first real
test of the design: if expressions need changes to how bindings work,
rethink them before step 3.

## After the prototype

1. Script positions in animation errors.
2. A second language, before the API grows. JavaScript is the strictest test
   of the neutral layer, as it has no operator overloading, and leads to
   TypeScript.
3. The rest of the canvas. Measure how much the field lists in
   [fields.rs](../crates/scenery_motiongfx/src/canvas/fields.rs) can
   generate before writing entries by hand.
4. Declaration files for editors.
5. Simulations: `scene.simulate` runs while compiling, so a script's step
   function would cost time on reload and nothing per frame.
6. `Graph`, its file format and the node editor. Compare
   [motiongfx_scene](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx_scene/README.md)
   first for saving whole scenes.

## Open questions

- Where the evaluator keeps its slots, since a binding reads through
  `&self`: a small array on the stack with a fallback, or shared scratch.
- Whether expressions should be usable as animation targets, as
  `.to(radius * 2.0)`. What would that mean: the value when the change
  starts, or following it?
- How much reload time goes on loading fonts, which each new `World` does on
  its first text. If it shows, share them between reloads.
