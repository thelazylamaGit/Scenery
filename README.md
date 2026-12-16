# Scenery

Scenery is a collection of Rust crates for creating 2D animations in code.
Use [MotionGfx](https://github.com/thelazylamaGit/motiongfx) to animate shapes,
text, equations and charts, synchronise them with audio, and preview the
result in the player or timeline editor.

> **Development status:** Scenery is under active development. APIs are subject
> to change, and the workspace currently depends on local checkouts of several
> companion repositories. See [Building](#building) for setup instructions.

## Examples

Run the sorting animation in the player. Add `--features zgui` to open it in
the timeline editor.

```sh
cargo run -p vello_winit_example --release --example sorting
cargo run -p vello_winit_example --release --example sorting --features zgui
```

See the [examples guide](examples/vello_winit_example/README.md) for more
animations and playback controls.

## Crates

| Crate | Purpose |
| --- | --- |
| [`scenery_text`](crates/scenery_text/README.md) | Text shaping and layout |
| [`scenery_math`](crates/scenery_math/README.md) | LaTeX layout and source selections for equations |
| [`scenery_chart`](crates/scenery_chart/README.md) | D3-inspired scales, ticks, number formatting, lines and areas |
| [`scenery_2d`](crates/scenery_2d/README.md) | Scene objects and painting for 2D shapes and text |
| [`scenery_render`](crates/scenery_render/README.md) | Rendering interfaces, display lists and the `Movie` trait |
| [`scenery_render_vello`](crates/scenery_render_vello/README.md), [`scenery_render_vello_cpu`](crates/scenery_render_vello_cpu/README.md), [`scenery_render_wgpu`](crates/scenery_render_wgpu/README.md) | Vello, CPU and wgpu rendering backends |
| [`scenery_audio`](crates/scenery_audio/README.md) | Samples, instruments, mixing, scores and device output |
| [`scenery_player`](crates/scenery_player/README.md) | Windowed playback and scrubbing |
| [`zgui_editor`](crates/zgui_editor/README.md) | Timeline editor with a live preview |
| [`scenery_motiongfx`](crates/scenery_motiongfx/README.md) | Scene authoring with MotionGfx, including signals, animation sequences and audio cues |

Only `scenery_motiongfx` depends on MotionGfx. You can use the other crates
independently or implement `scenery_render::Movie` to play your own animations
in either the player or the editor.

See the [engine architecture](docs/architecture.md) and
[animation authoring guide](docs/authoring-architecture.md) for details.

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
