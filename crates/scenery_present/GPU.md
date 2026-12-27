# GPU setup

How `scenery_present` picks a GPU backend, keeps compiled pipelines between
runs and reports its startup time, and how to change each. The code is in
[src/device.rs](src/device.rs) and [src/timing.rs](src/timing.rs); `open`
in [src/gpu.rs](src/gpu.rs) puts them together. It was the player's until
2026-12-21, so older notes and measurements say "the player".

## Backend order: Vulkan first, then DX12, then GL

The player tries one group of backends at a time and makes a group's wgpu
instance only after the groups before it found no device:

1. Vulkan
2. the platform's other native backends: DX12 on Windows, Metal on Apple
3. GL

Before this, the player used Vello's `RenderContext::new()`, which makes one
instance holding every backend. wgpu then loads and starts every driver for
every backend, including the ones it doesn't end up using.

Vulkan goes first because its drivers keep compiled shaders between runs.
wgpu's DX12 backend compiles every shader again at each launch with FXC.

Measured 2026-12-14 on Windows 11, RTX 3080 + Intel iGPU, release build of
the `lissajous` example, three runs each:

| Setup | Startup to first frame | Memory (private working set) |
|---|---|---|
| All backends in one instance (before) | 540–585 ms | 139–142 MB |
| Vulkan first (now) | 352–378 ms | 118 MB |
| DX12 (FXC) | 1.86–2.09 s, 1.5 s of it compiling Vello's shaders | 138–164 MB |

All-backends mode already drew with Vulkan. The extra ~180 ms and ~20 MB went
on setting up DX12 and GL, which then went unused.

### Changing it

- **One backend for one run:** set `WGPU_BACKEND`, e.g. `WGPU_BACKEND=dx12`.
  It takes `vulkan`, `dx12`, `metal`, `gl` or a comma-separated list. When
  it's set, the player tries only those backends, with no fallback.
- **Which GPU:** `WGPU_POWER_PREF=high` (or `low`) prefers the discrete or
  the integrated GPU. `WGPU_ADAPTER_NAME=<part of the name>` picks one by
  name. On a laptop this decides which GPU draws; it didn't change memory use
  in the measurements above.
- **The order itself:** change `backend_tiers` in [src/device.rs](src/device.rs).

## Memory blocks

wgpu takes memory from the driver in blocks and hands out parts of them. Its
default starts with a block of 128 MiB for the GPU and one of 64 for the CPU,
which count as the process's own memory though most stay unused. `memory_hints`
in [src/device.rs](src/device.rs) starts them at 8 and 4 MiB, and each new
block doubles, up to 256 and 128 MiB. What doesn't fit a block gets its own.

Measured 2026-12-28 on the machine above, release builds on Vulkan, after four
or five seconds of playing (private bytes, which count what is reserved, where
the table above has the working set):

| Example | wgpu's default | Now |
|---|---|---|
| `moving_square` | 358 MB | 194 MB (8 to 32 MiB blocks) |
| `simulations` | 357–373 MB | 196 MB |
| `text_animation` | 358–375 MB | 195 MB |

The working set stayed at 147 MB. Playing took 52 to 99 ms of the CPU a second
with these blocks and 52 to 130 with the default, two runs of each for the last
two examples: no difference beyond the noise.

## Pipeline cache (Vulkan only)

Each renderer builds its pipelines on the first frame that needs it:
`scenery_render_wgpu`'s shape pipeline with `Backend::Wgpu` (and
`vello_gpu`'s on its first path run), `vello_gpu`'s with
`Backend::VelloGpu`, and classic Vello's compute pipelines
(`vello::Renderer::new`) with `Backend::Vello`. The player
builds them all with one `wgpu::PipelineCache`. It loads the cache from disk
when the device opens and writes it back after a frame that built
pipelines, only when it grew.
wgpu supports this cache only on Vulkan; DX12 and the other backends ignore
it.

- **Where:** `%LOCALAPPDATA%\scenery\pipelines\` on Windows, otherwise
  `$XDG_CACHE_HOME/scenery/pipelines/` or `~/.cache/scenery/pipelines/`.
  There's one file per GPU, named by `wgpu::util::pipeline_cache_key`. It's
  about 420 KB for Vello's pipelines.
- **Another directory:** `SCENERY_PIPELINE_CACHE=<directory>`.
- **Turn it off:** `SCENERY_PIPELINE_CACHE=off`.
- **Reset it:** delete the directory. wgpu also discards the data by itself
  after a driver update, because the data records the driver version.

### In the zgui editor

The editor's preview builds `scenery_render_wgpu`'s pipelines with the cache
zgui gives surface renderers, `SurfaceRenderCx::pipeline_cache()`. zgui keeps
three cache files per GPU in `%LOCALAPPDATA%\zgui\pipelines\` on Windows
(`$XDG_CACHE_HOME/zgui/pipelines/` or `~/.cache/zgui/pipelines/` elsewhere,
or `ZGUI_CACHE_DIR`):

- `wgpu_pipeline_cache_…`: zgui's own pipelines
- `vector-…`: Vello's
- `shared-…`: those of surface renderers such as this preview

How much it helps hasn't been measured on this machine. NVIDIA's driver keeps
its own shader cache, so building Vello's pipelines already took about 7 ms
here, with or without this cache. NVIDIA's cache can't be turned off from the
environment on Windows; measuring a cold start would mean deleting
`%LOCALAPPDATA%\NVIDIA\GLCache`. zgui measured 0.8 s cold against 7 ms warm
for the same Vello pipelines. So this cache matters when the driver's own
cache is empty or evicted (it has a size limit, which other programs fill)
and on drivers that don't keep one. It does nothing for a run whose driver
cache is already warm.

## Startup timing

Set `SCENERY_STARTUP_TIMING=1` and the player prints one line to stderr when
its first frame is presented:

```text
startup 355.5 ms: instance 107.9 ms, window 21.4 ms, device 212.8 ms, Vello pipelines 7.4 ms, first frame 6.0 ms [Vulkan on NVIDIA GeForce RTX 3080, pipeline cache 416 KiB]
```

- **instance:** making the first backend group's wgpu instance, which loads
  its drivers.
- **window:** making the window, from the event loop's start.
- **device:** finding an adapter, opening the device and making the surface,
  including any fallback to later backend groups. Until 2026-12-21 it
  included setting the surface up for the window's size (about 150 ms on
  the machine above), which is now part of the first frame.
- **Vello pipelines:** `vello::Renderer::new`, during the first frame,
  only with `Backend::Vello`. Before 2026-12-18 it was
  made at startup for every backend.
- **first frame:** drawing and presenting the first frame. With
  `Backend::Wgpu` this includes building `scenery_render_wgpu`'s pipelines,
  and `vello_gpu`'s if the frame has text or other paths: `lissajous`'s
  first frame took 27 ms with an empty cache and 17 with a warm one
  (single launches, 2026-12-18), after `vello_gpu` was given the cache.

The clock starts when the app is created, after winit's event loop is made
and just before it runs. So the line doesn't count process start, making the
event loop, or building the movie before `run` is called.

### Baseline before renderer-independent playback (2026-12-18)

Recorded before the player's initialization changes
([the plan](../../docs/player-backends.md)), to compare against after.
Windows 11, RTX 3080, Vulkan, release builds of `lissajous` and `sorting`
(both draw text, so `vello_gpu` is made in the first frame), `Backend::Wgpu`,
five launches each. Cold: a new, empty `SCENERY_PIPELINE_CACHE` directory per
launch (NVIDIA's own driver cache stays warm, so this isn't a first launch
on a new machine). Warm: one directory reused, filled by the first launch.

| Example | Cold, median (range) | Warm, median (range) |
| --- | --- | --- |
| `lissajous` | 396 ms (375–648) | 370 ms (364–371) |
| `sorting` | 382 ms (373–633) | 371 ms (351–711) |

Phases, typical: instance 100–110 ms, window 19–24, device 209–231,
Vello pipelines 21–23 cold and 7–9 warm, first frame 12–16. Device creation
is the largest phase; Vello's pipelines are the only part the cache
changes. The first launch after a build took about 640 ms, its first frame
233 ms, with the system's and driver's caches cold; one warm launch took
711 ms with every phase slower, system noise. Warm ranges leave out each
directory's first launch, which filled it.

After the window lifecycle was separated from Vello (classic Vello made
only when a frame needs it), warm launches with `Backend::Wgpu`: `lissajous`
351–376 ms, median 359; `sorting` 352–370, median 353. About 12–18 ms less,
the classic Vello pipelines no longer built. `Backend::Vello` builds them in
its first frame: 21–22 ms cold, 7–8 warm, measured with the `VelloDemo`
examples since removed.

## Precompiling shaders and pipelines

You can't ship fully compiled pipelines. A GPU's machine code depends on the
exact GPU model and driver version, and a driver cache or pipeline cache
exists to build it once on the user's machine. What you can ship is the
shader translated ahead of time, which skips the slower steps at launch:

- **Today, per launch:** wgpu translates Vello's WGSL with naga (to SPIR-V on
  Vulkan, HLSL on DX12). On DX12 it then compiles the HLSL with FXC, which is
  where the 1.5 s goes. Finally the driver compiles the result to machine
  code, and that step is what driver caches and the pipeline cache save.
- **Precompiled shader code:** wgpu 30 has
  `Device::create_shader_module_passthrough` (feature `PASSTHROUGH_SHADERS`).
  It takes SPIR-V, DXIL, HLSL, MSL or a metallib as they are, so a build
  script could produce SPIR-V and DXIL ahead of time. The catch is that Vello
  makes its own shader modules from WGSL inside `WgpuEngine` (with
  `create_shader_module_trusted`). Using precompiled shaders for Vello would
  take a change to Vello, a fork or an upstream feature, plus a build step
  producing DXIL for each shader. Passthrough is `unsafe`: nothing checks
  that the code matches the pipeline layout.
- **A cheaper DX12 fix first:** wgpu can compile with DXC instead of FXC.
  DXC is much faster, and wgpu's own docs call FXC "old, slow and
  unmaintained". wgpu's default `Dx12Compiler::Auto` already prefers DXC. It
  falls back to FXC here only because there's no statically linked DXC and
  no `dxcompiler.dll` on the PATH. Either enabling wgpu's `static-dxc`
  feature or shipping `dxcompiler.dll` next to the executable would switch
  it. `WGPU_DX12_COMPILER=dxc` forces it. `static-dxc` makes the build and
  the binary larger. Measured on the to-do app in December 2026, DXC cut
  DX12's startup from ~755 to ~510 ms (Vulkan: ~410 ms); see
  [platform-issues.md](../../docs/platform-issues.md#5-shaders-compiled-at-every-launch),
  which also covers how Rune precompiles.
- **Warming the cache ahead:** a first launch could build the pipelines
  before the window opens, or an installer could run the player once
  headless. Either fills the pipeline cache for that machine.
