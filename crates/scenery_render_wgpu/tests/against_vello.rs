//! The wgpu backend against Vello alone, on this machine's GPU: the same
//! frames drawn both ways must look the same. Distance-based edges can't
//! match Vello's exact coverage byte for byte, so the comparison measures
//! how much they differ. Skipped when no GPU adapter is available.
//!
//! With `MGFX_CAPTURE=<dir>`, each frame is also written as PNG files:
//! both renderings and their difference, amplified.

use std::path::Path;
use std::sync::Arc;

use kurbo::{
    Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Stroke,
};
use peniko::Color;
use scenery_render::{DisplayList, Paint, Sink, StrokePaint};
use scenery_render_wgpu::{Frame, Renderer, TARGET_FORMAT, Target};
use vello::wgpu;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 200;
const BACKGROUND: Color = Color::from_rgb8(28, 28, 46);

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vello: vello::Renderer,
}

fn gpu() -> Option<Gpu> {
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
    let vello = vello::Renderer::new(
        &device,
        vello::RendererOptions {
            use_cpu: false,
            antialiasing_support: vello::AaSupport::area_only(),
            num_init_threads: None,
            pipeline_cache: None,
        },
    )
    .ok()?;
    Some(Gpu {
        device,
        queue,
        vello,
    })
}

fn target(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// The texture's pixels, RGBA8, rows top to bottom.
fn read(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let row = WIDTH * 4;
    let padded =
        row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded * HEIGHT),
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
            timeout: None,
        })
        .expect("the GPU finishes");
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

/// `list` drawn by the wgpu backend, and by Vello alone.
fn both(gpu: &mut Gpu, list: &DisplayList) -> (Vec<u8>, Vec<u8>) {
    let ours = target(&gpu.device);
    let view =
        ours.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(&gpu.device);
    renderer
        .render(
            &gpu.device,
            &gpu.queue,
            &mut gpu.vello,
            Frame {
                list,
                background: BACKGROUND,
                overlay: None,
            },
            Target {
                view: &view,
                width: WIDTH,
                height: HEIGHT,
            },
        )
        .expect("the wgpu backend draws");
    // Otherwise this would compare Vello with itself.
    assert!(
        !renderer.stats().vello_only,
        "the frame is split; add `ballast` to it"
    );

    let theirs = target(&gpu.device);
    let mut scene = vello::Scene::new();
    list.replay(&mut scenery_render_vello::Recorder::new(&mut scene));
    gpu.vello
        .render_to_texture(
            &gpu.device,
            &gpu.queue,
            &scene,
            &theirs
                .create_view(&wgpu::TextureViewDescriptor::default()),
            &vello::RenderParams {
                base_color: BACKGROUND,
                width: WIDTH,
                height: HEIGHT,
                antialiasing_method: vello::AaConfig::Area,
            },
        )
        .expect("vello draws");
    (read(gpu, &ours), read(gpu, &theirs))
}

/// How far apart two renderings are, per pixel by the largest channel
/// difference.
#[derive(Debug)]
struct Difference {
    largest: u8,
    mean: f64,
    /// Pixels off by more than a visible amount (24 of 255).
    visible: usize,
    /// Pixels off by more than an edge's worth of antialiasing (96).
    wrong: usize,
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
        visible: per_pixel.iter().filter(|&&d| d > 24).count(),
        wrong: per_pixel.iter().filter(|&&d| d > 96).count(),
    }
}

fn capture(name: &str, ours: &[u8], theirs: &[u8]) {
    let Some(dir) = std::env::var_os("MGFX_CAPTURE") else {
        return;
    };
    let diff: Vec<u8> = ours
        .chunks(4)
        .zip(theirs.chunks(4))
        .flat_map(|(a, b)| {
            let d = a
                .iter()
                .zip(b)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            let shown = d.saturating_mul(4);
            [shown, shown, shown, 255]
        })
        .collect();
    for (suffix, pixels) in
        [("wgpu", ours), ("vello", theirs), ("diff", &diff[..])]
    {
        let path =
            Path::new(&dir).join(format!("{name}-{suffix}.png"));
        let file = std::fs::File::create(&path)
            .expect("the capture folder is writable");
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            WIDTH,
            HEIGHT,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(pixels))
            .expect("the PNG writes");
    }
}

fn fill(color: Color) -> Paint<'static> {
    Paint {
        fill: Some(color.into()),
        stroke: None,
    }
}

/// Every instanced kind and option: rectangles sharp and rounded, mitered
/// and round-joined, rotated and scaled; circles filled and ringed;
/// segments with each cap; translucent colours over each other.
fn shapes(list: &mut DisplayList) {
    let miter = Stroke::new(3.0).with_join(Join::Miter);
    let round = Stroke::new(3.0).with_join(Join::Round);
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgba8(80, 160, 255, 200);
    let white = Color::WHITE;
    for (index, (radius, style)) in
        [(0.0, &miter), (0.0, &round), (6.0, &miter), (14.0, &round)]
            .into_iter()
            .enumerate()
    {
        let x = 40.0 + index as f64 * 72.0;
        let spin = Affine::translate((x, 50.0))
            * Affine::rotate(0.15 * index as f64);
        list.rect(
            spin,
            Rect::new(-24.0, -16.0, 24.0, 16.0)
                .to_rounded_rect(radius),
            Paint {
                fill: Some(orange.into()),
                stroke: Some(StrokePaint {
                    style,
                    color: white,
                }),
            },
        );
    }
    let ring = Stroke::new(4.0);
    list.circle(
        Affine::translate((50.0, 130.0)),
        Circle::new(Point::ZERO, 22.0),
        fill(blue),
    );
    list.circle(
        Affine::translate((70.0, 140.0))
            * Affine::scale_non_uniform(1.4, 0.8),
        Circle::new(Point::ZERO, 18.0),
        Paint {
            fill: Some(Color::from_rgba8(255, 80, 120, 160).into()),
            stroke: Some(StrokePaint {
                style: &ring,
                color: white,
            }),
        },
    );
    for (index, cap) in
        [Cap::Butt, Cap::Round, Cap::Square].into_iter().enumerate()
    {
        let y = 115.0 + index as f64 * 25.0;
        let style = Stroke::new(8.0).with_caps(cap);
        list.segment(
            Affine::IDENTITY,
            Line::new((130.0, y), (300.0, y - 10.0)),
            StrokePaint {
                style: &style,
                color: Color::from_rgb8(120, 220, 160),
            },
        );
    }
}

/// Enough single-pixel squares on whole pixels, which both renderers draw
/// alike, that the renderer splits a frame with Vello runs over shapes
/// rather than handing it all to Vello: it does that when a frame has fewer
/// than 1,000 shapes per run composited.
fn ballast(list: &mut DisplayList) {
    for index in 0..3_000 {
        let (x, y) = (f64::from(index % 100), f64::from(index / 100));
        list.rect(
            Affine::translate((x, y + 170.0)),
            Rect::new(0.0, 0.0, 1.0, 1.0).to_rounded_rect(0.0),
            fill(Color::from_rgba8(255, 255, 255, 30)),
        );
    }
}

/// Content only Vello draws, under and over the shapes: a dashed segment
/// and a curve before them (straight into the target), then a dashed ring
/// and a curve after them (through the scratch texture).
fn mixed(list: &mut DisplayList) {
    let dashed = Stroke::new(3.0).with_dashes(0.0, [8.0, 4.0]);
    let curve = {
        let mut path = BezPath::new();
        path.move_to((10.0, 190.0));
        path.curve_to((80.0, 60.0), (200.0, 260.0), (310.0, 20.0));
        Arc::new(path)
    };
    let outline = Stroke::new(5.0);
    let yellow = Color::from_rgb8(250, 220, 60);
    list.segment(
        Affine::IDENTITY,
        Line::new((10.0, 10.0), (310.0, 10.0)),
        StrokePaint {
            style: &dashed,
            color: yellow,
        },
    );
    list.path(
        Affine::IDENTITY,
        &curve,
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &outline,
                color: Color::from_rgba8(255, 255, 255, 90),
            }),
        },
    );
    shapes(list);
    list.circle(
        Affine::translate((160.0, 100.0)),
        Circle::new(Point::ZERO, 40.0),
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &dashed,
                color: yellow,
            }),
        },
    );
    list.path(
        Affine::translate((0.0, -30.0)),
        &curve,
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &outline,
                color: Color::from_rgba8(255, 60, 60, 220),
            }),
        },
    );
}

/// Clips of every sort: shapes and Vello content in an aligned clip with
/// edges between pixels, a clip nested in it, and a turned clip, which
/// takes its shapes to Vello.
fn clipped(list: &mut DisplayList) {
    list.push_clip(
        Affine::translate((20.5, 15.25)),
        Rect::new(0.0, 0.0, 240.0, 150.0),
    );
    mixed(list);
    list.push_clip(
        Affine::scale(2.0),
        Rect::new(60.0, 40.0, 80.0, 70.0),
    );
    list.rect(
        Affine::IDENTITY,
        Rect::new(100.0, 60.0, 200.0, 160.0).to_rounded_rect(0.0),
        fill(Color::from_rgba8(255, 255, 255, 180)),
    );
    list.pop_clip();
    list.pop_clip();
    list.push_clip(
        Affine::translate((260.0, 150.0)) * Affine::rotate(0.4),
        Rect::new(-30.0, -20.0, 30.0, 20.0),
    );
    list.circle(
        Affine::translate((260.0, 150.0)),
        Circle::new(Point::ZERO, 32.0),
        fill(Color::from_rgb8(255, 134, 47)),
    );
    list.pop_clip();
}

fn check(name: &str, paint: fn(&mut DisplayList)) {
    let Some(mut gpu) = gpu() else {
        eprintln!("{name}: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    paint(&mut list);
    ballast(&mut list);
    let (ours, theirs) = both(&mut gpu, &list);
    capture(name, &ours, &theirs);
    let difference = compare(&ours, &theirs);
    eprintln!("{name}: {difference:?} of {} pixels", WIDTH * HEIGHT);
    // Edges differ by up to an antialiasing step; nothing may be wrong by
    // more, and the frame as a whole must be close.
    let pixels = (WIDTH * HEIGHT) as usize;
    assert_eq!(
        difference.wrong, 0,
        "{name}: pixels far from Vello's"
    );
    assert!(difference.largest <= 96, "{name}: {difference:?}");
    assert!(difference.mean < 1.0, "{name}: {difference:?}");
    assert!(
        difference.visible * 100 < pixels,
        "{name}: {difference:?}"
    );
    for (index, (a, b)) in
        ours.chunks(4).zip(theirs.chunks(4)).enumerate()
    {
        let d = a
            .iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        if d > 96 {
            let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
            eprintln!("  ({x}, {y}): ours {a:?}, vello {b:?}");
        }
    }
}

#[test]
fn shapes_match_vello() {
    check("shapes", shapes);
}

#[test]
fn shapes_under_and_over_vello_content_match_vello() {
    check("mixed", mixed);
}

#[test]
fn clips_match_vello() {
    check("clipped", clipped);
}

/// One shape at a time, so a difference can be traced to the kind and
/// option that causes it.
#[test]
fn each_shape_alone() {
    let Some(mut gpu) = gpu() else {
        eprintln!("each shape: skipped, no GPU adapter");
        return;
    };
    let mut all = DisplayList::new();
    shapes(&mut all);
    for index in 0..all.len() {
        let mut one = DisplayList::new();
        if let Some(item) = all.items_in(index..index + 1).next() {
            item.replay(&mut one);
        }
        let (ours, theirs) = both(&mut gpu, &one);
        let kind = match all.items_in(index..index + 1).next() {
            Some(scenery_render::Item::Rect { .. }) => "rect",
            Some(scenery_render::Item::Circle { .. }) => "circle",
            Some(scenery_render::Item::Segment { .. }) => "segment",
            _ => "other",
        };
        eprintln!("  {index} {kind}: {:?}", compare(&ours, &theirs));
    }
}

/// A host's own Vello content, such as playback controls, draws over the
/// frame.
#[test]
fn an_overlay_draws_on_top() {
    let Some(mut gpu) = gpu() else {
        eprintln!("overlay: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    shapes(&mut list);
    let mut overlay = vello::Scene::new();
    let bar = Stroke::new(6.0);
    scenery_render_vello::Recorder::new(&mut overlay).segment(
        Affine::IDENTITY,
        Line::new((0.0, 100.0), (320.0, 100.0)),
        StrokePaint {
            style: &bar,
            color: Color::from_rgba8(255, 255, 255, 200),
        },
    );

    let ours = target(&gpu.device);
    let view =
        ours.create_view(&wgpu::TextureViewDescriptor::default());
    Renderer::new(&gpu.device)
        .render(
            &gpu.device,
            &gpu.queue,
            &mut gpu.vello,
            Frame {
                list: &list,
                background: BACKGROUND,
                overlay: Some(&overlay),
            },
            Target {
                view: &view,
                width: WIDTH,
                height: HEIGHT,
            },
        )
        .expect("the wgpu backend draws");

    let theirs = target(&gpu.device);
    let mut scene = vello::Scene::new();
    list.replay(&mut scenery_render_vello::Recorder::new(&mut scene));
    scene.append(&overlay, None);
    gpu.vello
        .render_to_texture(
            &gpu.device,
            &gpu.queue,
            &scene,
            &theirs
                .create_view(&wgpu::TextureViewDescriptor::default()),
            &vello::RenderParams {
                base_color: BACKGROUND,
                width: WIDTH,
                height: HEIGHT,
                antialiasing_method: vello::AaConfig::Area,
            },
        )
        .expect("vello draws");
    let difference =
        compare(&read(&gpu, &ours), &read(&gpu, &theirs));
    eprintln!("overlay: {difference:?}");
    assert_eq!(difference.wrong, 0, "{difference:?}");
    assert!(difference.mean < 1.0, "{difference:?}");
}

/// The centre of the ink in `pixels`, by red difference from the
/// background.
fn ink_centre(pixels: &[u8]) -> (f64, f64) {
    let background = BACKGROUND.to_rgba8().r;
    let (mut sum, mut x, mut y) = (0.0, 0.0, 0.0);
    for (index, px) in pixels.chunks(4).enumerate() {
        let ink = f64::from(px[0].abs_diff(background));
        sum += ink;
        x += ink * (f64::from(index as u32 % WIDTH) + 0.5);
        y += ink * (f64::from(index as u32 / WIDTH) + 0.5);
    }
    assert!(sum > 0.0, "nothing was drawn");
    (x / sum, y / sum)
}

/// A glyph's transform turns it about its origin in the run's space (y
/// down) on the GPU too, where Vello applies it in the font's space.
#[test]
fn a_glyph_turns_about_its_origin() {
    use scenery_render::{
        Glyph, GlyphRun, GlyphStyle, GlyphTransform,
    };
    let Some(mut gpu) = gpu() else {
        eprintln!("glyph transform: skipped, no GPU adapter");
        return;
    };
    let font = peniko::FontData::new(
        peniko::Blob::new(Arc::new(
            include_bytes!(
                "../../scenery_text/fonts/FiraSans-Regular.ttf"
            )
            .to_vec(),
        )),
        0,
    );
    let origin = (160.0, 100.0);
    let mut centre = |transform: Affine| {
        let mut list = DisplayList::new();
        list.glyphs(
            GlyphRun {
                transform: Affine::translate(origin),
                font: &font,
                font_size: 60.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
            },
            [Glyph {
                transform: GlyphTransform::from_affine(transform),
                ..Glyph::new(36, 0.0, 0.0, Color::WHITE)
            }]
            .into_iter(),
        );
        let (_, theirs) = both(&mut gpu, &list);
        let (x, y) = ink_centre(&theirs);
        (x - origin.0, y - origin.1)
    };
    let (x, y) = centre(Affine::IDENTITY);
    let (tx, ty) =
        centre(Affine::rotate(std::f64::consts::FRAC_PI_2));
    assert!(y < -5.0, "an upright glyph sits above its baseline");
    assert!(
        (tx + y).abs() < 1.5 && (ty - x).abs() < 1.5,
        "({x}, {y}) turned to ({tx}, {ty})"
    );
}
