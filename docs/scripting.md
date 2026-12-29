# Expressions and scripting

Status, 2026-12-29: a script can describe a scene that plays without it, and
an open window shows it anew each time the file is saved (steps 1 to 5
[below](#steps)). Code marked *proposed* shows intended syntax, not an
existing API.

## Goal

Write a scene in a script, save the file and see the open window update,
with no Rust build. A script runs once per change and only describes the
scene; Rust plays it, so no frame calls into the script.

Rhai is the first language. Nothing but its own crate may know about it, so
that JavaScript/TypeScript, Python or Lua can be added as a crate each. The
expression layer also stands alone, for a node editor and for native Rust.

Not in this plan: browsers and WebAssembly, scene documents, the node
editor, sound, and reloading Rust code. An editor for scripts is planned in
[scenery-editor.md](scenery-editor.md).

## Crates

```text
scenery_expr            expressions and their evaluator
     ↑
scenery_motiongfx       feature `expr`: an expression drives a property
     ↑
scenery_script          the scripting API, described once for every language
     ↑
scenery_script_rhai     Rhai: conversions, operators, closures, errors
```

- `scenery_expr` depends on no Scenery crate. A node editor needs only it.
- `expr` is off by default. Off, `scenery_expr` isn't built. An expression
  is one more binding source, so a scene without any costs the same per frame
  either way; see [Measurements](#measurements).
- `scenery_player` depends on none of these. `NextMovie` replaces the movie it
  plays, whoever made the new one.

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

Only `Expr` and `Program` exist. `Graph` can wait until something saves or
edits one.

A mistake, such as adding a colour to a number, is kept in the `Expr` and
found when it is asked for its type or compiled, so operators need no
`Result`.

### Inputs

A leaf names an input by an opaque ID and may carry its source, which only
the adapter that made it can read: `scenery_motiongfx` keeps the signal or
property there, so expressions need no list of signals beside them. A signal
can therefore *be* an expression, which removes any separate recording step:

```rust
// In Rhai. Both give the same expression.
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

Each is an error naming the replacement, never a silently frozen value. The
messages are `Unrecorded` in `scenery_script`, so every language gives the
same; finding the mistake is each language's own work.

### Evaluation

- Compiling checks types once, works out constants, merges repeated
  operations and drops unused ones.
- Sampling runs a flat list, reading and writing numbered slots: no hashing,
  and no allocation except for text results. Slots are on the stack, or in a
  `Vec` for a program that needs more than 128.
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
Function::new(
    "circle",
    "A circle, centred on its position.",
    &[("radius", NUMBER)],
    Object(ObjectType::Circle),
    |_, args| {
        let radius = args.input()?;
        Ok(new(Kind::Circle { radius }))
    },
),
```

A language crate walks the list and registers every entry, so a new
function needs no change in any language crate. The list is also what
[definition files for editors](#definitions-for-editors) are made from.

- **`Value`** is what crosses the boundary: nothing, number, bool, text,
  list, expression, object, animation, duration, ease, spring or callback.
- **Every operation has a plain function form**, such as `mul(a, b)` and
  `gt(a, b)`. Operators are a convenience of languages that can overload
  them; JavaScript can't, and Lua turns comparisons into booleans.
- **Points are lists**, `[x, y]`, which every language can write.
- **A function has one meaning by name**, as not every language tells
  functions apart by their arguments. `add` is the exception: `scene.add(..)`
  and `add(a, b)`. So `wait(duration)` is only a pause: Rust's
  `animation.wait(duration)` is written `chain([animation, wait(duration)])`.
- **Calculating with fixed values gives fixed values**, so a script can loop
  over or index by the result.
- **Objects stay data until added:** a kind and its properties. Scripts
  need values they can copy, and the same data suits documents later.
- **`scene.add` takes an object or a list of them** and gives back the same.
  An object is the same one before and after, so one named first can be
  animated once `scene.add([sun, moon])` has run. An added object can't be set
  again.
- **Its properties are animated directly,** as `dot.radius.to(5)`: an
  ordinary change of that property, with no signal or binding. Reading one
  also gives an expression, so other objects can follow `dot.radius * 2`. Use
  a signal for a value that belongs to no object. `property(dot, "radius")`
  is the plain function form.
- **Part of a point is `.x` or `.y`,** as `dot.position.y.to(5)`, where Rust
  has `position_y()`. Every point has them to follow; only those of an
  object's property can be animated on their own, not a signal's.
- **Springs are written as in Rust:** `Spring::timed(ms(500)).bounce(0.4)`,
  `Spring::physical(170)` or `presets::SNAPPY`. `Function::module` says which
  module a function is in; its name is still used by no other function. A
  setting is checked where it is written, not in `compile`. The rest
  tolerances and `TimedSpring::duration` are left out until a script needs
  them.
- **No callback runs per frame.** `map` calls its function once, to record
  it. Running script code on each frame would be slower than an expression,
  and a function that remembers anything would break seeking.
- **Misuse returns an error.** Builders that panic with `#[track_caller]`
  are checked before they are called: a script typo can't end the app.
- **One scene a script**, compiled last.

### Definitions for editors

The list says exactly what each function takes and gives:

- **Each type of object is its own type**, `ObjectType`, with the functions
  that set it and a table of the properties it has. The same table reads the
  properties, so an editor can't be told of one that doesn't exist.
- **A function with several uses lists each**, in `Function::signatures`:
  `add` gives a number for two numbers, and a circle for a scene and a circle.
  A test calls every one and checks what it gives.

[scenery.d.rhai](../crates/scenery_script_rhai/definitions/scenery.d.rhai) is
made from it, by a test that fails once the file is out of date. Another
language needs only its own way of writing the same entries.

**A plain name is a plain value, and what follows it says what more it can
be**, for a number, point, colour, string or bool:

| Type | What it is | `scenery_script::Type` |
| --- | --- | --- |
| `Number` | Just a number: what `signal` starts at and `to` ends at | `Fixed` |
| `NumberSignal` | What `signal(3)` gives | `Signal` |
| `NumberProperty` | What `dot.radius` gives | `Property` |
| `NumberExpr` | Any of them, or a calculation from them, as in Rust | `Expr` |

Only signals and properties have `to`, so an editor doesn't offer
`(dot.radius * 2).to(4)`. A language with generic types would write
`Signal<number>`. The names are for editors: at run time `Value` holds every
expression alike, and each function checks what it is given.

What a calculation gives is listed as a `NumberExpr` even if everything in it
is plain, so `cos(1).` leaves out `signal`.

**Rhai's file lists operators, not the functions that do the same.** `lt(a, b)`
runs in Rhai, but an editor underlines it: `a < b` is how it is written. A
language that can't overload operators would list the functions.

With the file in the folder an editor has open,
[Rhai's language server](https://github.com/rhaiscript/lsp) underlines unknown
names and shows docs. The released server stops there. These need the changes
on our branch of it, `rhai-lsp-program`, which are written to be offered
upstream one by one:

- After a dot it suggests only what the value has, and everything where the
  type isn't known.
- It shows the version of a function being called, from the arguments' types.
- It understands a choice of types, such as `int | float`.
- It resolves `global::POP`, which is how a function reads the script's
  constants. On a branch of its own for upstream, `resolve-global-constants`.
- Hovering a module's name, as `Spring::`, shows its description. Likewise,
  `hover-modules`.

Where a type isn't known: the parameters of a script's own functions, what a
loop runs over, what `map` gives, and an item of a list filled with `push`. A
wrong method or argument isn't underlined; running the script reports it.

Still to fix on that branch:

- **Hovering a method shows nothing where the type before its dot isn't
  known**, as for `.spring` in `fn hop(dot) { dot.radius.to(3).spring(..) }`.
  It could show the functions of that name.
- **Hovering a map's field shows nothing**, as `pop` in `SPRINGS.pop`.

### Animations and their timing

Typed animation timing is [parked](animation-typestate.md), and may be
adopted later. These keep scripting independent of that:

- **One animation type.** `Value` holds a plain `Animation`, with no separate
  kinds for timed and untimed ones. Mixed lists need no conversion.
- **One module makes animations**,
  [animation.rs](../crates/scenery_script/src/animation.rs). Every call to
  `over`, `spring`, `interrupt`, `back`, `chain`, `compile` and the rest goes
  through it, so a change to the Rust API reaches nothing else in
  `scenery_script`. It also limits how many animations nest or repeat inside
  one another, as a short loop could otherwise use all the memory.
- **Timing rules return errors.** `wait(s(1)).over(s(2))` panics in Rust; in a
  script it is an error at the script's line. `scenery_motiongfx` has
  `try_over`, `try_ease` and `try_spring`, which return a `TimingError`; the
  ones authors call panic with its message, so each rule is written once.
- **Timing that does nothing is a warning.** A group's `.over` and `.ease` are
  for the changes inside that set none, so on a group of springs they are
  ignored. `scenery_script` finds these as a script runs and calls
  `Language::warn`; the language adds the place and keeps one for each, and
  drops it if the same line was useful in another call (`Language::fine`), as a
  function may be given springs once and plain changes next. They
  aren't errors, as the scene is still right and swapping an ease for a spring
  shouldn't stop a live preview.
- **A second `.over` replaces the first,** as in Rust, so a script function can
  return an animation with timing its caller changes.

### What a language crate does

1. Converts values both ways.
2. Registers the list, with operators where the language allows them.
3. Calls the language's closures when the API asks.
4. Reports errors and warnings with the script's file, line and column.

### Keeping languages equal

- A test calls the API through `Value` with no language at all, so the
  neutral layer can't come to rely on Rhai.
- Each language runs the same set of scenes, which must sample and paint
  identically.
- A new kind of value needs work in every language crate. A new function
  doesn't.

## Rhai

`run(file, source)` in
[scenery_script_rhai](../crates/scenery_script_rhai/README.md) gives the
compiled scene or a `ScriptError` with the file, line and column.
[radius_area.rhai](../examples/scenery_examples/examples/radius_area.rhai):

```rust
// Motion Canvas's radius/area signal example, as `radius_area.rs`.
// Only radius is animated: what is calculated from it follows it.

const SCALE = 100;
const RED = rgb(225, 50, 56);
const INK = rgb(36, 36, 36);

let scene = scene();
let radius = signal(3);
let area = PI() * radius * radius;
// Tabular figures keep changing digits from jittering their neighbours.
let label = text_style().font_size(32).align("center").tabular_numbers(true);

scene.add(circle(radius * SCALE).fill(RED));

let tip = rounded_triangle(24, PI() / 3, 2);
scene.add(
    line([0, 0], [radius * SCALE, 0])
        .line_dash([20, 20])
        .start_tip(tip)
        .end_tip(tip)
        .end_offset(8)
        .stroke(INK, 8)
);

// Labels are top-anchored with a 20px inset. Negative y moves downward.
scene.add(
    text(fmt("r = {:.2}", radius))
        .style(label)
        .position([radius * SCALE / 2, -20])
        .fill(INK)
);
scene.add(
    text(fmt("A = {:.2}", area))
        .style(label)
        .position([0, -radius * SCALE - 20])
        .fill(RED)
);

// Motion Canvas's default signal tween easing is cubic in/out.
scene.defaults(s(2), ease::cubic::ease_in_out);
scene.compile([radius.to(4), wait(ms(100)), radius.to(3), wait(s(1))]);
```

What Rhai 1.27 does, and what follows from it:

| Rhai | So |
| --- | --- |
| Operators and comparisons can return an expression | They do, with an expression on either side |
| `if`, `&&`, `!`, a range and an index need a bool or whole number | The error is replaced by one naming `select`, `and`, `or` |
| `` `${r}` ``, `"r = " + r` and `print(r)` give fixed text, even if `to_string` returns an error | `to_string` notes the mistake, and the run fails at the end |
| `filter`, `some`, `sort`, `contains`, `in`, `dedup` and `==` on lists take any answer but `true` for `false` | A comparison dropped without reaching the API is an error at its line. One left in an unused variable at the end isn't |
| `switch` quietly takes its default | Disabled |
| `==` on an unknown type is always `false` | Comparing colours is an error |
| `new` is reserved | `circle(..)`, not `Circle::new(..)` |
| Whole numbers aren't converted | The API takes both. `3 / 2` stays 1, as in Rust |
| Lines can nest half as deep in debug builds | The same limit is set in both |
| A script's `fn` doesn't see constants; closures do | Pass them in |
| Errors have the position of every call around them | The innermost is shown |
| The optimiser drops an `if` with an empty body, and the mistake in it | Off |

### Scripts that never end

A loop without a `break` is an everyday mistake, so a script is stopped after
a million operations or 10 seconds. Drawing 20,000 circles takes about 0.2 s
and fits. The other limits are for mistakes that grow something first:

- A calculation can have 1,000 steps inside one another. Each object that
  follows it keeps its own copy, so `a = a + r` in a loop would take time by
  the square of its length.
- A list or map can hold 5,000 values, and a text 100,000 bytes.
- Rhai drops nested closures by recursion and doesn't limit how deep they
  nest. The deepest script found that a million operations allow needs about
  150 MB of stack, so scripts run on their own thread with 512 MB, of which
  only what is reached is used. This comes from trying to break it, not from
  a scene anyone would write.
- `curry` copies without counting, so it is disabled. `sleep`, `eval`,
  `to_json` and `import` are too: they wait, hide a mistake's line, freeze
  values or read files.

## Live reload

This is to move from the player to [the editor](scenery-editor.md) once there
is one. It is built in three parts, none of which knows about scripts:

| Part | Where | Does |
| --- | --- | --- |
| `Watcher` | `scenery_watch` | Sleeps until a file changes. Stylesheets' hot reload had this and now shares it |
| `NextMovie` | `scenery_player` | Replaces the movie of an open window, from any thread |
| `Window::run_file(file, load)` | `scenery`, feature `hot-reload` | Joins them: `load` makes a scene of the file's text |

`load` takes the file's name and text and returns a `CompiledScene` or any
error that can be printed, which is what a language crate's `run` is. So the
whole of a live Rhai window is:

```rust
Window::new("Live script", (1280.0, 1000.0))
    .run_file("scene.rhai", scenery_script_rhai::run)
```

1. The system tells of a change, so nothing runs until there is one. The file
   is read once it has been left alone for 50 ms, as saving can be several
   writes. Text that is the same as before is not loaded again.
2. `load` runs on the watching thread. The window plays on, and a file saved
   meanwhile is read after.
3. The scene is handed to the window, which is woken through a
   `std::task::Waker` (`App::set_waker`), since a paused window draws nothing.
4. The window swaps it in at its next frame. Time, play state and the
   timeline's zoom are kept; a time past the new end goes to it. Ping-pong
   keeps its direction. A `LoopFrom` that starts after the end loops all of
   the scene, until one is long enough.
5. If anything fails, the old scene keeps playing and the error is printed
   with its line. Showing it in the window comes later.

If the first run fails there is nothing to show: the error is printed, and the
window opens once the script works. A scene with no animation yet is a still,
shown for a second.

What isn't read from one file uses the parts: an editor calls
`run_live(scene, &next)` and `next.set(scene)`; a language whose files import
others gives them all to a `Watcher`. The window's size and title are the
program's and stay.

A script that never ends would stall reloading, though not the window, so
scripts [are stopped](#scripts-that-never-end).

## Fonts and other files

**Status (2026-12-30): a plan, nothing built.** It is step 12 of
[the editor's](scenery-editor.md#steps). Names marked *proposed* don't exist.

Today a script can set `font_size` but not a font, and can't read files.

### As an author writes it

It works as in Rust: a font file is added, and text names its family.

```rust
// Proposed.
let inter = scene.load_font("fonts/Inter-Regular.ttf");
scene.load_font("fonts/Inter-Bold.ttf");

scene.font_family(inter);                         // all of the scene's text
let code = text_style().font_family("monospace"); // or a style's
let title = text("Hello").font_weight(700);       // or one text's
let both = text("Hi").font_family([inter, "Fira Sans"]); // with a fallback
```

| | Rust | Script |
| --- | --- | --- |
| Add a file to every scene | `fonts::register(bytes)` | None: that is the application's |
| Add a file to one scene | `scene.register_font(bytes)` *proposed* | `scene.load_font(path)` *proposed* |
| The scene's font | `scene.font_family(..)` | The same, *proposed* |
| A text's, or a style's | `font_family`, `font_weight`, `font_style` | The same, *proposed* |

- **`load_font` gives the family's name,** as text. So it needs no new kind of
  `Value`, and an author can also write the name. A bold or italic file adds
  to its family, as in Rust.
- **`font_weight` can be animated,** as in Rust. A font with fixed weights jumps
  between them; a variable font is smooth.
- **A family that isn't there is an error** at the script's line, found when
  the text is added. In Rust it is a warning, printed only by debug builds,
  which nobody using the editor would see. A list needs only one that is there.
- **The computer's fonts aren't offered,** as a script would then look different
  elsewhere. An application can still turn them on with
  `fonts::use_system_fonts`.

### What there is already

A scene's world has a `FontSystem` of its own. It starts with the application's
fonts, and `World::fonts_mut().register_font(bytes)` adds one to that world
only. So one script's fonts never reach another, or the editor's own text, and
none has to be removed: the next run makes a new world. Missing are:

- **A method on `Scene`** that adds a font and gives its family.
- **Sharing a file between runs.** `register_font` makes a new `Blob` each time,
  and glyphs are cached by the blob's id
  ([glyph.rs](../crates/scenery_atlas/src/glyph.rs)). With a run at each pause in
  typing, every glyph would be drawn again and the old ones kept for nothing.
  So a file is read into one `Blob`, and each run is given that.

### Where files come from

A script names a file, and the application finds it. `scenery_script` has a
small trait, *proposed*, so every language gets it by being given one:

```rust
/// Finds the files a script names.
pub trait Files: Send + Sync {
    /// The contents of `path`, which is relative to the project's folder.
    fn read(&self, path: &str) -> Result<Blob<u8>, FileError>;
}
```

| Made for | Reads |
| --- | --- |
| Nothing given, as `run(file, source)` now | Nothing: `load_font` is an error that says so |
| The editor | The open folder, keeping what it read until that changes |
| An exported program | What was packed into it |
| Tests | A map in memory |

- **Only inside the project's folder.** `..`, absolute paths and links that lead
  out are errors. Scripts are shared, and shouldn't be able to read the rest of
  a computer. There is no function to read any file, or to list a folder.
- **Paths have `/` on every system.** Case has to match on Windows too, or the
  script would fail on Linux.
- **What a run asked for is kept,** files not found included. That is the list
  to watch, and the list to pack into an export.
- **Files over a size are refused,** as scripts' other mistakes are. Large
  fonts, for Chinese say, are about 20 MB.
- **Images, SVGs and sounds use the same trait** when scripts get them, as
  `load_image(path)`. Only fonts are part of this step.

### Reloading them

A changed font runs the script again, as a changed script does. There is no
second way for fonts to change in a scene that plays: compiling can measure
text, so positions could be left over from the old font.

1. After each run, the editor watches the files it asked for, with the
   `Watcher` there is. A font that was missing loads once it is put there.
2. When one changes, only that file is read again, and the script runs.
3. The new scene replaces the old at the same time, still playing or paused. If
   the font can't be read, the old scene stays and the error is listed.

### In the editor

- **Its own fonts are its interface's only.** The code's monospaced font is added
  with `ui.fonts_mut()`, not `fonts::register`. The first font registered is also
  what scenes use when they name none, so scripts would look different in the
  editor than when exported.
- **Errors are at the `load_font` line,** underlined and listed as others are.
- **Later:** suggesting the project's files inside `load_font("")`, and
  families inside `font_family("")`.
- **Exporting a program copies its fonts,** and some licences don't allow that.
  The export says which fonts it packs.

### Not chosen

| | Because |
| --- | --- |
| Loading every font in a `fonts/` folder | Nothing in the script says where its font is from, and unused ones are loaded and exported |
| Listing fonts in `scenery.toml` | A script couldn't be understood, or shared, by itself |
| A font object rather than a name | Every language crate would need it, and Rust has no such thing |
| Adding scripts' fonts with `fonts::register` | They would stay for every later scene |

### To check when building it

- A scene's font with the same family and weight as one of the application's,
  such as its own Fira Sans: the scene's has to win.
- How much a run slows with a 20 MB font. The world parses each file again.
- That glyphs of a font that was replaced are let go.

## Errors in compiled animations

`AnimationError` holds a `&'static Location`, which can only be Rust source.
For a script every one would point into `scenery_script`. Worse, overlap
errors are merged when their locations match, so separate mistakes are
reported as one. For now a script gets one message for them all, at the line
of its `compile`, saying to use `chain`.

Replace it with an origin that is either a Rust location or a script
position, carried the same way. This changes a public type and `Timing`'s
size, so it is its own commit, with compile cost measured. The API shouldn't
grow before it.

## Steps

| Step | Adds | Lines, without tests |
| --- | --- | --- |
| 1 | `scenery_expr` | 1,350 |
| 2 | `expr` in `scenery_motiongfx`: signals and properties as inputs, `Expr` accepted by builders | 400 |
| 3a | `try_over`, `try_ease`, `try_spring` and `TimingError` | 75 |
| 3b | `scenery_script`: `Value`, the function list; circle, line and text, signals, timing | 2,190 |
| 4 | `scenery_script_rhai` | 635 |
| 5 | Live reload, and the `live_script` example | 700, a third of them the watcher |

The first four came to nearly three times the estimates.

Step 2 was the test of the design. Bindings work as before: an expression
reads its inputs through the same `Input::Reader` a closure does. The only
change is a new kind of `BindingError`.

`radius_area` made with expressions, through `Value` with no language, and in
Rhai paints the same display lists as the Rust example, forwards and jumping
back. Numbers are compared to a millionth, as `PI / 3.0` and `FRAC_PI_3` differ
in their last bit in any language.

### Measurements

Reading the script, running it, and compiling its expressions and timeline
happen once. Each frame runs only Rust: the instructions of the expressions
whose inputs changed, then what any scene does.

Callgrind, 2026-12-29, 1,000 objects following one signal, 242 samples.
Instructions:

| | Closures | Expressions | |
| --- | --- | --- | --- |
| Sample, a number `r * 100` | 69.1M | 123.4M | 1.79× |
| Sample, a point | 75.1M | 183.4M | 2.44× |
| Sample, a label | 377.5M | 442.8M | 1.17× |
| Set up, a number | 10.6M | 20.2M | 1.92× |
| Set up, a point | 12.0M | 52.6M | 4.39× |
| Set up, a label | 12.5M | 31.4M | 2.51× |

That is 225 to 450 more instructions for an object in a frame. The harness is
`scripts/callgrind/expr`.

Scenes without expressions cost the same as before, per frame and to compile,
with the feature on or off. Two of the harness's setup counts vary with things
that don't concern expressions: by up to 1% between runs, as hash maps are
seeded at random, and by 5% for a text's 1,000 letters between builds, as
MotionGfx sorts by `TypeId`, whose order depends on the build.

Running `radius_area.rhai`, from its text to a compiled scene, takes about
1 ms (optimised with debug information). From writing the file to its new
display list takes about 62 ms: 50 ms waiting for the file to be left alone,
about 11 ms for the system to tell of it and for the timers, 0.9 ms to run and
compile, and 0.15 ms for the first sample, fonts included, and painting. The
window then waits for the display's next frame.

## After the prototype

1. Script positions in animation errors.
2. A second language, before the API grows. JavaScript is the strictest test
   of the neutral layer, as it has no operator overloading, and leads to
   TypeScript.
3. The rest of the canvas. Measure how much the field lists in
   [fields.rs](../crates/scenery_motiongfx/src/canvas/fields.rs) can
   generate before writing entries by hand.
4. `rounded_triangle` reads as a shape but makes a line's tip. Rename it to
   `Tip::rounded_triangle`, unless [tips change](line-tips-proposal.md) first.
5. The language server: offer our changes upstream, and underline a method that
   a value doesn't have.
6. Simulations: `scene.simulate` runs while compiling, so a script's step
   function would cost time on reload and nothing per frame.
7. `Graph`, its file format and the node editor. Compare
   [motiongfx_scene](https://github.com/thelazylamaGit/motiongfx/blob/main/crates/motiongfx_scene/README.md)
   first for saving whole scenes.

## Open questions

- Whether expressions should be usable as animation targets, as
  `.to(radius * 2.0)`. What would that mean: the value when the change
  starts, or following it?
