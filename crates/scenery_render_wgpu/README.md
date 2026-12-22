# Scenery Render wgpu

Draws a [`scenery_render`](../scenery_render/README.md) display list with
one instanced wgpu pipeline for simple shapes, and `vello_gpu` for
everything else. It matches Vello closely. See
[the design](../../docs/render.md).

Each frame is split into runs in paint order. Rectangles, with a radius
per corner fitted as CSS fits them, circles and segments that the shape
pipeline can draw exactly become 64-byte instances of one kind, a rounded
box (circles and segments are boxes, as in GPUI's quad), with colours
packed as Vello packs them;
one instanced draw per run. Linear, radial and sweep gradient fills
are instanced too: a per-frame table holds each one's map, geometry and
stops, and the shader interpolates the stops per pixel. Radial gradients
between two centres, dashed outlines, bevelled corners, paths, text and
anything else go to `vello_gpu`, which draws each run straight into the
target over what's under it. Items are ordered by what they overlap, so
runs merge where nothing between them overlaps. Since that reorders
items, each carries the clips open around it, and the shape pipeline
tests each pixel against them with antialiased edges: any number of sharp
rectangles aligned with the screen, which narrow to one, and one box that
is turned, rounded or a mask. A mask's soft edge is computed in the shader
too (Vello's blurred rounded rectangle, ported). Shapes go to Vello, which
gets the clips as layers, inside a path clip, a second such box, or a mask
whose items overlap where it fades them, which only layers fade as one
group. Items off the frame or outside their clip are skipped. What follows
a `Sink::section` goes in runs after those before it, so a host's controls,
drawn over a movie, don't have the movie's paths prepared again when they
change, nor theirs by the movie.

Glyph runs that ask for the atlas (`GlyphMethod::Atlas`, as
`scenery_ui`'s text does) are drawn, with the default `text-atlas`
feature, as instances of the shape pipeline too: one image per glyph,
read exactly from an R8 texture that `scenery_atlas` packs, hinted except
on macOS, with origins snapped to whole pixels down and quarter pixels
across, so text moved by whole pixels needs no new glyphs. They batch with
the boxes around them and share their clips and masks. Their coverage can be
corrected for gamma and contrast as Windows Terminal corrects it
(`Renderer::set_text_correction`, off by default). Runs the atlas can't draw (turned,
skewed, scaled unevenly, stroked, over 128 pixels, or in a font with
colour glyphs) go to `vello_gpu`, whatever their position.

`Renderer::render(device, queue, frame, target)` draws into an
`Rgba8Unorm` texture (`TARGET_FORMAT`) with `RENDER_ATTACHMENT` usage.
`vello_gpu` makes each path's strips on the CPU, so frames with many long
strokes cost more CPU than with Vello alone, which rasterises in compute
shaders: about 20 to 25 µs per stroke spanning a 1080p frame. A run is
prepared again only when something in it changes, so still text and paths
cost little. Edges are antialiased from the pixel's footprint
in each shape's own space: boxes by exact per-axis coverage, round edges
along their normals. `tests/against_vello.rs` compares every kind with
Vello on the machine's GPU (skipped without one).

To see what a scene costs and why, `draws_instanced(item)` says which
pipeline draws an item, and `Renderer::stats()` how the last frame was
split: instances, `vello_gpu` items and runs, how many runs were
reused, and the atlas's glyphs, hits, misses and texture size.
