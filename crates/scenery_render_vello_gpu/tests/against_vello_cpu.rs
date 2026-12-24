//! This backend against Vello CPU, the reference: the same frames drawn
//! both ways must look the same. Both rasterise the same sparse strips,
//! but the GPU blends in floating point and the CPU in 8-bit integers, so
//! the comparison measures how much they differ. Skipped when no GPU
//! adapter is available.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kurbo::{Affine, Circle, Rect, Stroke};
use peniko::{Blob, Color, FontData, Gradient};
use scenery_render::test_util::{
    Glyphs, css_gradients, frame, several_gradients,
    stacked_gradients, stacked_in_a_round_mask,
};
use scenery_render::{
    Feather, Fill, Mask, Paint, RoundedBox, Shadow, Sink, StrokePaint,
};
use scenery_render_vello_gpu::Renderer;

type Reference = scenery_render_vello_cpu::Renderer;

const WIDTH: u16 = 160;
const HEIGHT: u16 = 120;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const BACKGROUND: Color = Color::from_rgb8(28, 28, 46);
/// The most any channel may differ from Vello CPU: both cover the same
/// strips, but the GPU blends in floating point and the CPU in 8-bit
/// integers, which round apart by a few steps (3 measured on glyphs,
/// shadows and masks).
const TOLERANCE: u8 = 4;
const FONT: &[u8] =
    include_bytes!("../../scenery_text/fonts/FiraSans-Regular.ttf");

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// This test's turn on the GPU, held until it drops.
    _turn: MutexGuard<'static, ()>,
}

/// A device of its own for one test, which has the GPU to itself until
/// the device drops: many devices made and waited on at once, as parallel
/// tests do, sometimes stall the driver.
fn gpu() -> Option<Gpu> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let instance = wgpu::Instance::new(
        wgpu::InstanceDescriptor::new_without_display_handle(),
    );
    let adapter = pollster::block_on(
        instance
            .request_adapter(&wgpu::RequestAdapterOptions::default()),
    )
    .ok()?;
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor::default()),
    )
    .ok()?;
    Some(Gpu {
        device,
        queue,
        _turn: turn,
    })
}

fn target(gpu: &Gpu) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width: u32::from(WIDTH),
            height: u32::from(HEIGHT),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// The texture's pixels, RGBA8, rows top to bottom.
fn read(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let row = u32::from(WIDTH) * 4;
    let padded =
        row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded * u32::from(HEIGHT)),
        usage: wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(
        &wgpu::CommandEncoderDescriptor::default(),
    );
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |result| {
        result.expect("the readback buffer maps");
    });
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            // A stall fails the test rather than hanging the run.
            timeout: Some(Duration::from_secs(30)),
        })
        .expect("the GPU finishes within 30 seconds");
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .expect("the readback buffer is mapped");
    mapped
        .chunks(padded as usize)
        .flat_map(|line| &line[..row as usize])
        .copied()
        .collect()
}

/// Whether this backend clears the target to the background, or draws
/// over a target already holding it.
#[derive(Clone, Copy)]
enum Init {
    Clear,
    Over,
}

/// A frame painted by `paint` and drawn by this backend over the
/// background.
fn ours(
    gpu: &Gpu,
    init: Init,
    paint: impl FnOnce(&mut Renderer),
) -> Vec<u8> {
    let texture = target(gpu);
    let view =
        texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        &gpu.device,
        &gpu.queue,
        FORMAT,
        WIDTH,
        HEIGHT,
        None,
    );
    paint(&mut renderer);
    let mut encoder = gpu.device.create_command_encoder(
        &wgpu::CommandEncoderDescriptor::default(),
    );
    let background = match init {
        Init::Clear => Some(BACKGROUND),
        Init::Over => {
            // What another pipeline drew first, in the same encoder.
            let [r, g, b, a] = BACKGROUND.components.map(f64::from);
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("earlier content"),
                color_attachments: &[Some(
                    wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r,
                                g,
                                b,
                                a,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    },
                )],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            None
        }
    };
    renderer
        .render(&mut encoder, &view, background)
        .expect("vello_gpu draws");
    gpu.queue.submit([encoder.finish()]);
    read(gpu, &texture)
}

/// The same frame drawn by Vello CPU.
fn reference(paint: impl FnOnce(&mut Reference)) -> Vec<u8> {
    let mut renderer = Reference::new(WIDTH, HEIGHT);
    paint(&mut renderer);
    let mut pixels =
        vec![0; usize::from(WIDTH) * usize::from(HEIGHT) * 4];
    renderer.render(BACKGROUND, &mut pixels);
    pixels
}

/// How far apart two renderings are, per pixel by the largest channel
/// difference.
#[derive(Debug)]
struct Difference {
    largest: u8,
    mean: f64,
}

fn compare(ours: &[u8], theirs: &[u8]) -> Difference {
    let per_pixel: Vec<u8> = ours
        .chunks(4)
        .zip(theirs.chunks(4))
        .map(|(a, b)| {
            a.iter()
                .zip(b)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0)
        })
        .collect();
    Difference {
        largest: per_pixel.iter().copied().max().unwrap_or(0),
        mean: per_pixel.iter().map(|&d| f64::from(d)).sum::<f64>()
            / per_pixel.len() as f64,
    }
}

/// Draws a scene both ways, painted by `on_gpu` and `on_cpu` (the same
/// painting, once per backend's type), and checks they look the same.
fn assert_matches(
    gpu: &Gpu,
    init: Init,
    on_gpu: impl FnOnce(&mut Renderer),
    on_cpu: impl FnOnce(&mut Reference),
) {
    let difference =
        compare(&ours(gpu, init, on_gpu), &reference(on_cpu));
    assert!(
        difference.largest <= TOLERANCE,
        "differs from Vello CPU by more than {TOLERANCE}: by up to {}, {:.3} \
         on average",
        difference.largest,
        difference.mean,
    );
}

/// Rectangles, circles, strokes and a gradient, scaled up from the test
/// frame's sizes.
fn shapes(sink: &mut impl Sink) {
    let fill = Paint {
        fill: Some(Color::from_rgb8(255, 134, 47).into()),
        stroke: None,
    };
    let outline = Stroke::new(3.0);
    let both = Paint {
        fill: Some(Color::from_rgb8(80, 180, 255).into()),
        stroke: Some(StrokePaint {
            style: &outline,
            color: Color::WHITE,
        }),
    };
    sink.rect(
        Affine::IDENTITY,
        RoundedBox::new(Rect::new(10.0, 10.0, 70.0, 50.0), 0.0),
        fill,
    );
    sink.rect(
        Affine::translate((110.0, 30.0)) * Affine::rotate(0.5),
        RoundedBox::new(Rect::new(-30.0, -15.0, 30.0, 15.0), 8.0),
        both,
    );
    sink.circle(
        Affine::IDENTITY,
        Circle::new((40.0, 85.0), 25.0),
        both,
    );
    let fade = Gradient::new_linear((0.0, 0.0), (1.0, 0.0))
        .with_stops([Color::from_rgb8(255, 0, 128), Color::WHITE]);
    sink.rect(
        Affine::IDENTITY,
        RoundedBox::new(Rect::new(80.0, 70.0, 150.0, 110.0), 6.0),
        Paint {
            fill: Some(Fill::Gradient {
                gradient: &fade,
                transform: Affine::translate((80.0, 0.0))
                    * Affine::scale_non_uniform(70.0, 1.0),
            }),
            stroke: None,
        },
    );
}

/// Blurred shadows, outer and inset, and a feathered mask.
fn effects(sink: &mut impl Sink) {
    let card =
        RoundedBox::new(Rect::new(-30.0, -20.0, 30.0, 20.0), 8.0);
    let at = Affine::translate((50.0, 50.0));
    let fill = Paint {
        fill: Some(Color::from_rgb8(240, 240, 250).into()),
        stroke: None,
    };
    sink.box_shadow(
        at,
        card,
        Shadow::new(Color::BLACK.with_alpha(0.6))
            .offset((4.0, 6.0))
            .blur(10.0),
    );
    sink.rect(at, card, fill);
    sink.box_shadow(
        at,
        card,
        Shadow::new(Color::from_rgb8(0, 90, 200).with_alpha(0.8))
            .blur(6.0)
            .spread(2.0)
            .inset(),
    );
    sink.push_mask(
        Affine::translate((115.0, 70.0)),
        Mask::rounded_rect(Rect::new(-30.0, -35.0, 30.0, 35.0), 10.0)
            .feather(Feather::new(8.0))
            .opacity(0.8),
    );
    sink.circle(
        Affine::IDENTITY,
        Circle::new((115.0, 70.0), 40.0),
        Paint {
            fill: Some(Color::from_rgb8(255, 200, 0).into()),
            stroke: None,
        },
    );
    sink.pop_mask();
}

#[test]
fn the_test_frame_matches_vello_cpu() {
    let Some(gpu) = gpu() else { return };
    let font = FontData::new(Blob::new(Arc::new(FONT)), 0);
    assert_matches(
        &gpu,
        Init::Clear,
        |sink| frame(sink, &font, Glyphs::With),
        |sink| frame(sink, &font, Glyphs::With),
    );
}

#[test]
fn shapes_match_vello_cpu() {
    let Some(gpu) = gpu() else { return };
    assert_matches(&gpu, Init::Clear, shapes, shapes);
}

#[test]
fn effects_match_vello_cpu() {
    let Some(gpu) = gpu() else { return };
    assert_matches(&gpu, Init::Clear, effects, effects);
}

#[test]
fn a_round_mask_cuts_what_it_holds_as_one_picture() {
    let Some(gpu) = gpu() else { return };
    let area = Rect::new(20.0, 20.0, 120.0, 100.0);
    let pixels = ours(&gpu, Init::Clear, |sink| {
        stacked_in_a_round_mask(sink, area);
    });
    // The background's own green, and a step of rounding.
    let green = pixels.chunks(4).map(|p| p[1]).max();
    assert!(green <= Some(29), "green shows: {green:?}");
}

#[test]
fn several_gradients_match_vello_cpu() {
    let Some(gpu) = gpu() else { return };
    assert_matches(
        &gpu,
        Init::Clear,
        several_gradients,
        several_gradients,
    );
}

#[test]
fn css_gradients_match_vello_cpu() {
    let Some(gpu) = gpu() else { return };
    assert_matches(&gpu, Init::Clear, css_gradients, css_gradients);
}

#[test]
fn a_shape_cuts_several_gradients_as_one() {
    let Some(gpu) = gpu() else { return };
    let area = Rect::new(20.0, 20.0, 140.0, 100.0);
    let pixels = ours(&gpu, Init::Clear, |sink| {
        stacked_gradients(sink, area);
    });
    let green = pixels.chunks(4).map(|p| p[1]).max();
    assert!(green <= Some(29), "green shows: {green:?}");
}

/// Drawn over what the target holds instead of clearing it, as the wgpu
/// backend draws paths over its shapes, a frame looks the same.
#[test]
fn draws_over_the_target_without_clearing_it() {
    let Some(gpu) = gpu() else { return };
    assert_matches(&gpu, Init::Over, effects, effects);
}
