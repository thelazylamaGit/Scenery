//! The wgpu backend against Vello alone, on this machine's GPU: the same
//! frames drawn both ways must look the same. Distance-based edges can't
//! match Vello's exact coverage byte for byte, so the comparison measures
//! how much they differ. Skipped when no GPU adapter is available.
//!
//! With `MGFX_CAPTURE=<dir>`, each frame is also written as PNG files:
//! both renderings and their difference, amplified.

use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kurbo::{
    Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Stroke,
};
use peniko::{Color, Extend, Gradient, InterpolationAlphaSpace};
use scenery_render::test_util::{
    css_gradients, several_gradients, stacked_gradients,
    stacked_in_a_round_mask,
};
use scenery_render::{
    ClipShape, DisplayList, Feather, Fill, Mask, Paint, RoundedBox,
    Shadow, Sink, StrokePaint,
};
use scenery_render_wgpu::{Frame, Renderer, TARGET_FORMAT, Target};
use vello::wgpu;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 200;
const BACKGROUND: Color = Color::from_rgb8(28, 28, 46);

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vello: vello::Renderer,
    /// This test's turn on the GPU, held until it drops.
    _turn: MutexGuard<'static, ()>,
}

/// A device of its own for one test, which has the GPU to itself until the
/// device drops: many devices made and waited on at once, as parallel tests
/// do, sometimes stall the driver indefinitely.
fn gpu() -> Option<Gpu> {
    static TURN: Mutex<()> = Mutex::new(());
    // A test that panicked still released the GPU.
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
        _turn: turn,
    })
}

/// A texture to draw into and read back: for the wgpu backend, which only
/// renders into it, or with `storage` for Vello, which writes it from a
/// compute shader.
fn target(device: &wgpu::Device, storage: bool) -> wgpu::Texture {
    let storage = if storage {
        wgpu::TextureUsages::STORAGE_BINDING
    } else {
        wgpu::TextureUsages::empty()
    };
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
            | wgpu::TextureUsages::COPY_SRC
            | storage,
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

/// `list` drawn by the wgpu backend, and by Vello alone.
fn both(gpu: &mut Gpu, list: &DisplayList) -> (Vec<u8>, Vec<u8>) {
    let ours = target(&gpu.device, false);
    let view =
        ours.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(&gpu.device, None);
    renderer
        .render(
            &gpu.device,
            &gpu.queue,
            Frame {
                list,
                background: BACKGROUND,
            },
            Target {
                view: &view,
                width: WIDTH,
                height: HEIGHT,
            },
        )
        .expect("the wgpu backend draws");

    let ours = read(gpu, &ours);
    (ours, vello_alone(gpu, list))
}

/// `list` drawn by Vello alone.
fn vello_alone(gpu: &mut Gpu, list: &DisplayList) -> Vec<u8> {
    let theirs = target(&gpu.device, true);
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
    read(gpu, &theirs)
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
            RoundedBox::new(
                Rect::new(-24.0, -16.0, 24.0, 16.0),
                radius,
            ),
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

/// Boxes with a radius per corner: uneven, turned and outlined; a tab whose
/// top corners the CSS fit makes as tall as it is; and opposite corners
/// whose squares overlap.
fn corners(list: &mut DisplayList) {
    let miter = Stroke::new(3.0).with_join(Join::Miter);
    let round = Stroke::new(3.0).with_join(Join::Round);
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgba8(80, 160, 255, 200);
    let white = Color::WHITE;
    list.rect(
        Affine::translate((60.0, 60.0)) * Affine::rotate(-0.2),
        RoundedBox::new(
            Rect::new(-26.0, -14.0, 26.0, 14.0),
            (12.0, 2.0, 8.0, 0.0),
        ),
        Paint {
            fill: Some(blue.into()),
            stroke: Some(StrokePaint {
                style: &miter,
                color: white,
            }),
        },
    );
    list.rect(
        Affine::translate((160.0, 60.0)),
        RoundedBox::new(
            Rect::new(-30.0, -10.0, 30.0, 10.0),
            (100.0, 100.0, 0.0, 0.0),
        ),
        Paint {
            fill: Some(orange.into()),
            stroke: Some(StrokePaint {
                style: &round,
                color: white,
            }),
        },
    );
    // Opposite corners whose squares overlap.
    list.rect(
        Affine::translate((260.0, 60.0)),
        RoundedBox::new(
            Rect::new(-20.0, -20.0, 20.0, 20.0),
            (30.0, 0.0, 30.0, 0.0),
        ),
        fill(white),
    );
    // Turned and stretched, and the same tab upside down, outlined only.
    list.rect(
        Affine::translate((90.0, 145.0))
            * Affine::rotate(0.5)
            * Affine::scale_non_uniform(1.6, 0.9),
        RoundedBox::new(
            Rect::new(-25.0, -18.0, 25.0, 18.0),
            (4.0, 16.0, 4.0, 16.0),
        ),
        fill(orange),
    );
    list.rect(
        Affine::translate((220.0, 145.0)),
        RoundedBox::new(
            Rect::new(-40.0, -15.0, 40.0, 15.0),
            (0.0, 0.0, 100.0, 100.0),
        ),
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &miter,
                color: blue,
            }),
        },
    );
}

/// Content only Vello draws, under and over the shapes: a dashed segment
/// and a curve before them (clearing the target), then a dashed ring and a
/// curve after them (drawn over the shapes).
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
/// edges between pixels, a clip nested in it, a turned clip, a rounded
/// clip turned and scaled with an aligned clip inside it, and a path clip,
/// which takes its shapes to Vello.
fn clipped(list: &mut DisplayList) {
    list.push_clip(
        Affine::translate((20.5, 15.25)),
        Rect::new(0.0, 0.0, 240.0, 150.0).into(),
    );
    mixed(list);
    list.push_clip(
        Affine::scale(2.0),
        Rect::new(60.0, 40.0, 80.0, 70.0).into(),
    );
    list.rect(
        Affine::IDENTITY,
        RoundedBox::new(Rect::new(100.0, 60.0, 200.0, 160.0), 0.0),
        fill(Color::from_rgba8(255, 255, 255, 180)),
    );
    list.pop_clip();
    list.pop_clip();
    list.push_clip(
        Affine::translate((260.0, 150.0)) * Affine::rotate(0.4),
        Rect::new(-30.0, -20.0, 30.0, 20.0).into(),
    );
    list.circle(
        Affine::translate((260.0, 150.0)),
        Circle::new(Point::ZERO, 32.0),
        fill(Color::from_rgb8(255, 134, 47)),
    );
    list.pop_clip();
    list.push_clip(
        Affine::translate((55.0, 160.0))
            * Affine::rotate(-0.3)
            * Affine::scale_non_uniform(1.5, 1.0),
        RoundedBox::new(
            Rect::new(-30.0, -25.0, 30.0, 25.0),
            (20.0, 4.0, 14.0, 0.0),
        )
        .into(),
    );
    list.push_clip(
        Affine::IDENTITY,
        Rect::new(10.0, 120.0, 90.5, 200.0).into(),
    );
    list.rect(
        Affine::IDENTITY,
        RoundedBox::new(Rect::new(0.0, 110.0, 140.0, 200.0), 0.0),
        fill(Color::from_rgb8(80, 160, 255)),
    );
    list.pop_clip();
    list.pop_clip();
    let mut triangle = BezPath::new();
    triangle.move_to((0.0, -30.0));
    triangle.line_to((30.0, 25.0));
    triangle.line_to((-30.0, 25.0));
    triangle.close_path();
    let triangle = Arc::new(triangle);
    list.push_clip(
        Affine::translate((150.0, 165.0)),
        ClipShape::Path(&triangle),
    );
    list.circle(
        Affine::translate((150.0, 165.0)),
        Circle::new(Point::ZERO, 28.0),
        fill(Color::from_rgb8(120, 220, 160)),
    );
    list.pop_clip();
}

/// Feathered masks over groups of shapes: even, along one axis, uneven,
/// rounded, turned, inverted and faded, inside a clip, one inside
/// another, and over Vello content.
fn masked(list: &mut DisplayList) {
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgba8(80, 160, 255, 200);
    let green = Color::from_rgb8(120, 220, 160);
    // A backing and a dot on it, overlapping only where a mask with an
    // opaque middle leaves both whole, so the shader masks each on its
    // own. Faded masks and the Vello content's mask fade overlaps, so
    // Vello masks their groups.
    let group = |list: &mut DisplayList, at: Affine| {
        list.rect(
            at,
            RoundedBox::new(Rect::new(-34.0, -20.0, 34.0, 20.0), 0.0),
            fill(orange),
        );
        list.circle(at, Circle::new(Point::ZERO, 3.0), fill(blue));
    };
    let at = |x: f64, y: f64| Affine::translate((x, y));
    let window = Rect::new(-28.0, -16.0, 28.0, 16.0);
    for (x, y, mask) in [
        (40.0, 30.0, Mask::rect(window).feather(16.0)),
        (
            120.0,
            30.0,
            Mask::rect(window).feather(Feather::xy(20.0, 0.0)),
        ),
        (
            200.0,
            30.0,
            Mask::rect(window).feather(Feather::xy(24.0, 8.0)),
        ),
        (
            280.0,
            30.0,
            Mask::rounded_rect(window, (12.0, 0.0, 6.0, 2.0))
                .feather(8.0),
        ),
        (
            40.0,
            90.0,
            Mask::rect(window).feather(14.0).inverted().opacity(0.7),
        ),
        (
            120.0,
            90.0,
            Mask::rect(window)
                .feather(Feather::xy(0.0, 0.0))
                .opacity(0.6),
        ),
        (
            200.0,
            90.0,
            Mask::rect(window).feather(10.0).expansion(-6.0),
        ),
    ] {
        list.push_mask(at(x, y), mask);
        group(list, at(x, y));
        list.pop_mask();
    }
    // Hard, with uneven corners, turned: the shader's box.
    list.push_mask(
        at(280.0, 150.0) * Affine::rotate(0.3),
        Mask::rounded_rect(window, (14.0, 2.0, 14.0, 2.0))
            .opacity(0.8),
    );
    group(list, at(280.0, 150.0) * Affine::rotate(0.3));
    list.pop_mask();
    // Turned and scaled.
    let turned =
        at(280.0, 90.0) * Affine::rotate(0.5) * Affine::scale(0.8);
    list.push_mask(
        turned,
        Mask::rect(window).feather(Feather::xy(18.0, 6.0)),
    );
    group(list, turned);
    list.pop_mask();
    // Inside a clip that cuts its left half.
    list.push_clip(
        at(40.0, 150.0),
        Rect::new(0.0, -40.0, 40.0, 40.0).into(),
    );
    list.push_mask(at(40.0, 150.0), Mask::rect(window).feather(16.0));
    group(list, at(40.0, 150.0));
    list.pop_mask();
    list.pop_clip();
    // One mask inside another.
    list.push_mask(
        at(120.0, 150.0),
        Mask::rect(window).feather(Feather::xy(24.0, 0.0)),
    );
    list.push_mask(
        at(120.0, 150.0),
        Mask::rect(window).feather(Feather::xy(0.0, 16.0)),
    );
    group(list, at(120.0, 150.0));
    list.pop_mask();
    list.pop_mask();
    // Over Vello content: a dashed ring and a path.
    let dashes = Stroke::new(4.0).with_dashes(0.0, [6.0, 3.0]);
    let mut wedge = BezPath::new();
    wedge.move_to((-30.0, 18.0));
    wedge.line_to((30.0, 18.0));
    wedge.line_to((0.0, -24.0));
    wedge.close_path();
    let wedge = Arc::new(wedge);
    list.push_mask(
        at(220.0, 150.0),
        Mask::rect(window).feather(20.0),
    );
    list.path(at(220.0, 150.0), &wedge, fill(green));
    list.circle(
        at(220.0, 150.0),
        Circle::new(Point::ZERO, 14.0),
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &dashes,
                color: Color::WHITE,
            }),
        },
    );
    group(list, at(220.0, 150.0) * Affine::scale(0.5));
    list.pop_mask();
}

/// Gradient fills: linear, radial and sweep, each extend mode, straight
/// interpolation through transparency, in turned and scaled shapes and
/// under an outline; and a radial gradient between two centres, which goes
/// to Vello.
fn gradients(list: &mut DisplayList) {
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgb8(80, 160, 255);
    let green = Color::from_rgb8(120, 220, 160);
    let linear = Gradient::new_linear((-30.0, 0.0), (30.0, 0.0))
        .with_stops([(0.0, orange), (0.4, blue), (1.0, green)]);
    // Back to where it started, so repeating it has no hard edge: Vello
    // samples gradients at pixel corners and we at pixel centres, which
    // puts a hard edge's pixels on opposite sides.
    let short = Gradient::new_linear((-6.0, -6.0), (6.0, 6.0))
        .with_stops([orange, blue, orange]);
    let radial = Gradient::new_radial((0.0, 0.0), 26.0).with_stops([
        Color::WHITE,
        blue,
        Color::from_rgba8(0, 0, 0, 0),
    ]);
    let sweep =
        Gradient::new_sweep((0.0, 0.0), 0.0, std::f32::consts::TAU)
            .with_stops([orange, blue, green, orange]);
    let faded = Gradient::new_linear((-30.0, 0.0), (30.0, 0.0))
        .with_stops([
            Color::from_rgba8(255, 0, 0, 255),
            Color::from_rgba8(0, 0, 255, 0),
        ]);
    let straight = faded.clone().with_interpolation_alpha_space(
        InterpolationAlphaSpace::Unpremultiplied,
    );
    let two_centres = Gradient::new_two_point_radial(
        (0.0, 0.0),
        4.0,
        (8.0, 0.0),
        26.0,
    )
    .with_stops([Color::WHITE, orange]);
    let outline = Stroke::new(3.0);
    let rect =
        RoundedBox::new(Rect::new(-30.0, -20.0, 30.0, 20.0), 6.0);
    let shapes: [(&Gradient, Affine); 3] = [
        (&linear, Affine::IDENTITY),
        (&linear, Affine::rotate(0.5)),
        (&faded, Affine::IDENTITY),
    ];
    for (index, (gradient, inner)) in shapes.into_iter().enumerate() {
        list.rect(
            Affine::translate((45.0 + index as f64 * 75.0, 35.0)),
            rect,
            Paint {
                fill: Some(Fill::Gradient {
                    gradient,
                    transform: inner,
                }),
                stroke: Some(StrokePaint {
                    style: &outline,
                    color: Color::WHITE,
                }),
            },
        );
    }
    list.rect(
        Affine::translate((270.0, 35.0)),
        rect,
        Paint {
            fill: Some(Fill::Gradient {
                gradient: &straight,
                transform: Affine::IDENTITY,
            }),
            stroke: None,
        },
    );
    for (index, extend) in
        [Extend::Pad, Extend::Repeat, Extend::Reflect]
            .into_iter()
            .enumerate()
    {
        let gradient = short.clone().with_extend(extend);
        list.rect(
            Affine::translate((45.0 + index as f64 * 75.0, 90.0))
                * Affine::scale(0.8),
            rect,
            Paint {
                fill: Some(Fill::Gradient {
                    gradient: &gradient,
                    transform: Affine::IDENTITY,
                }),
                stroke: None,
            },
        );
    }
    for (gradient, at) in
        [(&radial, 45.0), (&sweep, 120.0), (&two_centres, 195.0)]
    {
        list.circle(
            Affine::translate((at, 155.0)),
            Circle::new(Point::ZERO, 28.0),
            Paint {
                fill: Some(Fill::Gradient {
                    gradient,
                    transform: Affine::IDENTITY,
                }),
                stroke: None,
            },
        );
    }
}

/// Box shadows, outer and inset, blurred and hard: with a spread, on
/// corners alike and unlike, turned and scaled, under translucent and
/// unfilled boxes (which mustn't show their own outer shadow), a large
/// blur on a small box, a circle's, and over Vello content.
fn shadowed(list: &mut DisplayList) {
    let card_color = Color::from_rgb8(236, 236, 244);
    let dark = Color::from_rgba8(0, 0, 0, 170);
    let glow = Color::from_rgb8(255, 134, 47);
    let card =
        RoundedBox::new(Rect::new(-26.0, -16.0, 26.0, 16.0), 8.0);
    let tab = RoundedBox::new(card.rect(), (14.0, 4.0, 0.0, 8.0));
    let at = |x: f64, y: f64| Affine::translate((x, y));
    let outlined = Stroke::new(2.0);
    let draw = |list: &mut DisplayList,
                at: Affine,
                shape: RoundedBox,
                fill_color: Option<Color>,
                outer: Option<Shadow>,
                inner: Option<Shadow>| {
        if let Some(shadow) = outer {
            list.box_shadow(at, shape, shadow);
        }
        list.rect(
            at,
            shape,
            Paint {
                fill: fill_color.map(Into::into),
                stroke: None,
            },
        );
        if let Some(shadow) = inner {
            list.box_shadow(at, shape, shadow.inset());
        }
    };
    let lift = Shadow::new(dark).offset((0.0, 6.0)).blur(14.0);
    // Top row: outer shadows.
    draw(
        list,
        at(40.0, 30.0),
        card,
        Some(card_color),
        Some(lift),
        None,
    );
    draw(
        list,
        at(115.0, 30.0),
        card,
        Some(card_color),
        Some(Shadow::new(glow).offset((4.0, 4.0))),
        None,
    );
    draw(
        list,
        at(190.0, 30.0),
        tab,
        Some(card_color),
        Some(lift.spread(3.0)),
        None,
    );
    draw(
        list,
        at(265.0, 30.0) * Affine::rotate(0.4) * Affine::scale(0.9),
        card,
        Some(Color::from_rgba8(80, 160, 255, 120)),
        Some(Shadow::new(glow).blur(10.0).spread(2.0)),
        None,
    );
    // Middle row: inset shadows.
    let pressed = Shadow::new(dark).offset((0.0, 5.0)).blur(10.0);
    draw(
        list,
        at(40.0, 95.0),
        card,
        Some(card_color),
        None,
        Some(pressed),
    );
    draw(
        list,
        at(115.0, 95.0),
        card,
        Some(card_color),
        None,
        Some(Shadow::new(glow).offset((3.0, 3.0)).spread(2.0)),
    );
    draw(
        list,
        at(190.0, 95.0),
        tab,
        Some(card_color),
        None,
        Some(Shadow::new(glow).blur(12.0).spread(1.0)),
    );
    draw(
        list,
        at(265.0, 95.0) * Affine::rotate(-0.3),
        card,
        Some(card_color),
        Some(lift),
        Some(Shadow::new(Color::WHITE).offset((0.0, -3.0)).blur(6.0)),
    );
    // Bottom row: no fill, a large blur on a small box, a circle, and a
    // shadow over Vello content.
    draw(list, at(40.0, 160.0), card, None, Some(lift), None);
    list.rect(
        at(40.0, 160.0),
        card,
        Paint {
            fill: None,
            stroke: Some(StrokePaint {
                style: &outlined,
                color: Color::WHITE,
            }),
        },
    );
    let chip = RoundedBox::new(Rect::new(-6.0, -6.0, 6.0, 6.0), 3.0);
    draw(
        list,
        at(115.0, 160.0),
        chip,
        Some(glow),
        Some(Shadow::new(glow).blur(30.0)),
        None,
    );
    let dot =
        RoundedBox::new(Rect::new(-16.0, -16.0, 16.0, 16.0), 16.0);
    list.box_shadow(at(190.0, 160.0), dot, lift);
    list.circle(
        at(190.0, 160.0),
        Circle::new(Point::ZERO, 16.0),
        fill(card_color),
    );
    let mut wedge = BezPath::new();
    wedge.move_to((-30.0, 18.0));
    wedge.line_to((30.0, 18.0));
    wedge.line_to((0.0, -24.0));
    wedge.close_path();
    list.path(at(265.0, 160.0), &Arc::new(wedge), fill(glow));
    draw(
        list,
        at(265.0, 165.0) * Affine::scale(0.6),
        card,
        Some(card_color),
        Some(lift),
        Some(pressed),
    );
}

/// How far a frame may be from Vello's on average, per pixel: edges differ
/// by antialiasing a little.
const MEAN: f64 = 1.0;

/// Gradient frames may differ more: Vello evaluates gradients at each
/// pixel's top-left corner (`fine.wgsl`), we at its centre, as CSS does, so
/// a steep gradient is half a pixel apart. `a_gradient_tilts_with_an_uneven_scale`
/// checks our placement exactly.
const GRADIENT_MEAN: f64 = 2.5;

/// Masked frames may differ as much, for the same reason: Vello evaluates
/// a mask's blurred edge at each pixel's top-left corner, Vello CPU and we
/// at its centre, so a soft edge is half a pixel apart, visibly so on
/// about 1.4% of the masked frame. `masks_match_vello_cpu` holds ours to
/// the usual bounds against Vello CPU.
const MASK_MEAN: f64 = 2.5;
const MASK_VISIBLE_PERCENT: usize = 2;

fn check(name: &str, paint: fn(&mut DisplayList), mean: f64) {
    check_within(name, paint, mean, 1);
}

/// [`check`], allowing `visible_percent` of the pixels to differ visibly.
fn check_within(
    name: &str,
    paint: fn(&mut DisplayList),
    mean: f64,
    visible_percent: usize,
) {
    let Some(mut gpu) = gpu() else {
        eprintln!("{name}: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    paint(&mut list);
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
    assert!(difference.mean < mean, "{name}: {difference:?}");
    assert!(
        difference.visible * 100 < pixels * visible_percent,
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
    check("shapes", shapes, MEAN);
}

#[test]
fn per_corner_boxes_match_vello() {
    check("corners", corners, MEAN);
}

#[test]
fn shapes_under_and_over_vello_content_match_vello() {
    check("mixed", mixed, MEAN);
}

#[test]
fn clips_match_vello() {
    check("clipped", clipped, MEAN);
}

#[test]
fn masks_match_vello() {
    check_within("masked", masked, MASK_MEAN, MASK_VISIBLE_PERCENT);
}

#[test]
fn a_round_mask_cuts_what_it_holds_as_one_picture() {
    let Some(mut gpu) = gpu() else {
        eprintln!("round mask: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    let area = Rect::new(20.0, 20.0, 220.0, 160.0);
    stacked_in_a_round_mask(&mut list, area);
    let (ours, vello) = both(&mut gpu, &list);
    for (name, pixels) in [("wgpu", ours), ("vello", vello)] {
        // The background's own green, and a step of rounding.
        let green = pixels.chunks(4).map(|p| p[1]).max();
        assert!(green <= Some(29), "{name}: green shows: {green:?}");
    }
}

/// Vello's masks, made of layers it composes, and ours, against Vello
/// CPU's: the reference, whose masks are checked pixel by pixel in its own
/// crate, and which evaluates soft edges at pixel centres as we do.
#[test]
fn masks_match_vello_cpu() {
    let Some(mut gpu) = gpu() else {
        eprintln!("masks against vello cpu: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    masked(&mut list);
    let (ours, theirs) = both(&mut gpu, &list);
    let mut cpu = scenery_render_vello_cpu::Renderer::new(
        WIDTH as u16,
        HEIGHT as u16,
    );
    list.replay(&mut cpu);
    let reference =
        cpu.render_to_pixmap(BACKGROUND).data_as_u8_slice().to_vec();
    for (name, pixels, mean) in
        [("vello", &theirs, MASK_MEAN), ("wgpu", &ours, MEAN)]
    {
        capture(&format!("masked-{name}-cpu"), pixels, &reference);
        let difference = compare(pixels, &reference);
        eprintln!("{name} against vello cpu: {difference:?}");
        assert_eq!(difference.wrong, 0, "{name}: {difference:?}");
        assert!(difference.mean < mean, "{name}: {difference:?}");
    }
}

#[test]
fn shadows_match_vello() {
    check_within(
        "shadowed",
        shadowed,
        MASK_MEAN,
        MASK_VISIBLE_PERCENT,
    );
}

/// Vello's shadows (a brush, or layers for inset ones) and ours against
/// Vello CPU's, which inverts its brush for inset shadows and evaluates the
/// blur at pixel centres, as we do.
#[test]
fn shadows_match_vello_cpu() {
    let Some(mut gpu) = gpu() else {
        eprintln!(
            "shadows against vello cpu: skipped, no GPU adapter"
        );
        return;
    };
    let mut list = DisplayList::new();
    shadowed(&mut list);
    let (ours, theirs) = both(&mut gpu, &list);
    let mut cpu = scenery_render_vello_cpu::Renderer::new(
        WIDTH as u16,
        HEIGHT as u16,
    );
    list.replay(&mut cpu);
    let reference =
        cpu.render_to_pixmap(BACKGROUND).data_as_u8_slice().to_vec();
    for (name, pixels) in [("vello", &theirs), ("wgpu", &ours)] {
        capture(&format!("shadowed-{name}-cpu"), pixels, &reference);
        let difference = compare(pixels, &reference);
        eprintln!("{name} against vello cpu: {difference:?}");
        assert_eq!(difference.wrong, 0, "{name}: {difference:?}");
        assert!(
            difference.mean < MASK_MEAN,
            "{name}: {difference:?}"
        );
    }
}

#[test]
fn gradients_match_vello() {
    check("gradients", gradients, GRADIENT_MEAN);
}

#[test]
fn several_gradients_match_vello() {
    check("several gradients", several_gradients, GRADIENT_MEAN);
}

/// Vello CPU evaluates gradients at pixel centres, as we do, so ours are
/// held closer to it than to Vello.
#[test]
fn several_gradients_match_vello_cpu() {
    check_cpu("several gradients cpu", several_gradients);
}

/// Not held to Vello, which has a sharp change of colour up to a pixel
/// away, sampling at pixels' corners.
#[test]
fn css_gradients_match_vello_cpu() {
    check_cpu("css gradients cpu", css_gradients);
}

fn check_cpu(name: &str, paint: fn(&mut DisplayList)) {
    let Some(mut gpu) = gpu() else {
        eprintln!("{name}: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    paint(&mut list);
    let (ours, vello) = both(&mut gpu, &list);
    let mut cpu = scenery_render_vello_cpu::Renderer::new(
        WIDTH as u16,
        HEIGHT as u16,
    );
    list.replay(&mut cpu);
    let reference =
        cpu.render_to_pixmap(BACKGROUND).data_as_u8_slice().to_vec();
    capture(name, &ours, &reference);
    let beside = compare(&ours, &vello);
    let difference = compare(&ours, &reference);
    eprintln!("{name}: {difference:?}; vello: {beside:?}");
    assert_eq!(difference.wrong, 0, "{name}: {difference:?}");
    assert!(difference.mean < MEAN, "{name}: {difference:?}");
}

#[test]
fn a_shape_cuts_several_gradients_as_one() {
    let Some(mut gpu) = gpu() else {
        eprintln!("stacked gradients: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    stacked_gradients(&mut list, Rect::new(20.0, 20.0, 220.0, 160.0));
    let (ours, vello) = both(&mut gpu, &list);
    for (name, pixels) in [("wgpu", ours), ("vello", vello)] {
        // The background's own green, and a step of rounding.
        let green = pixels.chunks(4).map(|p| p[1]).max();
        assert!(green <= Some(29), "{name}: green shows: {green:?}");
    }
}

/// Under a non-uniform scale a linear gradient's bands tilt with the
/// shape, as the affine map from its space requires. Vello projects onto
/// the gradient's line on screen instead, keeping the bands square to it,
/// so this compares with the expected colours rather than with Vello.
#[test]
fn a_gradient_tilts_with_an_uneven_scale() {
    let Some(mut gpu) = gpu() else {
        eprintln!("uneven gradient: skipped, no GPU adapter");
        return;
    };
    let orange = Color::from_rgb8(255, 134, 47);
    let blue = Color::from_rgb8(80, 160, 255);
    let gradient = Gradient::new_linear((-6.0, -6.0), (6.0, 6.0))
        .with_stops([orange, blue]);
    let (x, y, squash) = (160.0, 100.0, 0.6);
    let mut list = DisplayList::new();
    list.rect(
        Affine::translate((x, y))
            * Affine::scale_non_uniform(1.0, squash),
        RoundedBox::new(Rect::new(-30.0, -20.0, 30.0, 20.0), 0.0),
        Paint {
            fill: Some(Fill::Gradient {
                gradient: &gradient,
                transform: Affine::IDENTITY,
            }),
            stroke: None,
        },
    );
    let (ours, _) = both(&mut gpu, &list);
    let [o, b] = [orange, blue].map(|c| c.to_rgba8().to_u8_array());
    for column in 150..=170_u32 {
        // The pixel's centre in the gradient's space, and how far along.
        let (dx, dy) = (f64::from(column) + 0.5 - x, 100.5 - y);
        let t = ((dx + dy / squash + 12.0) / 24.0).clamp(0.0, 1.0);
        let at = (100 * WIDTH + column) as usize * 4;
        for channel in 0..3 {
            let expected = f64::from(o[channel])
                + (f64::from(b[channel]) - f64::from(o[channel])) * t;
            let got = f64::from(ours[at + channel]);
            assert!(
                (got - expected).abs() <= 2.0,
                "column {column}, channel {channel}: {got} not {expected:.1}"
            );
        }
    }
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

/// A section, such as a host's playback controls over a movie, draws over
/// what came before it.
#[test]
fn a_section_draws_on_top() {
    let Some(mut gpu) = gpu() else {
        eprintln!("section: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    shapes(&mut list);
    list.section();
    let bar = Stroke::new(6.0);
    list.segment(
        Affine::IDENTITY,
        Line::new((0.0, 100.0), (320.0, 100.0)),
        StrokePaint {
            style: &bar,
            color: Color::from_rgba8(255, 255, 255, 200),
        },
    );
    let (ours, theirs) = both(&mut gpu, &list);
    let difference = compare(&ours, &theirs);
    eprintln!("section: {difference:?}");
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
        Glyph, GlyphMethod, GlyphRun, GlyphStyle, GlyphTransform,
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
                method: GlyphMethod::Vector,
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

/// `list` drawn by `renderer`, into a new target.
fn drawn(
    gpu: &Gpu,
    renderer: &mut Renderer,
    list: &DisplayList,
) -> Vec<u8> {
    let texture = target(&gpu.device, false);
    let view =
        texture.create_view(&wgpu::TextureViewDescriptor::default());
    renderer
        .render(
            &gpu.device,
            &gpu.queue,
            Frame {
                list,
                background: BACKGROUND,
            },
            Target {
                view: &view,
                width: WIDTH,
                height: HEIGHT,
            },
        )
        .expect("the wgpu backend draws");
    read(gpu, &texture)
}

/// A line of text at `x`, which `vello_gpu` draws.
fn word(list: &mut DisplayList, x: f64) {
    use scenery_render::{Glyph, GlyphMethod, GlyphRun, GlyphStyle};
    // One font, as a host keeps it: each loaded is another font.
    static FONT: LazyLock<peniko::FontData> = LazyLock::new(|| {
        peniko::FontData::new(
            peniko::Blob::new(Arc::new(
                include_bytes!(
                    "../../scenery_text/fonts/FiraSans-Regular.ttf"
                )
                .to_vec(),
            )),
            0,
        )
    });
    list.glyphs(
        GlyphRun {
            transform: Affine::translate((x, 100.0)),
            font: &FONT,
            font_size: 24.0,
            normalized_coords: &[],
            style: GlyphStyle::Fill,
            method: GlyphMethod::Vector,
        },
        (0..8).map(|glyph| {
            Glyph::new(
                36 + glyph,
                16.0 * glyph as f32,
                0.0,
                Color::WHITE,
            )
        }),
    );
}

/// Runs kept from one frame to the next draw what preparing them again
/// would, for longer than `vello_gpu` keeps anything it isn't using.
#[test]
fn unchanged_runs_are_drawn_again() {
    let Some(gpu) = gpu() else {
        eprintln!("reuse: skipped, no GPU adapter");
        return;
    };
    type Painter = fn(&mut DisplayList);
    let scenes: [(&str, Painter); 5] = [
        ("mixed", mixed),
        ("clipped", clipped),
        ("masked", masked),
        ("gradients", gradients),
        ("text", |list| word(list, 20.0)),
    ];
    for (name, paint) in scenes {
        let paint = |list: &mut DisplayList| {
            paint(list);
            list.section();
            word(list, 120.0);
        };
        let mut list = DisplayList::new();
        paint(&mut list);
        let mut renderer = Renderer::new(&gpu.device, None);
        let first = drawn(&gpu, &mut renderer, &list);
        assert_eq!(renderer.stats().reused_runs, 0, "{name}");
        let mut last = Vec::new();
        for _ in 0..200 {
            // Recorded afresh, as a host does: equal, not the same.
            list.clear();
            paint(&mut list);
            last = drawn(&gpu, &mut renderer, &list);
        }
        let stats = renderer.stats();
        assert!(stats.vector_runs > 0, "{name}: {stats:?}");
        assert_eq!(stats.reused_runs, stats.vector_runs, "{name}");
        assert!(first == last, "{name}: kept runs changed");
    }
}

/// A run is prepared again when anything that shows in it changes, and
/// only that run.
#[test]
fn changed_runs_are_prepared_again() {
    let Some(gpu) = gpu() else {
        eprintln!("changes: skipped, no GPU adapter");
        return;
    };
    // Two runs of text with a shape between them, the second clipped.
    let scene = |first: f64, second: f64, clip: f64, runs: usize| {
        let mut list = DisplayList::new();
        if runs > 0 {
            word(&mut list, first);
        }
        if runs > 1 {
            list.rect(
                Affine::IDENTITY,
                RoundedBox::new(
                    Rect::new(0.0, 90.0, 320.0, 110.0),
                    0.0,
                ),
                fill(Color::from_rgb8(80, 120, 200)),
            );
            list.push_clip(
                Affine::IDENTITY,
                Rect::new(0.0, 0.0, clip, 200.0).into(),
            );
            word(&mut list, second);
            list.pop_clip();
        }
        list
    };
    // And a section over them, kept apart though nothing is between.
    let under = |x: f64, mut list: DisplayList| {
        list.section();
        word(&mut list, x);
        list
    };
    let mut renderer = Renderer::new(&gpu.device, None);
    // Each frame, and how many of its runs the one before it had.
    let frames = [
        (scene(20.0, 40.0, 200.0, 2), 0),
        (under(60.0, scene(20.0, 40.0, 200.0, 2)), 2),
        (under(60.0, scene(20.0, 41.0, 200.0, 2)), 2),
        (under(70.0, scene(21.0, 41.0, 200.0, 2)), 1),
        (scene(21.0, 41.0, 150.0, 2), 1),
        (under(70.0, scene(21.0, 41.0, 150.0, 1)), 1),
        (under(80.0, scene(21.0, 41.0, 150.0, 1)), 1),
        (under(80.0, scene(21.0, 41.0, 150.0, 0)), 0),
    ];
    for (index, (list, reused)) in frames.iter().enumerate() {
        let kept = drawn(&gpu, &mut renderer, list);
        let stats = renderer.stats();
        assert_eq!(stats.reused_runs, *reused, "{index}: {stats:?}");
        let mut fresh = Renderer::new(&gpu.device, None);
        let fresh = drawn(&gpu, &mut fresh, list);
        assert!(kept == fresh, "frame {index} differs");
    }
}

/// A new target size prepares every run again, for that size.
#[test]
fn a_new_size_prepares_every_run_again() {
    let Some(gpu) = gpu() else {
        eprintln!("resize: skipped, no GPU adapter");
        return;
    };
    let mut list = DisplayList::new();
    mixed(&mut list);
    let mut renderer = Renderer::new(&gpu.device, None);
    let first = drawn(&gpu, &mut renderer, &list);
    let small = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("a smaller target"),
        size: wgpu::Extent3d {
            width: WIDTH / 2,
            height: HEIGHT / 2,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    renderer
        .render(
            &gpu.device,
            &gpu.queue,
            Frame {
                list: &list,
                background: BACKGROUND,
            },
            Target {
                view: &small.create_view(
                    &wgpu::TextureViewDescriptor::default(),
                ),
                width: WIDTH / 2,
                height: HEIGHT / 2,
            },
        )
        .expect("the wgpu backend draws");
    assert_eq!(renderer.stats().reused_runs, 0);
    let again = drawn(&gpu, &mut renderer, &list);
    assert_eq!(renderer.stats().reused_runs, 0);
    assert!(first == again, "back at the first size, it differs");
}

#[cfg(feature = "text-atlas")]
/// Fira Sans, loaded once, as a host keeps a font.
fn fira() -> &'static peniko::FontData {
    static FONT: LazyLock<peniko::FontData> = LazyLock::new(|| {
        peniko::FontData::new(
            peniko::Blob::new(Arc::new(
                include_bytes!(
                    "../../scenery_text/fonts/FiraSans-Regular.ttf"
                )
                .to_vec(),
            )),
            0,
        )
    });
    &FONT
}

#[cfg(feature = "text-atlas")]
/// Lines of UI-sized text drawn `method`'s way, moved by `shift`: light on
/// the dark background, dark on a light box, one line clipped and one at
/// the window's scale of 1.5.
fn text(
    list: &mut DisplayList,
    method: scenery_render::GlyphMethod,
    shift: (f64, f64),
) {
    use scenery_render::{Glyph, GlyphRun, GlyphStyle};
    let line = |list: &mut DisplayList,
                transform: Affine,
                size: f32,
                color: Color| {
        list.glyphs(
            GlyphRun {
                transform: Affine::translate(shift) * transform,
                font: fira(),
                font_size: size,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method,
            },
            // Letters and a space, at advances that fall between pixels.
            (0..14).map(|glyph| {
                Glyph::new(
                    if glyph == 6 { 2 } else { 36 + glyph * 3 },
                    size * 0.55 * glyph as f32,
                    0.0,
                    color,
                )
            }),
        );
    };
    let light = Color::from_rgb8(236, 236, 244);
    line(list, Affine::translate((10.3, 24.0)), 13.0, light);
    line(list, Affine::translate((10.0, 46.6)), 16.0, light);
    list.rect(
        Affine::translate(shift),
        RoundedBox::new(Rect::new(6.0, 56.0, 200.0, 96.0), 6.0),
        fill(light),
    );
    line(
        list,
        Affine::translate((12.6, 82.0)),
        20.0,
        Color::from_rgb8(28, 28, 46),
    );
    list.push_clip(
        Affine::translate(shift),
        Rect::new(10.0, 100.0, 120.0, 140.0).into(),
    );
    line(
        list,
        Affine::translate((10.0, 128.0)),
        24.0,
        Color::from_rgb8(255, 134, 47),
    );
    list.pop_clip();
    line(
        list,
        Affine::scale(1.5) * Affine::translate((6.4, 116.0)),
        12.0,
        light,
    );
}

#[cfg(feature = "text-atlas")]
/// Atlas text is hinted and snapped, so its pixels differ from outlines,
/// but only at edges and by little: it is the same text in the same place.
#[test]
fn atlas_text_matches_vector_text() {
    use scenery_render::GlyphMethod;
    let Some(gpu) = gpu() else {
        eprintln!("atlas text: skipped, no GPU adapter");
        return;
    };
    let mut renderer = Renderer::new(&gpu.device, None);
    // Outlines are uncorrected: compare like with like.
    renderer.set_text_correction(false);
    let mut atlas = DisplayList::new();
    text(&mut atlas, GlyphMethod::Atlas, (0.0, 0.0));
    let ours = drawn(&gpu, &mut renderer, &atlas);
    let stats = renderer.stats();
    assert_eq!(stats.vector_items, 0, "{stats:?}");
    assert!(stats.atlas_glyphs > 60, "{stats:?}");
    assert_eq!(stats.atlas_size, 1024);

    let mut vector = DisplayList::new();
    text(&mut vector, GlyphMethod::Vector, (0.0, 0.0));
    let theirs =
        drawn(&gpu, &mut Renderer::new(&gpu.device, None), &vector);
    capture("atlas-text", &ours, &theirs);
    let difference = compare(&ours, &theirs);
    eprintln!("atlas text against outlines: {difference:?}");
    assert!(difference.mean < 4.0, "{difference:?}");
    assert!(difference.wrong < 400, "{difference:?}");
}

#[cfg(feature = "text-atlas")]
/// Moving atlas text by whole pixels, as scrolling does, finds every glyph
/// in the atlas and draws the same pixels, moved.
#[test]
fn atlas_text_moved_by_whole_pixels_is_the_same_picture_moved() {
    use scenery_render::GlyphMethod;
    let Some(gpu) = gpu() else {
        eprintln!("atlas text: skipped, no GPU adapter");
        return;
    };
    let mut renderer = Renderer::new(&gpu.device, None);
    let mut list = DisplayList::new();
    text(&mut list, GlyphMethod::Atlas, (0.0, 0.0));
    let first = drawn(&gpu, &mut renderer, &list);
    assert!(renderer.stats().atlas_misses > 0);
    let (dx, dy) = (7_usize, 5_usize);
    list.clear();
    text(&mut list, GlyphMethod::Atlas, (dx as f64, dy as f64));
    let moved = drawn(&gpu, &mut renderer, &list);
    let stats = renderer.stats();
    assert_eq!(stats.atlas_misses, 0, "{stats:?}");
    assert!(stats.atlas_hits > 60, "{stats:?}");
    let width = WIDTH as usize;
    for y in 0..HEIGHT as usize - dy {
        for x in 0..width - dx {
            let at = |x: usize, y: usize| (y * width + x) * 4;
            assert_eq!(
                first[at(x, y)..at(x, y) + 4],
                moved[at(x + dx, y + dy)..at(x + dx, y + dy) + 4],
                "({x}, {y})"
            );
        }
    }
}

#[cfg(feature = "text-atlas")]
/// When the atlas outgrows its texture, what the texture held is copied
/// into the larger one: text drawn before draws the same after.
#[test]
fn atlas_growth_keeps_what_the_texture_held() {
    use scenery_render::{Glyph, GlyphMethod, GlyphRun, GlyphStyle};
    let Some(gpu) = gpu() else {
        eprintln!("atlas growth: skipped, no GPU adapter");
        return;
    };
    let mut renderer = Renderer::new(&gpu.device, None);
    let mut list = DisplayList::new();
    text(&mut list, GlyphMethod::Atlas, (0.0, 0.0));
    let before = drawn(&gpu, &mut renderer, &list);
    // The same text and large glyphs below it, until the atlas has to
    // grow. The text stays in use, so the soft limit can't evict it.
    let mut large = DisplayList::new();
    text(&mut large, GlyphMethod::Atlas, (0.0, 0.0));
    for size in [96.0, 104.0, 112.0, 120.0, 128.0] {
        large.glyphs(
            GlyphRun {
                transform: Affine::translate((0.0, 190.0)),
                font: fira(),
                font_size: size,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method: GlyphMethod::Atlas,
            },
            (36..96).map(|id| Glyph::new(id, 0.0, 0.0, Color::WHITE)),
        );
    }
    drawn(&gpu, &mut renderer, &large);
    assert!(
        renderer.stats().atlas_size > 1024,
        "{:?}",
        renderer.stats()
    );
    let after = drawn(&gpu, &mut renderer, &list);
    assert_eq!(renderer.stats().atlas_misses, 0);
    assert!(before == after, "{:?}", compare(&before, &after));
}
