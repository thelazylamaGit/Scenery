# scenery_present

Shows `scenery_render` display lists in a window, drawn by any backend, on
the GPU or the CPU. It knows nothing of what it draws, nor of the library
that opened the window: a `Presenter` is opened on anything with
`raw-window-handle`'s handles, and given a `Frame` (a size in pixels and
what changed) whenever one is due, with a closure that paints it. The
presenter tells the closure which areas it will draw, so only those are
painted.
[`scenery_ui_winit`](../scenery_ui_winit/README.md) does so for winit's
windows.

Four backends, each a feature of the same name; a build holds only those it
enables:

- `wgpu` (the default) draws simple shapes with `scenery_render_wgpu`'s
  instanced pipeline and the rest with `vello_gpu`;
- `vello_gpu` draws everything with `vello_gpu`;
- `vello` with classic Vello;
- `vello_cpu` on the CPU, shown through softbuffer, with no GPU at all.
  `vello_cpu_multithreading` draws on worker threads too. Only what changed
  is painted and drawn, where the window's buffer still holds the last frame, and
  copied to the window.

With one built, it's `Backend::default()`. With several (Cargo unifies the
features crates in one build enable), the first of `Wgpu`, `VelloGpu`,
`Vello` and `VelloCpu` is. Each renderer is made on the first frame that
needs it.

Which GPU backend opens (Vulkan first, then DX12, then GL), the Vulkan
pipeline cache and the `SCENERY_STARTUP_TIMING` report are described, with
how to change them, in [GPU.md](GPU.md).
