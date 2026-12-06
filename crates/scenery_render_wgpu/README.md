# Scenery Render wgpu

Draws a [`scenery_render`](../scenery_render/README.md) display list with
one instanced wgpu pipeline for simple shapes, and Vello for everything
else. It draws and matches Vello closely; whether it becomes the default
is decided by measurement. See
[the design](../../docs/render.md).

Each frame is split into runs in paint order. Rectangles with one corner
radius, circles and segments that the shape pipeline can draw exactly
become 60-byte instances of one kind, a rounded box (circles and segments
are boxes, as in GPUI's quad), with colours packed as Vello packs them;
one instanced draw per run. Gradient fills (for now), dashed outlines,
bevelled corners, paths, text and anything else go to a Vello renderer
the caller lends. Items are ordered by what they overlap, so Vello
content that isn't over a shape is drawn first, straight into the target,
and only content over shapes goes through a scratch texture composited in
order. A frame that clips is drawn by Vello alone for now, since that
reordering would move items out of their clips. Items off the frame are
skipped, and a frame can carry a Vello overlay drawn last (a host's
controls).

`Renderer::render(device, queue, vello, frame, target)` draws into an
`Rgba8Unorm` texture (`TARGET_FORMAT`) with `RENDER_ATTACHMENT` and
`STORAGE_BINDING` usage. Edges are antialiased from the pixel's footprint
in each shape's own space: boxes by exact per-axis coverage, round edges
along their normals. `tests/against_vello.rs` compares every kind with
Vello on the machine's GPU (skipped without one).

To see what a scene costs and why, `draws_instanced(item)` says which
pipeline draws an item, and `Renderer::stats()` how the last frame was
split: instances, Vello items, runs, and runs through the scratch texture.
