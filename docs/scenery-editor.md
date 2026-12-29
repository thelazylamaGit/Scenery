# Scenery Editor and Scenery Player

**Status (2026-12-30): a plan, nothing built.** Code and commands marked
*proposed* don't exist yet. Sizes are rough guesses of lines without tests.

Scenery has one application, `scenery_player`, which also reloads scripts as
they are saved. This plan splits the two jobs:

- **Scenery Player shows a finished animation,** as a video player does.
- **Scenery Editor makes one from scripts,** with the code beside the scene.

## Who does what

| | Scenery Player | Scenery Editor |
| --- | --- | --- |
| For | Watching, and sharing with others | Writing scripts |
| Shows | One movie, compiled into the program | Any script in a folder |
| Timeline, speed, volume, keys | Yes | The same ones |
| Scripts, code, files, errors | No | Yes |
| Reloads as files change | No, [once the editor does](#what-leaves-the-player) | Yes |
| Exports | No; it is what an export contains | Yes |
| Size | Small, as it ships with every animation | Not a concern |

A Rust scene is still run with `cargo run`, and opens in the player. The editor
doesn't open Rust scenes, as they have to be compiled.

Editing scripts in VS Code goes on working: the editor also shows a file that
another program saved.

### Crates

```text
scenery_playback      clock, transport, timeline, volume, sound, movie view
     ↑        ↑
     │        └── scenery_player     a window with one movie
     │
scenery_editor ──→ scenery_code_editor ──→ scenery_ui
     │
     └──→ scenery_script_rhai, scenery_watch
```

- **`scenery_playback` (new)** takes the clock, controls and timeline out of
  `scenery_player`, where they are private. Neither application depends on the
  other. It is mostly moved code.
- **`scenery_code_editor` (new)** is the text field for code. It knows nothing
  of scenes, so any `scenery_ui` application can use it.
- **`scenery_editor` (new)** is the application. Only it depends on both
  scripts and playback.

### What leaves the player

`Window::run_live` and `NextMovie` in `scenery_player`, and `run_file` with the
`hot-reload` feature in `scenery`. The editor swaps the movie in its own view.

They go only once the editor can open a folder and reload it (step 4), as
until then they are the only way to work on a script. The `live_script`
example goes with them. They are small and bring the player no dependency, so
this makes its purpose clear rather than its file much smaller.

## How the editor looks

```text
┌────────────────────────────────────────────────────────────────────────┐
│ File  Edit  View  Export            orbit.rhai            ─   □   ✕    │
├────────────┬───────────────────────────────┬───────────────────────────┤
│ my-scenes  │ orbit.rhai ●  radius_area.rhai│                           │
│            ├───────────────────────────────┤                           │
│ ▸ intro    │ 12  let sun = scene.add(      │                           │
│   orbit    │ 13      circle(60)            │                           │
│   radius…  │ 14          .fill(RED)        │          (scene)          │
│            │ 15  );                        │                           │
│            │ 16  sun.radius.               │                           │
│            │                ┌──────────┐   │                           │
│            │                │ to       │   │                           │
│            │                │ sin      │   │                           │
│            │                └──────────┘   │                           │
│            ├───────────────────────────────┤                           │
│            │ ✕ 16: nothing after the dot   │                           │
├────────────┴───────────────────────────────┴───────────────────────────┤
│ ▶  0:01.240 ├────────────▼───────────────────────────────────┤ 1x  🔊  │
└────────────────────────────────────────────────────────────────────────┘
```

| Part | What it does |
| --- | --- |
| **Menu and title bar** | One bar, once we draw our own [title bar](#menu-and-title-bar) |
| **Files** | The scripts in the open folder. Can be hidden |
| **Tabs** | The open scripts; a dot marks unsaved changes |
| **Code** | The script, coloured, with errors underlined and suggestions |
| **Problems** | One line for each error; a click goes to it. Hidden if there are none |
| **Scene** | The player's own view |
| **Timeline** | The player's own, across the whole window, as time needs width |

The edges between files, code and scene can be dragged. The scene can fill the
window, which then looks like the player. The colours are
`scenery_ui_components`' theme, dark or light as in the player.

### Working on a script

- **The scene follows what is typed,** without saving, once typing pauses for a
  moment. The time and whether it plays are kept, as live reload does now.
- **A mistake leaves the last working scene playing,** dimmed slightly so that
  it is clear it is out of date, and the error is underlined and listed.
- **A file changed by another program** is read again if it has no unsaved
  changes here. If it has, the editor asks which to keep.

### Several scripts and scenes

One script is one scene, and one folder is one project.

- The scene shown is that of the tab in front. Each tab keeps its own time and
  zoom, so going between scenes doesn't lose the place.
- **A scene can be pinned,** to edit a file it uses while watching it. This
  matters once scripts can use others: Rhai's `import` is turned off today, and
  would be allowed only for files in the project's folder.
- **A folder needs nothing special in it.** Which tabs were open and how wide
  the panels are is kept with the user's settings, not the project.
- **Joining scenes into one movie** comes later, and is planned in
  [movie-composition.md](movie-composition.md).

### Menu and title bar

| Menu | Holds |
| --- | --- |
| File | New script, open folder, open recent, save, save all |
| Edit | Undo, redo, cut, copy, paste, find |
| View | Files, problems, only the scene, theme |
| Export | Video, images, program |

The menus come first, as a bar inside the window under the system's title bar,
which works everywhere. Joining the two is a later step, as each system needs its
own work: see "Custom title bars" in
[scenery-ui.md](scenery-ui.md#beyond-the-mvp). On macOS the menus belong at the
top of the screen instead. Files are picked with the system's own dialogs.

## Exporting

| Export | What it makes | Needs |
| --- | --- | --- |
| **Program, with controls** | A player with the timeline or a slider | A runner |
| **Program, plain** | A window with only the scene | The same, and a player with no controls |
| **Images** | A PNG for each frame | A way to draw only the scene; `capture` draws the controls too |
| **Video** | MP4 or GIF | An encoder, and mixing the sound to a file |

- **When a program reaches the end** is chosen at export, and `PlaybackMode` has
  all three: play once and stay on the last frame, loop, or ping-pong.
- **Frame rate and size** are chosen for images and video. Movies have no frame
  rate of their own.

### Programs made from scripts

Making an `.exe` mustn't need Rust installed. So the editor would come with a
**runner**: `scenery_player` built together with the script language. Exporting
copies the runner and adds the script and its settings to the end of the file,
which the runner reads when it starts.

- `scenery_player` itself still knows nothing of scripts. A Rust scene is
  already a program of its own, from `cargo build --release`.
- Each system needs its own runner, so exporting for macOS from Windows means
  including that one too.
- Windows warns about programs from the internet that aren't signed. People
  sent one will see that, so video is the better way to share widely.

## The code editor

`text_input().multiline()` already has most of it: each line keeps its own
layout, so typing redoes one line; only what is in view is painted; and undo,
selection, the clipboard, input methods and accessibility work. So it is
extended rather than another editor ported.

| Missing | Where | Lines |
| --- | --- | --- |
| Coloured ranges, no wrapping, scrolling sideways | `scenery_ui` | 500 |
| Line numbers, Tab, automatic indenting, underlined errors | `scenery_code_editor` | 500 |
| Talking to a language server | `scenery_code_editor` | 600 |
| Suggestions and hover, on the popovers there are | `scenery_code_editor` | 500 |

- **Colours are applied while painting,** so new ones don't lay text out again.
- **Languages plug in as language servers,** started as VS Code starts them.
  Rhai's is `rhai-lsp`, with [our changes](scripting.md#definitions-for-editors),
  and would come with the editor.
- **Basic colours are ours to find:** keywords, strings, numbers and comments,
  by a small reader for each language, as the text is typed. `rhai-lsp` sends
  colours only for functions, modules and constants, which go on top. We found
  no ready Rhai grammar for `tree-sitter`, the usual choice.
- **The text stays a list of lines.** A rope pays off for much longer files.
  Opening a file measures every line once, which a fixed line height would
  avoid if long files ever need it.
- **Left for later:** several cursors, folding.

### Learning from other editors

Scenery is MIT or Apache-2.0, so what may be copied differs:

| Project | Licence | Use |
| --- | --- | --- |
| [Zed](https://github.com/zed-industries/zed)'s `editor` and `rope` | GPL-3.0 or later | Ideas only, no code |
| [gpui-component](https://github.com/longbridge/gpui-component) | Apache-2.0 | The closest example: a code editor as a component |
| [Lapce](https://github.com/lapce/lapce) | Apache-2.0 | A whole editor with language servers |
| [Floem](https://github.com/lapce/floem) | MIT, its rope Apache-2.0 | An editor in a UI library |

GPUI, the library Zed is drawn with, is Apache-2.0, but Zed's code editor isn't
part of it.

## Steps

| Step | Adds | Lines |
| --- | --- | --- |
| 1 | `scenery_playback`, out of `scenery_player`, which looks and works as before | Mostly moved |
| 2 | Coloured ranges and no wrapping in `scenery_ui` | 500 |
| 3 | `scenery_code_editor`: line numbers, indenting, Rhai's colours | 500 |
| 4 | `scenery_editor`: a folder, files, tabs, code beside the scene, problems. Then [the player's live reload goes](#what-leaves-the-player) | 1,500 |
| 5 | The language server: underlines, suggestions, hover | 1,100 |
| 6 | Menus, system dialogs, find | 600 |
| 7 | Exporting images and programs | 700 |
| 8 | Exporting video; the title bar of our own | Not known yet |

Step 4 is the first that is useful by itself. It also needs panels that can be
resized and tabs, which `scenery_ui`
[has planned](scenery-ui.md#beyond-the-mvp) and any application can use.

## To decide

1. **Where a scene's size is set.** A script doesn't say; in Rust it is given to
   `Window::new`. The editor and the runner both need it. Suggested: a small
   optional `scenery.toml` in the folder, with a default without one.
2. **How `rhai-lsp` gets `scenery.d.rhai`.** It reads files in the open folder,
   and a copy in every project would go out of date. Suggested: the editor hands
   it over when the server starts, if the server allows it.
3. **How to make video.** Using an `ffmpeg` that is installed is the least work,
   but others won't have it. Including an encoder adds size, and H.264 has
   patents to check.

## Later

- Dragging an object in the scene to change its script.
- An inspector for the values a script offers, and a tree of its objects.
- The node editor, over the `Graph` in [scripting.md](scripting.md).
