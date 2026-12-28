# Scenery Script: Rhai

Scenes written as [Rhai](https://rhai.rs) scripts:

```rust
let scene = scene();
let radius = signal(100);
scene.add(circle(radius).fill(rgb(225, 50, 56)));
scene.compile([radius.to(200).over(s(2))])
```

`run(file, source)` gives a `CompiledScene`, or a `ScriptError` with the
file, line and column. The script runs once; what is calculated from a signal
is an expression that Rust works out on each frame. Doing something with such
a value that would freeze it, such as an `if`, is an error naming what to use
instead.

To see a script as it is written, pass `run` to `scenery::Window::run_file`
(feature `hot-reload`), as the `live_script` example does: the window shows
the scene anew each time the file is saved.

Whole numbers divide as in Rust: `3 / 2` is 1, and `3 / 2.0` is 1.5.
Dividing a signal always keeps the fraction.

`examples/scenery_examples/examples/radius_area.rhai` is a whole scene. This
is the only crate that knows about Rhai; see
[the design](../../docs/scripting.md).
