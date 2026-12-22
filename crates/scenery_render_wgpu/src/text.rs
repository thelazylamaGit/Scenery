//! Glyph runs drawn from the atlas: [`Text`] turns a run into image
//! instances, and [`AtlasTexture`] keeps the texture they read in step
//! with the atlas.

use kurbo::{Affine, Point};
use scenery_atlas::glyph::{GlyphKey, Rasteriser, snap};
use scenery_atlas::{Atlas, Kind, Limits};
use scenery_render::{
    Glyph, GlyphMethod, GlyphRun, GlyphStyle, GlyphTransform,
};

use crate::instance::Instance;

/// The glyphs the atlas holds and the rasteriser that makes them, kept
/// from frame to frame.
#[derive(Debug)]
pub(crate) struct Text {
    atlas: Atlas<GlyphKey>,
    rasteriser: Rasteriser,
    /// Glyph instances staged this frame.
    glyphs: usize,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            atlas: Atlas::new(Limits::default()),
            rasteriser: Rasteriser::new(),
            glyphs: 0,
        }
    }
}

impl Text {
    /// Lets the atlas grow to `side` texels, the device's limit. Called
    /// before anything is stored.
    pub fn set_max_side(&mut self, side: u32) {
        self.atlas = Atlas::new(Limits {
            max: side,
            ..Limits::default()
        });
    }

    /// Starts a frame.
    pub fn begin_frame(&mut self) {
        self.atlas.begin_frame();
        self.glyphs = 0;
    }

    /// Ends a frame: one step of eviction, if the atlas holds too much.
    pub fn end_frame(&mut self) {
        self.atlas.trim();
    }

    /// Appends `run`'s glyphs to `out` as image instances and returns
    /// `true`, or returns `false`, appending nothing, if the atlas can't
    /// draw it: it doesn't ask for the atlas, is stroked, isn't upright
    /// at one scale, has a glyph with a transform of its own, is too large
    /// or in a font with colour glyphs, or doesn't fit. None of these
    /// depend on where the run is, so moving it never changes how it's
    /// drawn.
    pub fn stage(
        &mut self,
        run: &GlyphRun<'_>,
        glyphs: &[Glyph],
        out: &mut Vec<Instance>,
    ) -> bool {
        if run.method != GlyphMethod::Atlas
            || !matches!(run.style, GlyphStyle::Fill)
            || glyphs.iter().any(|glyph| {
                glyph.transform != GlyphTransform::IDENTITY
            })
        {
            return false;
        }
        let Some(scale) = upright_scale(run.transform) else {
            return false;
        };
        let size = run.font_size * scale as f32;
        let Some(face) = self.rasteriser.face(
            run.font,
            run.normalized_coords,
            size,
        ) else {
            return false;
        };
        let start = out.len();
        for glyph in glyphs {
            let origin = run.transform
                * Point::new(glyph.x.into(), glyph.y.into());
            let at = snap(origin.x, origin.y);
            let Some(tile) = self.rasteriser.glyph(
                &mut self.atlas,
                &face,
                glyph.id,
                at.subpixel,
            ) else {
                out.truncate(start);
                return false;
            };
            if !tile.is_empty() {
                out.push(Instance::image(
                    at.x + i32::from(tile.offset[0]),
                    at.y + i32::from(tile.offset[1]),
                    &tile,
                    glyph.color,
                    true,
                ));
            }
        }
        self.glyphs += out.len() - start;
        true
    }

    /// The atlas, for its uploads and counts.
    pub fn atlas(&self) -> &Atlas<GlyphKey> {
        &self.atlas
    }

    /// The atlas, to clear its uploads once written.
    pub fn atlas_mut(&mut self) -> &mut Atlas<GlyphKey> {
        &mut self.atlas
    }

    /// Glyph instances staged this frame.
    pub fn glyphs(&self) -> usize {
        self.glyphs
    }
}

/// The scale of `transform` if it only scales, evenly and without a flip,
/// and moves: the window's scale factor and a place.
fn upright_scale(transform: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = transform.as_coeffs();
    // Products of an even scale and a turn of nothing can leave rounding
    // in the last bits.
    let tolerance = a.abs() * 1e-9;
    (a > 0.0
        && a.is_finite()
        && (a - d).abs() <= tolerance
        && b.abs() <= tolerance
        && c.abs() <= tolerance)
        .then_some(a)
}

/// The texture the image kind reads: the atlas's mask page, one byte a
/// texel. Grown when the page grows, by copying what it holds into the
/// larger texture; written where the atlas has new images.
#[derive(Debug)]
pub(crate) struct AtlasTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Its side, zero for the placeholder made before the first glyph.
    side: u32,
    /// Changes whenever the texture is replaced, so the bind group holding
    /// it is made again.
    pub version: u64,
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

fn mask_texture(device: &wgpu::Device, side: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scenery atlas"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl AtlasTexture {
    /// A one-texel placeholder, so the bind group has a texture before
    /// the atlas holds anything.
    pub fn new(device: &wgpu::Device) -> Self {
        let texture = mask_texture(device, 1);
        let view = texture.create_view(&Default::default());
        Self {
            texture,
            view,
            side: 0,
            version: 0,
        }
    }

    /// The view the image kind reads.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Its side in texels, zero before the first glyph.
    pub fn side(&self) -> u32 {
        self.side
    }

    /// Grows the texture to the atlas's page, copying what it held, and
    /// writes the atlas's new images, then forgets them. The copy is
    /// submitted first, so the writes, which go ahead of the next submit,
    /// land after it.
    pub fn sync(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut Atlas<GlyphKey>,
    ) {
        let side = atlas.page_size(Kind::Mask);
        if side > self.side {
            let texture = mask_texture(device, side);
            if self.side > 0 {
                let mut encoder = device.create_command_encoder(
                    &wgpu::CommandEncoderDescriptor {
                        label: Some("scenery atlas growth"),
                    },
                );
                encoder.copy_texture_to_texture(
                    self.texture.as_image_copy(),
                    texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: self.side,
                        height: self.side,
                        depth_or_array_layers: 1,
                    },
                );
                queue.submit([encoder.finish()]);
            }
            self.view = texture.create_view(&Default::default());
            self.texture = texture;
            self.side = side;
            self.version += 1;
        }
        for (tile, bytes) in atlas.uploads() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: tile.x.into(),
                        y: tile.y.into(),
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(tile.width.into()),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: tile.width.into(),
                    height: tile.height.into(),
                    depth_or_array_layers: 1,
                },
            );
        }
        atlas.clear_uploads();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use peniko::{Blob, Color, FontData};

    use super::*;

    const FIRA: &[u8] = include_bytes!(
        "../../scenery_text/fonts/FiraSans-Regular.ttf"
    );

    fn run<'a>(
        font: &'a FontData,
        transform: Affine,
        method: GlyphMethod,
    ) -> GlyphRun<'a> {
        GlyphRun {
            transform,
            font,
            font_size: 16.0,
            normalized_coords: &[],
            style: GlyphStyle::Fill,
            method,
        }
    }

    /// 'H', 'i' and a space in Fira Sans.
    fn hi() -> [Glyph; 3] {
        [113, 491, 2].map(|id| Glyph::new(id, 0.0, 0.0, Color::WHITE))
    }

    fn staged(
        text: &mut Text,
        run: &GlyphRun<'_>,
    ) -> Option<Vec<Instance>> {
        let mut out = Vec::new();
        let mut glyphs = hi();
        for (i, glyph) in glyphs.iter_mut().enumerate() {
            glyph.x = i as f32 * 10.0;
        }
        text.stage(run, &glyphs, &mut out).then_some(out)
    }

    #[test]
    fn upright_runs_become_one_instance_per_inked_glyph() {
        let font = FontData::new(Blob::new(Arc::new(FIRA)), 0);
        let mut text = Text::default();
        text.begin_frame();
        let at = Affine::translate((100.25, 50.0));
        let instances =
            staged(&mut text, &run(&font, at, GlyphMethod::Atlas))
                .expect("drawn from the atlas");
        // The space draws nothing.
        assert_eq!(instances.len(), 2);
        assert_eq!(text.glyphs(), 2);
        for instance in &instances {
            // Boxes on whole pixels: corners at whole coordinates.
            let [.., x, y] = instance.transform;
            let [w, h] = instance.half;
            assert_eq!((x - w).fract(), 0.0);
            assert_eq!((y - h).fract(), 0.0);
        }
    }

    #[test]
    fn a_scale_factor_is_part_of_the_size_not_a_reason_to_fall_back()
    {
        let font = FontData::new(Blob::new(Arc::new(FIRA)), 0);
        let mut text = Text::default();
        text.begin_frame();
        let one = staged(
            &mut text,
            &run(&font, Affine::IDENTITY, GlyphMethod::Atlas),
        )
        .unwrap();
        let two = staged(
            &mut text,
            &run(&font, Affine::scale(2.0), GlyphMethod::Atlas),
        )
        .unwrap();
        assert!(two[0].half[1] > one[0].half[1] * 1.5);
    }

    #[test]
    fn runs_the_atlas_cant_draw_fall_back_whole() {
        let font = FontData::new(Blob::new(Arc::new(FIRA)), 0);
        let mut text = Text::default();
        text.begin_frame();
        let atlas = |t| run(&font, t, GlyphMethod::Atlas);
        let stroke = kurbo::Stroke::new(1.0);
        for refused in [
            run(&font, Affine::IDENTITY, GlyphMethod::Vector),
            atlas(Affine::rotate(0.1)),
            atlas(Affine::skew(0.2, 0.0)),
            atlas(Affine::scale_non_uniform(1.0, 2.0)),
            atlas(Affine::FLIP_X),
            // 160 px.
            atlas(Affine::scale(10.0)),
            GlyphRun {
                style: GlyphStyle::Stroke(&stroke),
                ..atlas(Affine::IDENTITY)
            },
        ] {
            assert!(
                staged(&mut text, &refused).is_none(),
                "{refused:?}"
            );
        }
        let mut out = Vec::new();
        let turned = Glyph {
            transform: GlyphTransform::from_affine(Affine::rotate(
                0.5,
            )),
            ..hi()[0]
        };
        assert!(!text.stage(
            &atlas(Affine::IDENTITY),
            &[turned],
            &mut out
        ));
        assert!(out.is_empty());
        assert_eq!(text.glyphs(), 0);
    }

    #[test]
    fn moving_by_whole_pixels_needs_no_new_glyphs() {
        let font = FontData::new(Blob::new(Arc::new(FIRA)), 0);
        let mut text = Text::default();
        text.begin_frame();
        let at = |y| Affine::translate((10.5, y));
        staged(&mut text, &run(&font, at(20.0), GlyphMethod::Atlas));
        let stored = text.atlas().len();
        for scrolled in 1..30 {
            text.begin_frame();
            staged(
                &mut text,
                &run(
                    &font,
                    at(20.0 - f64::from(scrolled)),
                    GlyphMethod::Atlas,
                ),
            )
            .unwrap();
            assert_eq!(text.atlas().misses(), 0);
        }
        assert_eq!(text.atlas().len(), stored);
    }
}
