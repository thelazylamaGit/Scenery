# Scenery

Scenery is a collection of Rust crates for creating 2D animations in code.
Use [MotionGfx](https://github.com/thelazylamaGit/motiongfx) to animate shapes,
text, equations and charts, synchronise them with audio, and preview the
result in the player or timeline editor.

> **Development status:** Scenery is under active development. APIs are subject
> to change, and the workspace currently depends on local checkouts of several
> companion repositories. See [Building](#building) for setup instructions.

## Start a project

In a sibling Cargo project, add the root crate to `Cargo.toml`.

```toml
[dependencies]
scenery = { path = "../Scenery", features = ["math"] }
```

Use the prelude in `src/main.rs`.

```rust
use scenery::prelude::*;

fn main() -> Result<(), RunError> {
    let mut scene = Scene::new();
    let equation = scene.add(Math::latex("E = mc^2").font_size(96.));
    let animation = scene.compile([equation.fade_in().over(ms(600)), wait(ms(900))]);
    Window::new("Energy", (1280., 720.)).run(animation)
}
```

Run `cargo run` for the player or `cargo run --features scenery/editor` for
the editor. Both use the same `Window::run` call. For headless authoring,
set `default-features = false` and use the compiled scene directly.

Enable `layout` for flex layout, `time` for calendar charts or `audio` for
sound events. The `fundsp`, `rustysynth` and `symphonia` features each
enable audio and their respective integration.

## Examples

Run the sorting animation in the player. Add `--features zgui` to open it in
the timeline editor.

```sh
cargo run -p scenery_examples --release --example sorting
cargo run -p scenery_examples --release --example sorting --features zgui
```

See the [examples guide](examples/scenery_examples/README.md) for more
animations and playback controls.

## Crates

| Crate | Purpose |
| --- | --- |
| [`scenery`](src/lib.rs) | Public entry point for authoring and preview |
| [`scenery_text`](crates/scenery_text/README.md) | Text shaping and layout |
| [`scenery_math`](crates/scenery_math/README.md) | LaTeX layout and source selections for equations |
| [`scenery_chart`](crates/scenery_chart/README.md) | D3-inspired scales, ticks, number formatting, lines and areas |
| [`scenery_2d`](crates/scenery_2d/README.md) | Scene objects and painting for 2D shapes and text |
| [`scenery_render`](crates/scenery_render/README.md) | Rendering interfaces, display lists and the `Movie` trait |
| [`scenery_render_vello`](crates/scenery_render_vello/README.md), [`scenery_render_vello_cpu`](crates/scenery_render_vello_cpu/README.md), [`scenery_render_vello_gpu`](crates/scenery_render_vello_gpu/README.md), [`scenery_render_wgpu`](crates/scenery_render_wgpu/README.md) | Vello, Vello CPU, Vello GPU and wgpu rendering backends; [`scenery_render_vello_common`](crates/scenery_render_vello_common/README.md) the sink the sparse-strip ones share |
| [`scenery_audio`](crates/scenery_audio/README.md) | Samples, instruments, mixing, scores and device output |
| [`scenery_player`](crates/scenery_player/README.md) | Windowed playback and scrubbing |
| [`scenery_ui`](crates/scenery_ui/README.md) | A retained UI framework with CSS styles and signals |
| [`scenery_ui_winit`](crates/scenery_ui_winit/README.md), [`scenery_present`](crates/scenery_present/README.md) | Windows for it, and showing frames in any window |
| [`scenery_ui_devtools`](crates/scenery_ui_devtools/README.md) | Developer tools for it, as browsers have |
| [`zgui_editor`](crates/zgui_editor/README.md) | Timeline editor with a live preview |
| [`scenery_motiongfx`](crates/scenery_motiongfx/README.md) | Scene authoring with MotionGfx, including signals, animation sequences and audio cues |

The facade and `scenery_motiongfx` use MotionGfx. You can use the engine crates
independently or implement `scenery_render::Movie` to play your own animations
in either the player or the editor.

See the [engine architecture](docs/architecture.md) and
[animation authoring guide](docs/authoring-architecture.md) for details. See also the [extension guide](docs/extensions.md).

## Building

Scenery uses local forks of [MathRax](https://github.com/thelazylamaGit/mathrax)
for equation layout and source mapping, [zgui](https://github.com/thelazylamaGit/zgui)
for the editor, and [MotionGfx](https://github.com/thelazylamaGit/motiongfx)
for animation. Cargo expects the following directory structure.

```text
Rust/
  Scenery/           this repository
  mathrax/           thelazylamaGit/mathrax, branch main
  zgui/              thelazylamaGit/zgui, branch motiongfx
  voxell/motiongfx/  thelazylamaGit/motiongfx, branch main
```

For distribution builds, replace `--release` with `--profile dist` to enable
whole-program optimisation.

## License

You can use Scenery under either the [MIT License](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE).
