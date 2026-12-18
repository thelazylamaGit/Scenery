//! [`Shadows`]: the frame's box shadows' records, which the shadow kind
//! reads.
//!
//! A shadow's instance holds its blurred shape, its blur, its colour and
//! its side; the record holds what doesn't fit: the shape's corner radii
//! and the box casting it.

use bytemuck::{Pod, Zeroable};
use kurbo::{RoundedRectRadii, Vec2};
use scenery_render::CastShadow;

/// What a shadow's instance doesn't hold, as the shader reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct Record {
    /// The blurred shape's corner radii: top left, top right, bottom
    /// right, bottom left.
    pub radii: [f32; 4],
    /// The box casting the shadow, `[x0, y0, x1, y1]`.
    pub caster: [f32; 4],
    /// Its corner radii, in the same order.
    pub caster_radii: [f32; 4],
}

const _: () = assert!(size_of::<Record>() == 48);

/// The frame's shadow records. Rebuilt every frame; it keeps its
/// allocation.
#[derive(Debug, Default)]
pub(crate) struct Shadows {
    records: Vec<Record>,
}

impl Shadows {
    pub fn reset(&mut self) {
        self.records.clear();
    }

    /// Adds `cast`'s record, returning its index.
    /// Adds `cast`'s record, its caster moved by `-centre` into the
    /// instance's space, centred on the blurred shape.
    pub fn push(&mut self, cast: &CastShadow, centre: Vec2) -> u32 {
        let rect = cast.caster.rect() - centre;
        self.records.push(Record {
            // The blur rounds each quarter on its own (`shadow.wgsl`).
            radii: radii(cast.shape.limited_radii()),
            caster: [rect.x0, rect.y0, rect.x1, rect.y1]
                .map(|v| v as f32),
            caster_radii: radii(cast.caster.radii()),
        });
        u32::try_from(self.records.len() - 1)
            .expect("a frame holds under 2^32 shadows")
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }
}

fn radii(radii: RoundedRectRadii) -> [f32; 4] {
    [
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ]
    .map(|r| r as f32)
}
