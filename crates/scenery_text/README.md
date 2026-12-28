# scenery_text

Renderer-independent font shaping/layout for animated text. Parley resolves
glyphs, kerning, bidirectional runs, clusters, font metrics and line breaking.
There is no window, scene, GPU or second timeline here.

`FontSystem` owns shared font/layout contexts, and starts with no fonts.
Applications register font files with `register_font`, or, with the
`system-fonts` feature, start from the fonts installed on the computer
(`FontSystem::with_system_fonts`). A style's family is a list as CSS writes it,
`"Inter, system-ui"`: each letter is drawn with the first family that has it,
then with the system's. Without the system's fonts, the first font registered
stands for `system-ui`, and letters no font has are drawn as boxes.

`fonts` holds the application's fonts, which scenes, the player and
`scenery_ui` windows start from: `fonts::register` adds a file for all of them,
`fonts::use_system_fonts` the computer's, and `fonts::snapshot` is a
`FontSystem` with them. With the `fira-sans` feature, Fira Sans Regular is there
without registering it; `BUILT_IN` and `BUILT_IN_FILE` in
[fonts.rs](src/fonts.rs) are where to change it for another. A file registered
twice is kept once.

`FIRA_SANS_REGULAR`, `FIRA_SANS_BOLD`, `FIRA_SANS_ITALIC` and
`FIRA_SANS_BOLD_ITALIC` are the files of Fira Sans, and `FIRA_SANS` all four.
Programs hold only those they use, once each.

In debug builds, stderr says once when none of a list's families are
available, and when a registered font lacks the weight or italic asked for:
missing styles aren't imitated.

`LayoutStyle` contains layout inputs; `PreparedText` contains positioned glyph
runs, normalized variation coordinates and source cluster ranges. Font data is
Peniko `FontData`, and bounds use Kurbo, independently of Vello. Invalid numeric
styles produce empty output; `LayoutStyle::is_valid` exposes the check. Weight
is continuous and clamped to 1–1000 at layout; actual variation depends on the
font. Fira Sans's faces are static, so changing weight selects faces rather
than providing a continuous variable-font morph.

`Paragraph` keeps what the shaper worked out, for text that is wrapped to
several widths, edited or selected. It breaks into lines of another width
without shaping again, and answers where its letters are: the place under a
point, where a caret is drawn, the letters to its left and right as they are
drawn, and the boxes that highlight a range. Places are between whole letters
(grapheme clusters), with an affinity for the offsets drawn in two places, at a
wrap or a change of direction. `FontSystem::layout` gives the glyphs of one.

`LayoutCache` retains one layout per owning text object, keyed by source,
layout style and font registration revision. Paint, opacity and transforms are
deliberately absent. Animated font size/spacing/weight can require reshaping;
animated scale can reuse the layout. No frame-time benchmark is claimed.
Cache validity is currently determined by comparing input keys on rendering;
there is no setter-driven invalidation protocol. This keeps direct writes,
bindings and backward sampling correct with the existing scene model. See
[text-caching.md](../../docs/text-caching.md) for the separate renderer paint-span
cache and the reasons for keeping the current checks until richer text effects.

`TextRange` validates UTF-8 byte boundaries and holds its exact source snapshot.
Selections expand to whole shaped clusters (including ligatures); bounds are
advance/line boxes, not ink-tight outlines. A changed source disables the range
until the original source is restored, including backward seeking. Automatic
range remapping, edit matching, glyph reveal/write-in and part transforms are
future work. This source/glyph distinction is the foundation for those features;
they are not implemented here.

Typst/LaTeX math typesetting is separate from plain text shaping. A future
typesetting adapter should preserve its positioned output and semantic parts,
rather than reshape it through Parley.

## Embedded font license

The Fira Sans files in `fonts/` are distributed under the SIL Open Font License
1.1; see [FiraSans-License.txt](fonts/FiraSans-License.txt). They originate from
the Fira Sans project (Mozilla/Telefonica), copied from the Bevy Feathers font
assets distributed in `bevy_feathers` 0.20.0. The font license is separate from
this crate's MIT/Apache-2.0 code license.
