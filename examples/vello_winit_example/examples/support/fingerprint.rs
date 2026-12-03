//! A fingerprint of everything a `vello::Scene` encodes, so two renderers
//! can be shown to produce the same frames without a GPU: equal encodings
//! rasterise to equal pixels.

use std::fmt::Write as _;
use std::hash::Hasher;

/// FNV-1a: stable across runs and platforms, unlike `DefaultHasher`.
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte))
                .wrapping_mul(0x100_0000_01b3);
        }
    }
}

/// Hashes every stream of the scene's encoding. Fonts are identified by
/// their bytes rather than their blob id, which depends on load order.
pub fn of(scene: &vello::Scene) -> u64 {
    let encoding = scene.encoding();
    let mut hasher = Fnv(0xcbf2_9ce4_8422_2325);
    hasher.write(bytemuck::cast_slice(&encoding.path_tags));
    hasher.write(bytemuck::cast_slice(&encoding.path_data));
    hasher.write(bytemuck::cast_slice(&encoding.draw_tags));
    hasher.write(bytemuck::cast_slice(&encoding.draw_data));
    hasher.write(bytemuck::cast_slice(&encoding.transforms));
    hasher.write(bytemuck::cast_slice(&encoding.styles));
    let resources = &encoding.resources;
    let mut text = String::new();
    write!(
        text,
        "{:?}{:?}{:?}{}",
        resources.glyphs,
        resources.normalized_coords,
        resources.color_stops,
        resources.patches.len(),
    )
    .unwrap();
    for run in &resources.glyph_runs {
        let font = run.font.data.data();
        write!(
            text,
            "|{}:{:?}:{}:{:?}:{:?}:{:?}:{}:{:?}:{:?}:{:?}:{:?}:{:?}:{:?}",
            font.len(),
            &font[..font.len().min(64)],
            run.font.index,
            run.transform,
            run.glyph_transform,
            run.brush_transform,
            run.font_size,
            run.font_embolden,
            run.hint,
            run.normalized_coords,
            run.glyphs,
            run.stream_offsets,
            run.style,
        )
        .unwrap();
    }
    write!(
        text,
        "{} {} {} {} {}",
        encoding.n_paths,
        encoding.n_path_segments,
        encoding.n_clips,
        encoding.n_open_clips,
        encoding.flags
    )
    .unwrap();
    hasher.write(text.as_bytes());
    hasher.finish()
}
