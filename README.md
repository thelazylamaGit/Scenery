# Scenery

Scenery is a collection of Rust crates for creating 2D animations in code.
Use [MotionGfx](https://github.com/thelazylamaGit/motiongfx) to animate shapes,
text, equations and charts, synchronise them with audio, and preview the
result in the player.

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

Run `cargo run` to open it in the player. For headless authoring, set
`default-features = false`, with `fira-sans` for text, and use the compiled
scene directly.

### Several animations

Give each animation its own file in `src/bin`, and put what they share in
`src/lib.rs`:

```text
my_animations/
  Cargo.toml
  assets/           fonts, audio and data, if any
  src/
    lib.rs          canvas size, colours, components
    bin/
      energy.rs     cargo run --bin energy
      fourier/      a longer animation, split into modules
        main.rs     cargo run --bin fourier
        intro.rs
```

Cargo finds the files in `src/bin` by itself, and running one animation doesn't
compile the others.

### Fonts

Scenes and the player's controls are in Fira Sans Regular, which is built in.
To use others, register their files once, at the start of `main`, and refer to
them by the names of their families:

```rust
fn main() -> Result<(), RunError> {
    fonts::register(include_bytes!("../assets/fonts/Inter.ttf"));
    fonts::register(FIRA_SANS_BOLD); // only regular is built in

    let mut scene = Scene::new();
    scene.font_family("Inter"); // optional: the first registered already is
    scene.add(Text::new("In Inter"));
    scene.add(
        Text::new("In bold")
            .font_family(["Fira Sans", "Inter"]) // or an array of fallbacks
            .font_weight(FontWeight::BOLD),
    );
    // ...
    Window::new("Fonts", (1280., 720.))
        .player_font("Inter") // optional: the controls stay in Fira Sans
        .run(animation)
}
```

`main` registers, scenes and interfaces name. Register before making any
scene, as one made earlier doesn't have the font. `scenery_ui` windows in the
same program have the registered fonts too.

| For | Do |
| --- | --- |
| Your font in scenes | `fonts::register` it |
| And in the player's controls | Also name it in `Window::player_font` |
| Only in the controls | Also `scene.font_family("Fira Sans")` |
| Fonts installed on the computer | Enable `system-fonts` and call `fonts::use_system_fonts()`; then name them, or `system-ui`, `monospace` and so on |
| No font in the binary | Leave out the `fira-sans` feature (`default-features = false`), and register a font or use the computer's |

Text that names no font uses the first one registered, then Fira Sans, then the
computer's; the controls prefer Fira Sans. A name that isn't available is
passed over for the next. Debug builds warn when none in a list is available,
or a registered font lacks the weight or italic asked for. A scene with text and
no fonts at all doesn't compile (`CompileError::NoFonts`).

Most fonts have a file for each weight and slant. Register those you use:
others are drawn with the nearest there is. A variable font has all its weights
in one file, so `font_weight` animates smoothly.

Computers have different fonts, so register the file of one that has to look
the same everywhere. The built-in font is chosen in
[`scenery_text`'s `fonts`](crates/scenery_text/src/fonts.rs).

### Features

Enable `layout` for flex layout, `time` for calendar charts or `audio` for
sound events. The `fundsp`, `rustysynth` and `symphonia` features each
enable audio and their respective integration.

## Examples

Run the sorting animation in the player.

```sh
cargo run -p scenery_examples --release --example sorting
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
| [`scenery_player`](crates/scenery_player/README.md) | Playback in a window, with a timeline that zooms |
| [`scenery_ui`](crates/scenery_ui/README.md) | A retained UI framework with CSS styles and signals |
| [`scenery_ui_winit`](crates/scenery_ui_winit/README.md), [`scenery_present`](crates/scenery_present/README.md) | Windows for it, and showing frames in any window |
| [`scenery_ui_devtools`](crates/scenery_ui_devtools/README.md) | Developer tools for it, as browsers have |
| [`scenery_motiongfx`](crates/scenery_motiongfx/README.md) | Scene authoring with MotionGfx, including signals, animation sequences and audio cues |
| [`scenery_expr`](crates/scenery_expr/README.md) | Calculations as data, checked once and run without a script |
| [`scenery_watch`](crates/scenery_watch/README.md) | Tells when files change, for scenes and stylesheets that reload |
| [`scenery_script`](crates/scenery_script/README.md), [`scenery_script_rhai`](crates/scenery_script_rhai/README.md) | Scenes written as scripts: the API every language shares, and Rhai |

The facade and `scenery_motiongfx` use MotionGfx. You can use the engine crates
independently or implement `scenery_render::Movie` to play your own animations
in the player.

See the [engine architecture](docs/architecture.md) and
[animation authoring guide](docs/authoring-architecture.md) for details. See also the [extension guide](docs/extensions.md)
and the [plan for an editor](docs/scenery-editor.md).

## Building

Scenery uses local forks of [MathRax](https://github.com/thelazylamaGit/mathrax)
for equation layout and source mapping,
[MotionGfx](https://github.com/thelazylamaGit/motiongfx) for animation and
[softbuffer](https://github.com/thelazylamaGit/softbuffer) for showing frames
drawn on the CPU. It also patches [winit](https://github.com/rust-windowing/winit)
0.30.13 with one fix from 0.31
([#4341](https://github.com/rust-windowing/winit/pull/4341)); a project that
depends on Scenery needs the same `[patch.crates-io]` entry. Cargo expects the following directory structure.

```text
Rust/
  Scenery/           this repository
  mathrax/           thelazylamaGit/mathrax, branch main
  softbuffer/        thelazylamaGit/softbuffer, branch iosurface-fixes
  voxell/motiongfx/  thelazylamaGit/motiongfx, branch main
  winit/             winit v0.30.13 with #4341, branch dpi-drag-0.30
```

For distribution builds, replace `--release` with `--profile dist` to enable
whole-program optimisation.

## License

You can use Scenery under either the [MIT License](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE).
