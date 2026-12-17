# Scenery Render Vello Common

Draws [`scenery_render`](../scenery_render/README.md) frames with Vello's
sparse-strip renderers, `vello_cpu` and `vello_gpu`, which share one
drawing API. Not used directly: `scenery_render_vello_cpu` builds on it,
and the planned `vello_gpu` backend will (see
[render.md](../../docs/render.md)).

`Canvas` is the `Sink`, written once for both: rectangles, circles and
segments are built into one reused path at Vello's 0.1 tolerance, sharp
rectangles take the rectangle fast path, masks are layers composited with
`DestIn` or `DestOut`, and glyph hinting is off to match Vello. It draws
into a `Context`: the methods both renderers have, implemented by each
backend for its renderer and glyph caches.
