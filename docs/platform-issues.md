# Platform issues: windows, swapchains and shaders

Problems found while building `scenery_ui`'s hosts (December 2026) that come
from the platform or from a dependency rather than from our code: what each
is, what fixes it, and whether to patch now or wait for upstream. All were
seen on Windows 11 with an RTX 3080 and an Intel iGPU, on monitors at 100%
and 150% scale.

## Order

By priority, highest first:

| # | Issue | Platforms | Plan |
|---|---|---|---|
| 1 | [CPU backend: content jumps while dragging the left edge](#1-cpu-backend-content-jumps-while-dragging-the-left-edge) | Windows | Fix ourselves, after a real-drag test |
| 2 | [Flicker when dragged between monitors of different scale](#2-flicker-when-dragged-between-monitors-of-different-scale) | Windows | Patched in our winit 0.30.13 until 0.31; to be confirmed by a real drag |
| 3 | [Vulkan: black bars while resizing](#3-vulkan-black-bars-while-resizing) | Windows (Vulkan) | Patch wgpu-hal 30 now, or wait for Vello on wgpu 31 |
| 4 | [vello_cpu writes RGBA, the window wants BGRA](#4-vello_cpu-writes-rgba-the-window-wants-bgra) | All (CPU backend) | Pixel format option submitted to Vello |
| 5 | [Shaders compiled at every launch](#5-shaders-compiled-at-every-launch) | DX12 most, Metal | Precompile at build time; later |
| 6 | [Vello's own shaders can't be precompiled](#6-vellos-own-shaders-cant-be-precompiled) | As 5 | Change to Vello, after 5 |

By effort, smallest first:

| Issue | Size | Why |
|---|---|---|
| 2 winit | Done | winit #4341, moved back to 0.30.13 |
| 3 Vulkan bars | ~50 lines in a wgpu-hal fork | One struct chained into swapchain creation, with a fallback |
| 1 CPU left edge | ~100–200 lines, Windows only, plus a test | A window subclass handling two messages, and drawing in step with the resize |
| 4 BGRA | ~100–300 lines upstream, with tests | A format option on vello_cpu's final pack step; most of the work is review |
| 5 Precompiling | ~300–600 lines plus a wgpu-hal patch | A build tool, a hash check, and loading the result |
| 6 Vello's shaders | A Vello fork or upstream feature | Depends on 5's loading path |

Our own related work, not a platform issue: the CPU backend draws and
converts the whole frame each time, though it only copies what changed (see
4).

## 1. CPU backend: content jumps while dragging the left edge

**What happens.** With the CPU backend, dragging the window's left edge makes
everything on the right side flicker: for a frame it appears shifted
sideways, then snaps back. Dragging the right edge is clean.

**Why.** When a window's size changes, Windows keeps the old client pixels
and copies them to the new client area, lined up at its top-left corner.
When the left edge moves, the top-left corner moves with it, so the old
pixels are copied to the wrong place on screen. They stay there until the
app's next frame replaces them, which is the jump we see.
`WM_NCCALCSIZE` can tell Windows which pixels to keep and where
(`WVR_VALIDRECTS`). Keeping the overlap of the old and new client areas at
the same place on screen leaves nothing to jump.

**What we've measured.** A script that resized windows with `SetWindowPos`
in large steps saw the right side displaced in about 15% of screenshots,
for our to-do app and for a plain WinForms app alike, and setting
`WVR_VALIDRECTS` didn't help there. A scripted `SetWindowPos` doesn't run
Windows' modal size loop as a real drag does, so this doesn't rule the fix
out. It hasn't been tested with real drags yet.

**How Rune handles it.** [Rune](https://github.com/anomalyco/rune) has two
Windows paths, and the shipped fix is on its GPU one:

- **GPU (`ResizeSync`, opt-in, off by default).** Normally Rune presents
  through DirectComposition with a flip-model swapchain, which bypasses the
  pixels Windows keeps for the window, so `WVR_VALIDRECTS` can't help. For
  the length of a border drag (`WM_ENTERSIZEMOVE` to `WM_EXITSIZEMOVE`) it
  switches to an older copy-model D3D11 swapchain (`DXGI_SWAP_EFFECT_DISCARD`),
  which does present into those pixels. It renders each step with D3D12 into
  a shared texture, presents it inside `WM_PAINT`, returns the overlap as
  `WVR_VALIDRECTS` from `WM_NCCALCSIZE`, and ignores `WM_ERASEBKGND`. It
  waits two DWM frames before detaching DirectComposition so an old frame
  never flashes, prepares the swapchain when the border is pressed, and
  frees all of it when the drag ends. Its docs say about 5% of steps on fast
  drags can still land one step late, because a copy-model swapchain must
  stretch. Its eligibility check excludes windows on the CPU path.
- **CPU.** Frames are painted into a DIB section and copied to the window
  with one GDI `BitBlt`, as softbuffer does for us. A resize copies the
  whole frame. Its source has no `WVR_VALIDRECTS` handling for CPU
  windows. Rune issue #2113, where its resize sync was worked out, reports
  that drawing a CPU frame inside `WM_PAINT`, with `WVR_VALIDRECTS` (or
  `SWP_NOCOPYBITS`), keeps content steady in real drags.

Read from Rune's main branch as cloned in December 2026:
`crates/rune-host/src/window/resize_sync.rs`,
`crates/rune-host/src/window/win32/resize_sync/machine.rs` (`valid_rects`),
and `crates/rune-host/src/window/win32/cpu_frame.rs`.

**Plan.** Windows only, in `scenery_ui_winit`'s host behind `cfg(windows)`:

1. Test first, with real left-edge drags on the CPU backend, comparing
   today's behaviour with a quick `WVR_VALIDRECTS` build.
2. If it helps: subclass the window (`SetWindowSubclass`) to answer
   `WM_NCCALCSIZE` with the screen-space overlap as `WVR_VALIDRECTS`, as
   Rune's `valid_rects` does, and ignore `WM_ERASEBKGND`. winit 0.30 has no
   hook for messages sent straight to the window procedure (its `msg_hook`
   sees only posted ones), so a subclass is the way in.
3. Draw each resize step before returning to Windows, so it lands in the
   same composition as the new size. We draw on winit's `Resized` today;
   whether that is early enough, or whether it must move to `WM_PAINT`, is
   for step 1 to show.

This helps the CPU backend only. The GPU backends present with flip-model
swapchains, so the equivalent there is Rune's whole swapchain switch, which
isn't worth its size for us now. DX12 already shows no black bars (see 3).

## 2. Flicker when dragged between monitors of different scale

**What happens.** Dragging a window by hand from a 100% monitor to a 150%
one (or back) makes it flicker between two sizes as it crosses.

**Why.** A winit 0.30.13 bug on Windows 11: on `WM_DPICHANGED` during a
drag, winit computes its own new window rectangle instead of using the one
Windows suggests, and the two fight (winit #4041, #4600).

**Fixes.**

- **Patch now:** winit #4341, which 0.31 has, uses the suggested rectangle
  on Windows 11 and keeps the old workaround for Windows 10. PR #4694 (not
  merged) does so for 0.30.13 only while dragging, so a window moved with
  Win+Shift+Arrow is still left across both monitors.
- **Wait:** fixed in winit 0.31's betas (#4341). 0.31 was at beta.5 on
  2026-12-08 with 25 issues still open on its milestone. `ui-events-winit`
  0.3 and `accesskit_winit` 0.34 support only winit 0.30, so moving to 0.31
  waits on them too.

Decided (2027-01-02, in place of waiting): patch. The winit checkout next to
this one has #4341 on top of 0.30.13 (branch `dpi-drag-0.30`), and takes
`dpi` from crates.io so that only one copy of it is built. Move to 0.31 once
it and those two crates are out, and drop the patch then. Not yet tried by
dragging a real window between monitors.

## 3. Vulkan: black bars while resizing

**What happens.** On Vulkan, fast resizes show black bars along the edge
being dragged. The left edge shows it best.

| Backend | Screenshots with black during fast scripted resizes |
|---|---|
| Vulkan | ~15% |
| GL | under 1% |
| DX12 | none |
| CPU | none |

**Why.** When the window grows before a frame of the new size is ready,
Windows shows the old swapchain image. On Vulkan the uncovered part is
filled black. `VK_EXT_swapchain_maintenance1` lets a swapchain ask for
present scaling instead (`VkSwapchainPresentScalingCreateInfoEXT`, with
`VK_PRESENT_SCALING_STRETCH_BIT_EXT`), so the old image is stretched over the
gap until the new one arrives. wgpu 30 doesn't set it. Changing the window
class's background brush has no effect on Vulkan.

**What we've measured.** A standalone Vulkan probe with stretch scaling:
0 of 591 screenshots black dragging the left edge and 0 of 597 dragging the
right, against 62 of 588 and 70 of 598 without it. Both GPUs support the
extension. Not yet tried in the real UI.

**Fixes.**

- **Patch now:** a small wgpu-hal 30 fork that chains the scaling struct
  into swapchain creation when the extension is there, and leaves it out
  when it isn't.
- **Wait:** wgpu 31.0.0 (2026-12-04) added
  `vulkan::Surface::set_next_swapchain_create_chain`, which lets an app chain
  that struct itself, and a `VulkanSwapchainKind::DxgiFromHwnd` option.
  wgpu issue #10196 tracks the black bars and has a working branch. Vello
  is still on wgpu 30: the update is Vello PR #2136, open and held back, so
  it may take a few months.
- **Meanwhile:** DX12 shows no bars, but compiles shaders slowly at launch
  (see 5).

Recommended: patch wgpu-hal 30 now if the bars bother us before Vello moves,
since the patch is small and drops out cleanly on wgpu 31.

## 4. vello_cpu writes RGBA, the window wants BGRA

**What happens.** vello_cpu renders into RGBA8 bytes. softbuffer takes
opaque pixels in its platform's order (`PixelFormat::default()`): BGRA8,
the layout Windows and most other platforms use, or RGBA8 on the web and
Android. So
`scenery_present`'s CPU presenter (`to_window_pixel` in
[cpu.rs](../crates/scenery_present/src/cpu.rs)) converts every pixel after
every pixel it draws, swapping red and blue. Since 2026-12-21 it draws
only what changed, so a small change converts few pixels; a resize, a new
theme or anything else drawn whole converts them all.

**Cost**, measured on the to-do app, one thread, per frame, with a test
program making the same `vello_cpu` calls as the presenter:

| | 630×840 window | 4K window |
|---|---|---|
| Prepare the scene | 0.21 ms | 0.41 ms |
| Fill the whole frame | 0.14 ms | 2.4 ms |
| Fill only what changed (one hovered row) | 0.06 ms | 0.95 ms |
| Convert to window pixels | 0.11 ms | ~4.8 ms |

At 4K the conversion costs more than drawing. Each further area drawn
costs about 0.01 ms whatever its size (one pixel: 0.008 ms at 630×840,
0.013 ms at 4K).

**Fixes.**

- **Upstream:** Vello issue #2010 asks for a `PixelFormat::Bgra8` option,
  and our PR for it is submitted (2026-12-22). `RasterizerSettings`
  already has a `pixel_format` field, a `PixelFormat` enum whose only
  variant is `Rgba8`, so the option has a place waiting. vello_cpu turns its internal colour into bytes in
  one final pack step, so writing BGRA there should cost nothing extra.
  Nothing else waits on it.
- **Ours, done:** draw and convert only what changed, which the table
  measures as "Fill only what changed": see
  [scenery-ui.md](scenery-ui.md#paint-and-the-player).

## 5. Shaders compiled at every launch

**What happens.** wgpu turns WGSL into each backend's shader language with
naga at every launch. On DX12 it then compiles that HLSL with FXC, which is
slow. Startup to the first frame of the to-do app:

| Backend | Startup |
|---|---|
| Vulkan | ~410 ms |
| DX12 with FXC (default here) | ~755 ms |
| DX12 with DXC | ~510 ms |

On Vulkan, naga's part is about 5 ms for vello_gpu, and the driver keeps
compiled pipelines between runs, so Vulkan gains little. Metal gains on a
first launch, when there's no driver cache yet. The background, and the
cheaper DXC switch, are in
[GPU.md](../crates/scenery_present/GPU.md#precompiling-shaders-and-pipelines).

**What Rune does.** Rune ships precompiled DXBC (FXC's output) for its
built-in DX12 shaders and metallibs for Metal. Each is keyed by a hash of
its WGSL, with line endings normalised, and a tool (`regen_dxbc`)
rebuilds them. Tests fail when a shader changes without its precompiled
copy. Its changelog reports, for example, its layer blur's first use falling
from 302–395 ms to 4–9 ms. It uses a vendored wgpu-hal patch to load them.

**Fixes.**

- **Build time, ours:** naga → HLSL → DXC at build time, keyed by a hash of
  the WGSL, falling back to compiling at run time on a mismatch. Loading the
  result needs either wgpu's passthrough shaders
  (`create_shader_module_passthrough`), which don't yet support bind groups
  on DX12 (see [architecture.md](architecture.md)), or a wgpu-hal patch that
  fills its shader cache, which is keyed by the HLSL text.
- **Wait:** wgpu issues #9052 and #8526 cover DX12 shader caching and may
  make this unnecessary.

Recommended: later. Vulkan is our default and doesn't need it. Switching
DX12 to DXC already recovers most of the gap.

## 6. Vello's own shaders can't be precompiled

Most of the shaders compiled at launch are Vello's. Vello builds its shader
modules from WGSL itself, inside `WgpuEngine` (`create_shader_module_trusted`),
so precompiling ours (5) doesn't cover them. Taking them over needs a Vello
change: a hook to supply precompiled modules, through a fork or an upstream
feature, once wgpu can load precompiled DX12 shaders with bind groups. No
upstream Vello issue for this has been found yet; link it here when one is.
