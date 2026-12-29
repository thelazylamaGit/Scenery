# Scenery Script: Rhai

Scenes written as [Rhai](https://rhai.rs) scripts:

```rust
let scene = scene();
let radius = signal(100);
scene.add(circle(radius).fill(rgb(225, 50, 56)));
scene.compile([radius.to(200).over(s(2))])
```

An object's own properties need no signal, and others can follow them:

```rust
let scene = scene();
let dot = scene.add(circle(100));
scene.add(circle(20).position([dot.radius, 0]));
scene.compile([dot.radius.to(200).over(s(2))])
```

`scene.add` also takes a list: `scene.add([sun, moon])`.

A change can follow a spring instead of a duration and an ease:

```rust
dot.radius.to(200).spring(presets::SNAPPY)
dot.radius.to(200).spring(Spring::timed(ms(500)).bounce(0.4))
```

`.interrupt()` lets a change take over from one that is still running:

```rust
scene.compile([all([
    dot.radius.to(200).over(s(1)),
    dot.radius.to(50).delay(ms(200)).interrupt(),
])])
```

`.back()` returns what changed to how it was; timing after it is the return's:

```rust
dot.radius.to(200).over(ms(40)).back().over(ms(300))
```

`run(file, source)` gives a `CompiledScene`, or a `ScriptError` with the
file, line and column. The script runs once; what is calculated from a signal
is an expression that Rust works out on each frame. Doing something with such
a value that would freeze it, such as an `if`, is an error naming what to use
instead.

`run_with_warnings` also lists what works but likely isn't meant, such as
`.over(..)` on a group of springs, which set their own duration.

To see a script as it is written, pass `run` to `scenery::Window::run_file`
(feature `hot-reload`): the window shows the scene anew each time the file is
saved. The `live_script` example does, and prints the warnings.

Whole numbers divide as in Rust: `3 / 2` is 1, and `3 / 2.0` is 1.5.
Dividing a signal always keeps the fraction.

`definitions/scenery.d.rhai` tells editors with
[Rhai's language server](https://github.com/rhaiscript/lsp) what there is to
use. It is found anywhere in the folder the editor has open. After changing
the functions, write it again with
`UPDATE_DEFINITIONS=1 cargo test -p scenery_script_rhai --test definitions`.

`radius_area.rhai` and `orbit.rhai` in `examples/scenery_examples/examples`
are whole scenes. This is the only crate that knows about Rhai; see
[the design](../../docs/scripting.md).
