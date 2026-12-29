# Scenery Editor and Scenery Player

**Status (2026-12-30): a plan, nothing built.** Code and commands marked
*proposed* don't exist yet. Sizes are rough guesses of lines without tests.

Scenery has one application, `scenery_player`, which also reloads scripts as
they are saved. This plan splits the two jobs:

- **Scenery Player shows a finished animation,** as a video player does.
- **Scenery Editor makes one from scripts,** with the code beside the scene.

## What guides it

- **The editor is how we try out `scenery_ui`.** What it needs is built as a
  component any application can use, and the editor only puts components
  together. If one is awkward to use here, the component is what changes.
- **It looks good.** Spacing, colours, focus and motion come from the shared
  theme, dark and light, so what is improved for the editor is improved for
  the player and every other application. Look at rendered images of each
  part, not only its tests.
- **No language is special.** Rhai comes first, and another is added without
  changing the editor's panels: see [Languages](#languages).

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
  other. It is mostly moved code. It doesn't choose where keys are heard: the
  player takes Space, J, K, L and M for its whole window, and the editor only
  for the scene and the timeline, or they couldn't be typed. The movie's
  background is likewise the application's to paint.
- **The choice of dark, light or the system's** (`Theme`) goes from the player
  to `scenery_ui_components`, whose colours it chooses, for any application.
- **`scenery_code_editor` (new)** is the text field for code. It knows nothing
  of scenes, so any `scenery_ui` application can use it.
- **`scenery_editor` (new)** is the application. Only it depends on both
  scripts and playback.

### What leaves the player

`Window::run_live` and `NextMovie` in `scenery_player`; and in `scenery`,
`Window::run_live`, `NextScene`, and `run_file` with the `hot-reload` feature.
The editor swaps the movie in its own view.

They go only once the editor can open a folder and reload it (step 5), as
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
│ ⏮ ◂ ▶ ▸ ⏭  0:01.240 / 0:04.000                                1x   🔊  │
│ ├───────────────▼────────────────────────────────────────────────────┤ │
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

This is the default [layout](#moving-panels-around), which can be changed. The
colours are `scenery_ui_components`' theme, dark or light as in the player.

### Moving panels around

The first editor's layout is fixed, the default one, with edges that can be
dragged (step 4). Moving panels is added later (step 7), and changes how they
are put together but not the panels.

Every edge between panels can be dragged, and a panel is moved by dragging its
header onto another: to one of its sides, which splits it, or to its middle,
which makes the two tabs. The place it would land is highlighted. VS Code and
Unreal work this way. Blender's areas, split and joined from their corners, do
more, but are harder to discover and there are only about five panels here.

The layout is a tree of rows and columns, each part with its share of the size:

```text
Default                         Scene at full height
rows                            columns
├── columns                     ├── rows
│   ├── files │ code │ scene    │   ├── files │ code
└── timeline                    │   └── timeline
                                └── scene
```

- **A moved panel keeps its state,** such as the code's undo and where it is
  scrolled to, and the scene plays on. `Ui::append` and `insert_before` already
  move nodes so.
- **Layouts to choose from:** the default, a tall scene, and only the scene,
  which looks like the player. The View menu has them, and a reset.
- **Every panel has a smallest size,** so none can be lost at an edge.
- **It is a component,** as other applications need it.
- **The player's controls have to fit a panel.** They leave out parts by the
  window's width today, so beside a tall scene they would overflow. This needs
  [container queries](scenery-ui.md#container-queries-planned).
- **Panels in windows of their own** come much later: `scenery_ui_winit` opens
  only one window.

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

### Fonts

A script loads a font from the project's folder and names it, as Rust does:
`scene.load_font("fonts/Inter.ttf")`, *proposed*. Saving the font shows it in
the scene, as saving a script does. The editor only finds and watches the
files; the rest is in `scenery_script`, for every language. The design is in
[scripting.md](scripting.md#fonts-and-other-files).

The font of the code is the editor's own, and is given to its interface only,
so that it doesn't become what scenes are set in.

### Menu and title bar

| Menu | Holds |
| --- | --- |
| File | New script, open folder, open recent, save, save all |
| Edit | Undo, redo, cut, copy, paste, find |
| View | Files, problems, layouts, theme |
| Export | Video, images, program |

The menus come first, as a bar inside the window under the system's title bar,
which works everywhere. Joining the two is a later step, as each system needs its
own work: see "Custom title bars" in
[scenery-ui.md](scenery-ui.md#beyond-the-mvp). On macOS the menus belong at the
top of the screen instead. Files are picked with the system's own dialogs.

## Components

Each is made for any application, with an entry in the `components` example and
tests of its own:

| Component | Used here for | Where it goes |
| --- | --- | --- |
| Split with an edge to drag; later a panel layout | The whole window | `scenery_ui_primitives`, its look in `scenery_ui_components` |
| Tabs that close, scroll and can be reordered | Open scripts | The same |
| Tree, on virtualized lists | Files | The same |
| Menu, menu bar, context menu, on the popover | The top menu | The same |
| List to choose from, by typing | Suggestions; later a command palette | The same |
| Styled ranges and unwrapped text | Code | `scenery_ui`'s text field |
| Code field, with line numbers and marks | Code | `scenery_code_editor` |
| Clock, timeline, movie view | Playback | `scenery_playback` |

`scenery_editor` keeps only what is about projects, scripts and scenes. Something
in it that names neither is likely in the wrong crate.

## Languages

`scenery_script` already describes the API once for every language. The editor
asks a language for the rest, as one *proposed* description each:

| It says | For Rhai |
| --- | --- |
| Its name and file extension | `.rhai` |
| How to run a script's text into a scene | `scenery_script_rhai::run` |
| What to colour as text is typed | A small reader of Rhai's words |
| Its language server, if it has one | `rhai-lsp` |
| Its definitions for editors | `scenery.d.rhai` |

- A language with no server still gets colours and the errors of running it.
- The code field is given colours, marks and suggestions, and doesn't know
  where they are from.
- A folder can mix languages: each file's extension chooses.
- The description is settled with Rhai alone, but tried against a second
  language, such as Luau, on paper before it is made public.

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
**runner**: `scenery_player` built together with the script languages. Exporting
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

| Step | Adds | Lines | Care |
| --- | --- | --- | --- |
| 1 | `scenery_playback`, out of `scenery_player`, which looks and works as before | Mostly moved | High |
| 2 | Coloured ranges and no wrapping in `scenery_ui` | 500 | High |
| 3 | `scenery_code_editor`: line numbers, indenting, Rhai's colours | 500 | Medium |
| 4 | A split with an edge to drag, as a component; nested, they make the default layout | 200 | Medium |
| 5 | `scenery_editor`: a folder, files, tabs, code beside the scene, problems. Then [the player's live reload goes](#what-leaves-the-player) | 1,500 | High |
| 6 | The language server: underlines, suggestions, hover | 1,100 | High |
| 7 | The layout tree, dragging panels, container queries for the controls, and layouts to choose from and save | 900 | High |
| 8 | Menus, system dialogs, find | 600 | Low |
| 9 | Exporting images and programs | 700 | Medium |
| 10 | Exporting video | Not known yet | High |
| 11 | The title bar of our own | Not known yet | Medium |
| 12 | [Fonts in scripts](#fonts): choosing, loading and reloading them, for every language | 500 | Medium |

Step 5 is the first that is useful by itself. Steps 1, 2 and 4 don't need each
other. Steps 7 to 12 can come in any order, except that step 12 has to be before
step 9, whose programs contain the fonts, and is best done right after step 5.
Step 5 also needs tabs and a tree, which are [components](#components) to make
first.

### What needs care

- **Step 1: what `scenery_playback` makes public.** It is what both applications
  are built on. The player's tests, size and startup time say whether it still
  is what it was.
- **Step 2: the cost of typing.** Every text field uses this code. Colours must
  not lay text out again, and fields without them should cost the same: compare
  with `scripts/callgrind/ui`.
- **Step 5: who holds the text.** The file on disk, the text in the tab, the
  scene that plays and what the language server knows can each be a different
  version. One place holds the text and gives each change a number; everything
  else says which number it is for, and late answers are dropped. No typing may
  be lost, also when another program saves the file.
- **Step 5: running on every pause in typing.** Scripts run away from the window's
  thread, and an old run is dropped once there is a newer one. One can't be
  stopped halfway today, only by its limits, so at most one runs at a time.
- **Step 6: another program that can fail.** The language server can be slow,
  stop or answer for old text. The editor has to work without it. It also
  counts columns in UTF-16, not bytes, which is easily got wrong.
- **Step 7: the tree.** Moving and saving panels come down to changing it, so
  its rules are settled and tested without a window first: no empty splits, no
  split of one, no panel in two places.
- **Step 10: sound and picture in step,** and the choice of encoder.
- **Step 12: reading files.** Scripts can't today, and are shared between people.
  They are to reach only the project's folder.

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
