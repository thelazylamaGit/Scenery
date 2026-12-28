//! A fingerprint of everything a frame's `DisplayList` holds, so a change
//! to authoring or painting can be shown to paint the same frames: every
//! backend draws a frame from its list alone.

use std::fmt::Write as _;
use std::hash::Hasher;

use scenery_render::{DisplayList, Item};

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

/// Hashes every item in paint order. Fonts are identified by their bytes
/// rather than their blob id, which depends on load order.
pub fn of(list: &DisplayList) -> u64 {
    let mut hasher = Fnv(0xcbf2_9ce4_8422_2325);
    hasher.write(describe(list).as_bytes());
    hasher.finish()
}

/// What [`of`] hashes, in words.
pub fn describe(list: &DisplayList) -> String {
    let mut text = String::new();
    for item in list.items() {
        match item {
            Item::Glyphs { run, glyphs } => {
                let font = run.font.data.data();
                write!(
                    text,
                    "glyphs {}:{:?}:{}:{:?}:{}:{:?}:{:?}:{:?}",
                    font.len(),
                    &font[..font.len().min(64)],
                    run.font.index,
                    run.transform,
                    run.font_size,
                    run.normalized_coords,
                    run.style,
                    glyphs,
                )
            }
            item => write!(text, "{item:?}"),
        }
        .expect("writing to a string can't fail");
    }
    text
}
