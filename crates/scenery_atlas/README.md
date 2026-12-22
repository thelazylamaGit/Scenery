# Scenery Atlas

Packs small images into texture atlases and evicts what frames stop
using, with no GPU of its own. See
[the design](../../docs/render.md#text-methods-planned-2026-12-19-decided-2026-12-22).

An `Atlas<K>` keeps images by keys it never looks inside, in one page per
texture `Kind` (today only `Mask`, one byte of coverage per texel). It
says where each image goes, holds the texels until the renderer writes
them (`uploads`, `clear_uploads`), and reports each page's size
(`page_size`), which the renderer's texture follows. A page starts at 1024
texels a side and doubles up to the device's limit, keeping what it holds
in place, so the renderer copies its old texture into the corner of the
new one; then it evicts. Eviction is least recently used by generations:
`begin_frame` starts one, an image used in a frame moves to it, and one
step (`evict_oldest`, or `trim` above the soft limit) evicts the oldest.
Nothing the current frame uses is evicted.

The `glyph` module stores glyphs: `Rasteriser::face` checks a run once (no
colour glyphs, at most 128 physical pixels per em), `snap` places an origin
on whole pixels down and quarter pixels across, and `Rasteriser::glyph`
finds the glyph or rasterises it with swash, hinted except on macOS. swash
stays inside the module; fonts are named by their bytes and variation
coordinates.
