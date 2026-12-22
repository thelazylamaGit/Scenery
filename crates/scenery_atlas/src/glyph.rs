//! Glyphs in the atlas: what one is kept by, where its origin snaps to,
//! and its pixels, swash's greyscale coverage.
//!
//! A run is checked once ([`Rasteriser::face`]); each of its glyphs is then
//! snapped ([`snap`]) and looked up or rasterised ([`Rasteriser::glyph`]).
//! swash stays inside this module: a font is named by its bytes (its
//! blob's id and its index in it) and its variation coordinates.
//!
//! # Examples
//!
//! ```
//! use peniko::{Blob, FontData};
//! use scenery_atlas::glyph::{Rasteriser, snap};
//! use scenery_atlas::{Atlas, Limits};
//!
//! # let bytes: &[u8] = include_bytes!("../../scenery_text/fonts/FiraSans-Regular.ttf");
//! let font = FontData::new(Blob::new(std::sync::Arc::new(bytes)), 0);
//! let mut atlas = Atlas::new(Limits::default());
//! let mut glyphs = Rasteriser::new();
//!
//! atlas.begin_frame();
//! let face = glyphs.face(&font, &[], 16.0).expect("a plain face, small");
//! let at = snap(10.3, 20.6);
//! assert_eq!((at.x, at.y, at.subpixel), (10, 21, 1));
//! let tile = glyphs.glyph(&mut atlas, &face, 36, at.subpixel);
//! assert!(tile.is_some_and(|tile| !tile.is_empty()));
//! ```

use std::fmt;

use peniko::FontData;
use rustc_hash::FxHashMap;
use swash::scale::image::{Content, Image as Raster};
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Format, Vector};

use crate::{Atlas, Image, Kind, Tile};

/// How many horizontal positions within a pixel a glyph is rasterised at,
/// as glifo's atlas does: a quarter pixel apart.
pub const SUBPIXEL_STEPS: u8 = 4;

/// The largest size the atlas keeps glyphs of, in physical pixels per
/// em, as glifo's atlas: larger ones take too much room to be worth it.
pub const MAX_SIZE: f32 = 128.0;

/// What a glyph's image is kept by: two equal keys rasterise to the same
/// pixels. After glifo's (`glifo/src/atlas/key.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    /// The font's blob.
    font: u64,
    /// The face's index in it.
    index: u32,
    /// The variation coordinates' number in the rasteriser, zero for none.
    coords: u32,
    glyph: u32,
    /// The size in physical pixels per em, as `f32` bits.
    size: u32,
    /// The horizontal position within the pixel, in quarters.
    subpixel: u8,
    hinted: bool,
}

/// Where a glyph whose origin falls at a point is drawn: on whole pixels
/// vertically and quarters horizontally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapped {
    /// The whole pixel left of the origin.
    pub x: i32,
    /// The baseline's row.
    pub y: i32,
    /// The quarters past `x` the origin lies at, `0..SUBPIXEL_STEPS`.
    pub subpixel: u8,
}

/// Snaps a glyph's origin at `(x, y)` physical pixels: `x` to the nearest
/// quarter, `y` to the nearest whole pixel. Moving text by whole pixels,
/// as scrolling does, then needs no new glyph images.
/// Halves round up.
#[must_use]
pub fn snap(x: f64, y: f64) -> Snapped {
    let steps = i64::from(SUBPIXEL_STEPS);
    let quarters = nearest(x * steps as f64);
    Snapped {
        x: quarters.div_euclid(steps) as i32,
        y: nearest(y) as i32,
        subpixel: quarters.rem_euclid(steps) as u8,
    }
}

/// `v` rounded to the nearest whole number, halves up. `f64::round` is a
/// call into a software routine without SSE4.1, a third of the cost of
/// snapping; a truncating conversion isn't.
fn nearest(v: f64) -> i64 {
    let up = v + 0.5;
    let truncated = up as i64;
    // Truncation goes towards zero: below zero, one more down to floor.
    truncated - i64::from((truncated as f64) > up)
}

/// A run's font, coordinates and size, checked for the atlas.
#[derive(Debug, Clone, Copy)]
pub struct Face<'a> {
    font: &'a FontData,
    coords: &'a [i16],
    coords_id: u32,
    size: f32,
}

/// Where outlines come from, then bitmap strikes for faces that have only
/// those. Colour glyphs are left to other methods ([`Rasteriser::face`]).
const SOURCES: [Source; 2] =
    [Source::Outline, Source::Bitmap(StrikeWith::BestFit)];

/// Tables that hold colour glyphs: layered outlines, colour bitmaps, SVG.
const COLOUR_TABLES: [&[u8; 4]; 4] =
    [b"COLR", b"CBDT", b"sbix", b"SVG "];

/// Rasterises glyphs into an [`Atlas`] with swash, keeping what it needs
/// between glyphs: the scaler's per-face state, the numbers it gives
/// variation coordinates, and which fonts have colour glyphs.
pub struct Rasteriser {
    context: ScaleContext,
    hinting: bool,
    /// Variation coordinates by number, from one.
    coords: FxHashMap<Box<[i16]>, u32>,
    /// Whether each face (blob, index) has colour glyphs.
    colour: FxHashMap<(u64, u32), bool>,
    /// Reused for every glyph.
    image: Raster,
}

impl fmt::Debug for Rasteriser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rasteriser")
            .field("hinting", &self.hinting)
            .field("coords", &self.coords.len())
            .field("faces", &self.colour.len())
            .finish_non_exhaustive()
    }
}

impl Default for Rasteriser {
    fn default() -> Self {
        Self::new()
    }
}

impl Rasteriser {
    /// A rasteriser hinting as the platform's own text does: on Windows
    /// and Linux, not on macOS.
    #[must_use]
    pub fn new() -> Self {
        Self::with_hinting(!cfg!(target_os = "macos"))
    }

    /// A rasteriser that hints glyphs, or doesn't.
    #[must_use]
    pub fn with_hinting(hinting: bool) -> Self {
        Self {
            context: ScaleContext::new(),
            hinting,
            coords: FxHashMap::default(),
            colour: FxHashMap::default(),
            image: Raster::new(),
        }
    }

    /// Whether glyphs are hinted.
    #[must_use]
    pub fn hinting(&self) -> bool {
        self.hinting
    }

    /// `font` with variation coordinates `coords` at `size` physical
    /// pixels per em, or `None` if the atlas doesn't draw it: a size over
    /// [`MAX_SIZE`] or not above zero, a font swash can't read, or one
    /// with colour glyphs, which greyscale images would lose.
    pub fn face<'a>(
        &mut self,
        font: &'a FontData,
        coords: &'a [i16],
        size: f32,
    ) -> Option<Face<'a>> {
        if !(size > 0.0 && size <= MAX_SIZE) {
            return None;
        }
        let colour = *self
            .colour
            .entry((font.data.id(), font.index))
            .or_insert_with(|| {
                swash::FontRef::from_index(
                    font.data.data(),
                    font.index as usize,
                )
                .is_none_or(|face| {
                    COLOUR_TABLES.iter().any(|tag| {
                        face.table(swash::tag_from_bytes(tag))
                            .is_some()
                    })
                })
            });
        if colour {
            return None;
        }
        let coords_id = if coords.is_empty() {
            0
        } else if let Some(&id) = self.coords.get(coords) {
            id
        } else {
            let id = u32::try_from(self.coords.len() + 1)
                .expect("under 2^32 sets of variation coordinates");
            self.coords.insert(coords.into(), id);
            id
        };
        Some(Face {
            font,
            coords,
            coords_id,
            size,
        })
    }

    /// Where glyph `glyph` of `face` is in `atlas`, drawn `subpixel`
    /// quarters right of a whole pixel: rasterised and stored first if it
    /// isn't there. `None` if it doesn't fit, or the glyph id is past what
    /// a font can hold.
    pub fn glyph(
        &mut self,
        atlas: &mut Atlas<GlyphKey>,
        face: &Face<'_>,
        glyph: u32,
        subpixel: u8,
    ) -> Option<Tile> {
        let font = face.font;
        let key = GlyphKey {
            font: font.data.id(),
            index: font.index,
            coords: face.coords_id,
            glyph,
            size: face.size.to_bits(),
            subpixel,
            hinted: self.hinting,
        };
        if let Some(tile) = atlas.get(&key) {
            return Some(tile);
        }
        let id = u16::try_from(glyph).ok()?;
        let swash_font = swash::FontRef::from_index(
            font.data.data(),
            font.index as usize,
        )?;
        // A stable id per face and coordinates, as zgui's `identity`: by
        // default each `FontRef` gets a new one, so the face's hinting
        // programs would run again for every glyph.
        let mut scaler = self
            .context
            .builder_with_id(
                swash_font,
                [
                    key.font,
                    u64::from(key.index)
                        | u64::from(key.coords) << 32,
                ],
            )
            .size(face.size)
            .hint(self.hinting)
            .normalized_coords(face.coords)
            .build();
        // Rendering adds into the image's texels, so they start cleared.
        self.image.clear();
        let drawn = Render::new(&SOURCES)
            .format(Format::Alpha)
            .offset(Vector::new(
                f32::from(subpixel) / f32::from(SUBPIXEL_STEPS),
                0.0,
            ))
            .render_into(&mut scaler, id, &mut self.image);
        let placement = self.image.placement;
        // Nothing drawn, as for a space: kept as an empty image.
        let (width, height) =
            if drawn && self.image.content == Content::Mask {
                (
                    u16::try_from(placement.width).ok()?,
                    u16::try_from(placement.height).ok()?,
                )
            } else {
                (0, 0)
            };
        let pixels = if width == 0 || height == 0 {
            &[][..]
        } else {
            &self.image.data[..]
        };
        atlas
            .insert(
                key,
                Image {
                    kind: Kind::Mask,
                    width,
                    height,
                    offset: [
                        i16::try_from(placement.left).ok()?,
                        i16::try_from(-placement.top).ok()?,
                    ],
                    pixels,
                },
            )
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use peniko::Blob;

    use super::*;
    use crate::Limits;

    const FIRA: &[u8] = include_bytes!(
        "../../scenery_text/fonts/FiraSans-Regular.ttf"
    );

    fn fira() -> FontData {
        FontData::new(Blob::new(Arc::new(FIRA)), 0)
    }

    /// The glyph id of `c` in `font`.
    fn glyph_of(font: &FontData, c: char) -> u32 {
        let face =
            swash::FontRef::from_index(font.data.data(), 0).unwrap();
        u32::from(face.charmap().map(c))
    }

    /// Glyph `c` at `size` and `subpixel`: its tile and its texels.
    fn raster(
        glyphs: &mut Rasteriser,
        atlas: &mut Atlas<GlyphKey>,
        font: &FontData,
        c: char,
        size: f32,
        subpixel: u8,
    ) -> (Tile, Vec<u8>) {
        atlas.clear_uploads();
        let face = glyphs.face(font, &[], size).unwrap();
        let tile = glyphs
            .glyph(atlas, &face, glyph_of(font, c), subpixel)
            .unwrap();
        let bytes = atlas
            .uploads()
            .next()
            .map(|(_, bytes)| bytes.to_vec())
            .unwrap_or_default();
        (tile, bytes)
    }

    #[test]
    fn origins_snap_to_quarters_across_and_pixels_down() {
        let at = |x, y| {
            let s = snap(x, y);
            (s.x, s.y, s.subpixel)
        };
        assert_eq!(at(10.0, 5.0), (10, 5, 0));
        assert_eq!(at(10.24, 5.49), (10, 5, 1));
        assert_eq!(at(10.5, 5.5), (10, 6, 2));
        // The last quarter rounds up to the next pixel.
        assert_eq!(at(10.9, 5.0), (11, 5, 0));
        assert_eq!(at(-0.3, -0.6), (-1, -1, 3));
        // Moving by whole pixels changes only the pixel.
        assert_eq!(
            snap(110.3, 7.0).subpixel,
            snap(10.3, 7.0).subpixel
        );
    }

    #[test]
    fn glyphs_are_rasterised_once_and_found_after() {
        let font = fira();
        let mut atlas = Atlas::new(Limits::default());
        let mut glyphs = Rasteriser::with_hinting(true);
        atlas.begin_frame();
        let (tile, bytes) =
            raster(&mut glyphs, &mut atlas, &font, 'g', 16.0, 0);
        assert!(!tile.is_empty());
        assert_eq!(
            bytes.len(),
            usize::from(tile.width * tile.height)
        );
        // A descender: its image reaches below the baseline.
        assert!(tile.offset[1] + tile.height as i16 > 0);
        assert!(bytes.contains(&255));
        let (again, _) =
            raster(&mut glyphs, &mut atlas, &font, 'g', 16.0, 0);
        assert_eq!(again, tile);
        assert_eq!((atlas.hits(), atlas.misses()), (1, 1));
        // A space has nothing to draw, and is kept so.
        let (space, bytes) =
            raster(&mut glyphs, &mut atlas, &font, ' ', 16.0, 0);
        assert!(space.is_empty() && bytes.is_empty());
    }

    #[test]
    fn hinting_changes_the_pixels() {
        let font = fira();
        let mut atlas = Atlas::new(Limits::default());
        atlas.begin_frame();
        let mut hinted = Rasteriser::with_hinting(true);
        let mut unhinted = Rasteriser::with_hinting(false);
        let a = raster(&mut hinted, &mut atlas, &font, 'e', 13.0, 0);
        let b =
            raster(&mut unhinted, &mut atlas, &font, 'e', 13.0, 0);
        // Two entries: the key says whether it was hinted.
        assert_eq!(atlas.len(), 2);
        assert_ne!(a, b);
    }

    #[test]
    fn each_quarter_pixel_is_an_image_of_its_own() {
        let font = fira();
        let mut atlas = Atlas::new(Limits::default());
        atlas.begin_frame();
        let mut glyphs = Rasteriser::with_hinting(false);
        let images: Vec<(Tile, Vec<u8>)> = (0..SUBPIXEL_STEPS)
            .map(|subpixel| {
                raster(
                    &mut glyphs,
                    &mut atlas,
                    &font,
                    'l',
                    16.0,
                    subpixel,
                )
            })
            .collect();
        assert_eq!(atlas.len(), usize::from(SUBPIXEL_STEPS));
        for (i, a) in images.iter().enumerate() {
            for b in &images[i + 1..] {
                assert_ne!(
                    a.1, b.1,
                    "two quarters drew the same pixels"
                );
            }
        }
        // Moved, not reshaped: each holds the same coverage, further right.
        // (A coverage-weighted centre moves only roughly with the origin,
        // so the test asks no more than that.)
        let total = |(_, bytes): &(Tile, Vec<u8>)| {
            bytes.iter().map(|&b| f64::from(b)).sum::<f64>()
        };
        let centre = |image: &(Tile, Vec<u8>)| {
            let (tile, bytes) = image;
            let width = usize::from(tile.width);
            let moments: f64 = bytes
                .iter()
                .enumerate()
                .map(|(i, &b)| {
                    ((i % width) as f64 + f64::from(tile.offset[0]))
                        * f64::from(b)
                })
                .sum();
            moments / total(image)
        };
        for pair in images.windows(2) {
            let ratio = total(&pair[1]) / total(&pair[0]);
            assert!(
                (ratio - 1.0).abs() < 0.01,
                "coverage changed {ratio}"
            );
            assert!(centre(&pair[1]) > centre(&pair[0]));
        }
    }

    #[test]
    fn a_new_scale_makes_new_images_and_the_old_are_evicted() {
        let font = fira();
        let mut atlas = Atlas::new(Limits {
            soft_texels: 0,
            ..Limits::default()
        });
        let mut glyphs = Rasteriser::with_hinting(true);
        atlas.begin_frame();
        let (small, _) =
            raster(&mut glyphs, &mut atlas, &font, 'H', 16.0, 0);
        // The window moves to a screen at twice the scale.
        atlas.begin_frame();
        let (large, _) =
            raster(&mut glyphs, &mut atlas, &font, 'H', 32.0, 0);
        assert!(large.height > small.height * 3 / 2);
        assert_eq!(atlas.len(), 2);
        atlas.trim();
        assert_eq!(atlas.len(), 1);
        assert_eq!(atlas.misses(), 1);
    }

    #[test]
    fn faces_the_atlas_cant_draw_are_turned_away() {
        let font = fira();
        let mut glyphs = Rasteriser::new();
        assert!(glyphs.face(&font, &[], 16.0).is_some());
        assert!(glyphs.face(&font, &[], MAX_SIZE).is_some());
        assert!(glyphs.face(&font, &[], MAX_SIZE + 1.0).is_none());
        assert!(glyphs.face(&font, &[], 0.0).is_none());
        assert!(glyphs.face(&font, &[], f32::NAN).is_none());
        let junk = FontData::new(Blob::new(Arc::new([0_u8; 16])), 0);
        assert!(glyphs.face(&junk, &[], 16.0).is_none());
    }

    #[test]
    fn variation_coordinates_are_part_of_the_key() {
        let font = fira();
        let mut glyphs = Rasteriser::new();
        let plain = glyphs.face(&font, &[], 16.0).unwrap();
        let bold = glyphs.face(&font, &[8192], 16.0).unwrap();
        let again = glyphs.face(&font, &[8192], 16.0).unwrap();
        assert_eq!(plain.coords_id, 0);
        assert_ne!(bold.coords_id, plain.coords_id);
        assert_eq!(again.coords_id, bold.coords_id);
    }
}
