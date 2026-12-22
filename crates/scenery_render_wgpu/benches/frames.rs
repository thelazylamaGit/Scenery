//! Frame cost of every backend, on this machine, printed as two tables:
//!
//! - **CPU:** the time of one frame's drawing call, waiting for the GPU
//!   after each frame so frames don't overlap.
//! - **Frame:** frames drawn back to back with one wait at the end, divided
//!   by their number: the cost per frame of whichever of the CPU and GPU is
//!   slower, which is what decides the frame rate.
//!
//! Run pinned to the performance cores, optionally only the scenes whose
//! names contain a filter:
//!   ./scripts/bench.ps1 -p scenery_render_wgpu --bench frames [-- filter]
//!
//! The backends are Vello, `vello_gpu` alone, the wgpu backend (instanced
//! shapes, `vello_gpu` for the rest) and Vello CPU on one thread, which
//! uses no GPU, so its two costs are the same. All but wgpu replay the list
//! into a scene of their own and render it, which is what a host drawing
//! with them does each frame; painting the scene's objects (the same for
//! all) is not included.
//!
//! Every frame differs from the one before: the scene moves back and
//! forth, an eighth of a pixel, or a whole pixel down for the scenes that
//! say they scroll. The "wgpu still" column is the wgpu backend drawing
//! the same frame again, when it needn't prepare any path twice.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kurbo::{
    Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Stroke,
};
use peniko::{Blob, Color, FontData, Gradient};
use scenery_render::{
    DisplayList, Feather, Fill, Glyph, GlyphMethod, GlyphRun,
    GlyphStyle, Item, Mask, Paint, RoundedBox, Shadow, Sink,
    StrokePaint,
};
use scenery_render_wgpu::{Frame, Renderer, TARGET_FORMAT, Target};
use vello::wgpu;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const BACKGROUND: Color = Color::from_rgb8(28, 28, 46);
const WARMUP: usize = 10;
const FRAMES: usize = 60;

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
    let info = adapter.get_info();
    eprintln!("adapter: {} ({:?})", info.name, info.backend);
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    Vello,
    VelloGpu,
    Wgpu,
    /// Drawing a frame that doesn't change.
    WgpuStill,
    VelloCpu,
}

impl Backend {
    /// The table's columns.
    const ALL: [Self; 5] = [
        Self::Vello,
        Self::VelloGpu,
        Self::Wgpu,
        Self::WgpuStill,
        Self::VelloCpu,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Vello => "Vello",
            Self::VelloGpu => "vello_gpu",
            Self::Wgpu => "wgpu",
            Self::WgpuStill => "wgpu still",
            Self::VelloCpu => "Vello CPU",
        }
    }
}

/// What drawing a scene one way costs.
struct Cost {
    /// The median CPU time of one frame's drawing call.
    cpu: Duration,
    /// The time per frame when frames are drawn back to back.
    frame: Duration,
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

/// Draws lists with one backend, reusing everything that a host would
/// keep between frames.
enum Drawer {
    Vello {
        scene: Box<vello::Scene>,
        view: wgpu::TextureView,
    },
    VelloGpu {
        renderer: Box<scenery_render_vello_gpu::Renderer>,
        view: wgpu::TextureView,
    },
    Wgpu {
        renderer: Box<Renderer>,
        view: wgpu::TextureView,
    },
    VelloCpu {
        renderer: Box<scenery_render_vello_cpu::Renderer>,
        pixels: Vec<u8>,
    },
}

/// A texture to draw frames into, with `usage` besides rendering.
fn target(
    gpu: &Gpu,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("frame"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

impl Drawer {
    fn new(gpu: &Gpu, backend: Backend) -> Self {
        let none = wgpu::TextureUsages::empty();
        let (width, height) = (WIDTH as u16, HEIGHT as u16);
        match backend {
            Backend::Vello => Self::Vello {
                scene: Box::default(),
                // Vello writes the frame from a compute shader; the others
                // only render into it.
                view: target(
                    gpu,
                    wgpu::TextureUsages::STORAGE_BINDING,
                ),
            },
            Backend::VelloGpu => Self::VelloGpu {
                renderer: Box::new(
                    scenery_render_vello_gpu::Renderer::new(
                        &gpu.device,
                        &gpu.queue,
                        TARGET_FORMAT,
                        width,
                        height,
                        None,
                    ),
                ),
                view: target(gpu, none),
            },
            Backend::Wgpu | Backend::WgpuStill => Self::Wgpu {
                renderer: Box::new(Renderer::new(&gpu.device, None)),
                view: target(gpu, none),
            },
            Backend::VelloCpu => Self::VelloCpu {
                renderer: Box::new(
                    scenery_render_vello_cpu::Renderer::new(
                        width, height,
                    ),
                ),
                pixels: vec![0; (WIDTH * HEIGHT * 4) as usize],
            },
        }
    }

    fn draw(&mut self, gpu: &mut Gpu, list: &DisplayList) {
        match self {
            Self::Vello { scene, view } => {
                scene.reset();
                list.replay(
                    &mut scenery_render_vello::Recorder::new(scene),
                );
                gpu.vello
                    .render_to_texture(
                        &gpu.device,
                        &gpu.queue,
                        scene,
                        view,
                        &vello::RenderParams {
                            base_color: BACKGROUND,
                            width: WIDTH,
                            height: HEIGHT,
                            antialiasing_method:
                                vello::AaConfig::Area,
                        },
                    )
                    .expect("vello draws");
            }
            Self::VelloGpu { renderer, view } => {
                renderer.reset();
                list.replay(&mut **renderer);
                let mut encoder = gpu.device.create_command_encoder(
                    &wgpu::CommandEncoderDescriptor::default(),
                );
                renderer
                    .render(&mut encoder, view, Some(BACKGROUND))
                    .expect("vello_gpu draws");
                gpu.queue.submit([encoder.finish()]);
            }
            Self::Wgpu { renderer, view } => {
                renderer
                    .render(
                        &gpu.device,
                        &gpu.queue,
                        Frame {
                            list,
                            background: BACKGROUND,
                        },
                        Target {
                            view,
                            width: WIDTH,
                            height: HEIGHT,
                        },
                    )
                    .expect("the wgpu backend draws");
            }
            Self::VelloCpu { renderer, pixels } => {
                renderer.reset();
                list.replay(&mut **renderer);
                renderer.render(BACKGROUND, pixels);
            }
        }
    }
}

fn wait(gpu: &Gpu) {
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .expect("the GPU finishes");
}

fn measure(
    gpu: &mut Gpu,
    list: &DisplayList,
    by: (f64, f64),
    backend: Backend,
) -> Cost {
    let mut drawer = Drawer::new(gpu, backend);
    let moved = moved(list, by);
    let pair = match backend {
        Backend::WgpuStill => [list, list],
        _ => [list, &moved],
    };
    // Vello CPU takes tens of milliseconds a frame.
    let (warmup, frames) = match backend {
        Backend::VelloCpu => (2, 12),
        _ => (WARMUP, FRAMES),
    };
    let mut cpu = Vec::with_capacity(frames);
    for frame in 0..warmup + frames {
        let start = Instant::now();
        drawer.draw(gpu, pair[frame % 2]);
        let elapsed = start.elapsed();
        wait(gpu);
        if frame >= warmup {
            cpu.push(elapsed);
        }
    }
    if let Drawer::Wgpu { renderer, .. } = &drawer {
        // How the wgpu backend split the frame, beside the tables.
        eprintln!("  {:?}", renderer.stats());
    }
    let cpu = median(cpu);
    if backend == Backend::VelloCpu {
        return Cost { cpu, frame: cpu };
    }
    let start = Instant::now();
    for frame in 0..frames {
        drawer.draw(gpu, pair[frame % 2]);
    }
    wait(gpu);
    Cost {
        cpu,
        frame: start.elapsed() / frames as u32,
    }
}

/// `list`, every item of it moved `by`.
fn moved(list: &DisplayList, by: (f64, f64)) -> DisplayList {
    let by = Affine::translate(by);
    let mut moved = DisplayList::new();
    for mut item in list.items() {
        match &mut item {
            Item::Rect { transform, .. }
            | Item::Circle { transform, .. }
            | Item::Segment { transform, .. }
            | Item::Outline { transform, .. }
            | Item::Path { transform, .. }
            | Item::BoxShadow { transform, .. }
            | Item::PushClip { transform, .. }
            | Item::PushMask { transform, .. }
            | Item::Glyphs {
                run: GlyphRun { transform, .. },
                ..
            } => *transform = by * *transform,
            // The ends of clips and masks have no place of their own.
            _ => {}
        }
        item.replay(&mut moved);
    }
    moved
}

// ---- Scenes ---------------------------------------------------------------

fn fill(color: Color) -> Paint<'static> {
    Paint {
        fill: Some(color.into()),
        stroke: None,
    }
}

fn hue(index: usize) -> Color {
    let t = (index % 64) as f32 / 64.0;
    Color::new([
        0.3 + 0.7 * t,
        0.9 - 0.6 * t,
        0.4 + 0.3 * (1.0 - t),
        1.0,
    ])
}

fn curve(seed: usize, y: f64) -> Arc<BezPath> {
    let offset = (seed % 7) as f64 * 40.0;
    let mut path = BezPath::new();
    path.move_to((0.0, y));
    path.curve_to(
        (500.0 + offset, y - 300.0),
        (1300.0 - offset, y + 300.0),
        (1920.0, y),
    );
    Arc::new(path)
}

/// Bars with outlines, some rounded, with curves drawn under and over them.
fn bars(count: usize) -> DisplayList {
    let outline = Stroke::new(2.0).with_join(Join::Miter);
    let line = Stroke::new(3.0);
    let mut list = DisplayList::new();
    for index in 0..20 {
        list.path(
            Affine::IDENTITY,
            &curve(index, 100.0 + index as f64 * 45.0),
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &line,
                    color: Color::from_rgba8(255, 255, 255, 60),
                }),
            },
        );
    }
    let columns = 100;
    let width = 1800.0 / columns as f64;
    for index in 0..count {
        let column = index % columns;
        let row = index / columns;
        let height = 8.0 + ((index * 37) % 50) as f64;
        let x = 60.0 + column as f64 * width;
        let y = 1040.0 - row as f64 * 52.0;
        list.rect(
            Affine::translate((x, y)),
            RoundedBox::new(
                Rect::new(0.0, -height, width * 0.8, 0.0),
                if index % 3 == 0 { 3.0 } else { 0.0 },
            ),
            Paint {
                fill: Some(hue(index).into()),
                stroke: Some(StrokePaint {
                    style: &outline,
                    color: Color::WHITE,
                }),
            },
        );
    }
    for index in 0..20 {
        list.path(
            Affine::IDENTITY,
            &curve(index + 3, 120.0 + index as f64 * 45.0),
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &line,
                    color: Color::from_rgb8(255, 80, 80),
                }),
            },
        );
    }
    list
}

/// Rectangles, circles and segments spread over the frame, rotated.
fn shapes(count: usize) -> DisplayList {
    let outline = Stroke::new(1.5);
    let segment = Stroke::new(3.0).with_caps(Cap::Round);
    let mut list = DisplayList::new();
    let columns = (count as f64).sqrt().ceil() as usize;
    let step_x = 1900.0 / columns as f64;
    let step_y = 1060.0 / columns as f64;
    for index in 0..count {
        let x = 10.0 + (index % columns) as f64 * step_x;
        let y = 10.0 + (index / columns) as f64 * step_y;
        let at = Affine::translate((x, y))
            * Affine::rotate(index as f64 * 0.1);
        let size = (step_x.min(step_y) * 0.4).max(1.0);
        match index % 3 {
            0 => list.rect(
                at,
                RoundedBox::new(
                    Rect::new(-size, -size * 0.6, size, size * 0.6),
                    size * 0.2,
                ),
                Paint {
                    fill: Some(hue(index).into()),
                    stroke: Some(StrokePaint {
                        style: &outline,
                        color: Color::WHITE,
                    }),
                },
            ),
            1 => list.circle(
                at,
                Circle::new(Point::ZERO, size * 0.7),
                fill(hue(index)),
            ),
            _ => list.segment(
                at,
                Line::new((-size, 0.0), (size, 0.0)),
                StrokePaint {
                    style: &segment,
                    color: hue(index),
                },
            ),
        }
    }
    list
}

/// A gradient the shape pipeline draws (linear) or one that only Vello
/// does (radial between two centres), for the same scene both ways.
fn backdrop(instanced: bool) -> Gradient {
    let stops =
        [Color::from_rgb8(40, 30, 80), Color::from_rgb8(10, 60, 90)];
    if instanced {
        Gradient::new_linear((0.0, 0.0), (0.0, 1080.0))
            .with_stops(stops)
    } else {
        Gradient::new_two_point_radial(
            (960.0, 540.0),
            0.0,
            (970.0, 540.0),
            1100.0,
        )
        .with_stops(stops)
    }
}

/// [`shapes`] over a full-frame gradient, and with 100 gradient cards
/// among them: what a gradient costs when the shape pipeline draws it,
/// and when Vello does.
fn gradient_cards(count: usize, instanced: bool) -> DisplayList {
    let gradient = backdrop(instanced);
    let paint = |gradient| Paint {
        fill: Some(Fill::Gradient {
            gradient,
            transform: Affine::IDENTITY,
        }),
        stroke: None,
    };
    let mut list = DisplayList::new();
    list.rect(
        Affine::IDENTITY,
        RoundedBox::new(Rect::new(0.0, 0.0, 1920.0, 1080.0), 0.0),
        paint(&gradient),
    );
    let shapes = shapes(count);
    let per_card = shapes.len() / 100;
    for card in 0..100 {
        shapes
            .items_in(card * per_card..(card + 1) * per_card)
            .for_each(|item| item.replay(&mut list));
        let (x, y) = (
            (card % 10) as f64 * 190.0 + 20.0,
            (card / 10) as f64 * 105.0 + 20.0,
        );
        list.rect(
            Affine::translate((x, y)),
            RoundedBox::new(Rect::new(0.0, 0.0, 120.0, 60.0), 8.0),
            paint(&gradient),
        );
    }
    list
}

/// `count` rounded cards in a grid, each with a blurred shadow: outside
/// it, under the card, or inset, over its fill.
fn shadowed_cards(count: usize, inset: bool) -> DisplayList {
    let mut list = DisplayList::new();
    let columns = 40;
    let shadow = if inset {
        Shadow::new(Color::BLACK.with_alpha(0.35))
            .offset((0.0, 3.0))
            .blur(8.0)
    } else {
        Shadow::new(Color::BLACK.with_alpha(0.3))
            .offset((0.0, 4.0))
            .blur(16.0)
            .spread(1.0)
    };
    for card in 0..count {
        let (x, y) = (
            (card % columns) as f64 * 48.0 + 6.0,
            (card / columns) as f64 * 43.0 + 6.0,
        );
        let at = Affine::translate((x, y));
        let shape =
            RoundedBox::new(Rect::new(0.0, 0.0, 36.0, 30.0), 6.0);
        if !inset {
            list.box_shadow(at, shape, shadow);
        }
        list.rect(at, shape, fill(hue(card)));
        if inset {
            list.box_shadow(at, shape, shadow.inset());
        }
    }
    list
}

/// Only curves: nothing the shape pipeline draws.
fn curves(count: usize) -> DisplayList {
    let line = Stroke::new(2.0);
    let mut list = DisplayList::new();
    for index in 0..count {
        list.path(
            Affine::IDENTITY,
            &curve(index, 40.0 + (index % 100) as f64 * 10.0),
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &line,
                    color: hue(index),
                }),
            },
        );
    }
    list
}

/// Shapes and dashed paths stacked over each other, so every one needs its
/// own layer: the worst case for splitting a frame between pipelines.
fn alternating(pairs: usize) -> DisplayList {
    let dashed = Stroke::new(4.0).with_dashes(0.0, [10.0, 6.0]);
    let mut list = DisplayList::new();
    for index in 0..pairs {
        let at = Affine::translate((960.0, 540.0))
            * Affine::rotate(index as f64 * 0.05);
        list.rect(
            at,
            RoundedBox::new(
                Rect::new(-400.0, -200.0, 400.0, 200.0),
                0.0,
            ),
            fill(hue(index).with_alpha(0.3)),
        );
        list.circle(
            at,
            Circle::new(Point::ZERO, 300.0),
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &dashed,
                    color: hue(index + 7),
                }),
            },
        );
    }
    list
}

/// [`bars`] inside a plot-area clip. Before the shape pipeline clipped, a
/// frame with any clip was Vello's alone, so the Vello column is also what
/// the backend cost here then.
fn clipped_bars(count: usize) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_clip(
        Affine::IDENTITY,
        Rect::new(40.0, 40.0, 1880.0, 1040.0).into(),
    );
    bars(count).replay(&mut list);
    list.pop_clip();
    list
}

/// [`bars`] inside a slightly turned clip with corners of `radius`, as a
/// card tilted into view. Before the shape pipeline clipped to turned
/// boxes, Vello drew everything inside one.
fn turned_clip_bars(count: usize, radius: f64) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_clip(
        Affine::translate((960.0, 540.0)) * Affine::rotate(0.05),
        RoundedBox::new(
            Rect::new(-900.0, -500.0, 900.0, 500.0),
            radius,
        )
        .into(),
    );
    bars(count).replay(&mut list);
    list.pop_clip();
    list
}

/// How an axis strip's ticks and labels leave the plot at its ends.
#[derive(Clone, Copy)]
enum StripEdge {
    /// They don't: nothing cuts them.
    Open,
    /// A hard clip.
    Clip,
    /// A mask feathered over 48 units at the left and right.
    Mask,
    /// A gradient from the background colour to transparent over 48 units
    /// at each end, drawn over them.
    Overlay,
}

/// An x axis along the bottom of the frame: 24 tick marks and 24 labels
/// of four glyphs, across a 1720-unit plot, reaching a tick past each
/// end, with the ends treated as `edge` says.
fn axis_strip(edge: StripEdge) -> DisplayList {
    let font = font();
    let plot = Rect::new(100.0, 990.0, 1820.0, 1070.0);
    let step = plot.width() / 22.0;
    let mark = Stroke::new(1.0);
    let label = Color::from_rgb8(200, 200, 210);
    let mut list = DisplayList::new();
    match edge {
        StripEdge::Clip => {
            list.push_clip(Affine::IDENTITY, plot.into())
        }
        StripEdge::Mask => list.push_mask(
            Affine::IDENTITY,
            Mask::rect(plot).feather(Feather::xy(48.0, 0.0)),
        ),
        StripEdge::Open | StripEdge::Overlay => {}
    }
    for tick in 0..24 {
        let x = plot.x0 + (f64::from(tick) - 0.5) * step;
        list.segment(
            Affine::IDENTITY,
            Line::new((x, 1000.0), (x, 1008.0)),
            StrokePaint {
                style: &mark,
                color: label,
            },
        );
        list.glyphs(
            GlyphRun {
                transform: Affine::translate((x - 16.0, 1030.0)),
                font: &font,
                font_size: 16.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method: GlyphMethod::Vector,
            },
            (0..4).map(|glyph| {
                Glyph::new(
                    36 + (tick + glyph) % 26,
                    8.0 * glyph as f32,
                    0.0,
                    label,
                )
            }),
        );
    }
    match edge {
        StripEdge::Clip => list.pop_clip(),
        StripEdge::Mask => list.pop_mask(),
        StripEdge::Overlay => {
            let fade = 48.0 / plot.width();
            let ends =
                Gradient::new_linear((plot.x0, 0.0), (plot.x1, 0.0))
                    .with_stops([
                        (0.0, BACKGROUND),
                        (fade as f32, BACKGROUND.with_alpha(0.0)),
                        (
                            1.0 - fade as f32,
                            BACKGROUND.with_alpha(0.0),
                        ),
                        (1.0, BACKGROUND),
                    ]);
            list.rect(
                Affine::IDENTITY,
                RoundedBox::new(plot, 0.0),
                Paint {
                    fill: Some(Fill::Gradient {
                        gradient: &ends,
                        transform: Affine::IDENTITY,
                    }),
                    stroke: None,
                },
            );
        }
        StripEdge::Open => {}
    }
    list
}

fn font() -> FontData {
    FontData::new(
        Blob::new(Arc::new(
            include_bytes!(
                "../../scenery_text/fonts/FiraSans-Regular.ttf"
            )
            .to_vec(),
        )),
        0,
    )
}

/// `count` letters at 16 pixels in lines of 100, each line a run of one
/// colour, drawn `method`'s way.
fn text(count: usize, method: GlyphMethod) -> DisplayList {
    let font = font();
    let mut list = DisplayList::new();
    for line in 0..count / 100 {
        let (column, row) = (line / 50, line % 50);
        let at = Affine::translate((
            20.0 + column as f64 * 950.0,
            30.0 + row as f64 * 21.0,
        ));
        list.glyphs(
            GlyphRun {
                transform: at,
                font: &font,
                font_size: 16.0,
                normalized_coords: &[],
                style: GlyphStyle::Fill,
                method,
            },
            (0..100).map(|letter| {
                Glyph::new(
                    36 + ((line * 7 + letter) % 26) as u32,
                    9.0 * letter as f32,
                    0.0,
                    hue(line),
                )
            }),
        );
    }
    list
}

fn main() {
    let filter =
        std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter; nothing measured");
        return;
    };
    // How far each scene moves between frames: an eighth of a pixel, or a
    // whole one down, as scrolling moves.
    const NUDGE: (f64, f64) = (0.125, 0.0);
    const SCROLL: (f64, f64) = (0.0, 1.0);
    let scenes = [
        ("2k bars, curves under and over", bars(2_000), NUDGE),
        ("the same, in a plot clip", clipped_bars(2_000), NUDGE),
        (
            "the same, in a turned clip",
            turned_clip_bars(2_000, 0.0),
            NUDGE,
        ),
        (
            "the same, turned and rounded",
            turned_clip_bars(2_000, 24.0),
            NUDGE,
        ),
        ("10k simple shapes", shapes(10_000), NUDGE),
        (
            "10k + 101 gradients, instanced",
            gradient_cards(10_000, true),
            NUDGE,
        ),
        (
            "10k + 101 gradients, by Vello",
            gradient_cards(10_000, false),
            NUDGE,
        ),
        ("50k simple shapes", shapes(50_000), NUDGE),
        (
            "1k cards, outer shadows",
            shadowed_cards(1_000, false),
            NUDGE,
        ),
        (
            "1k cards, inset shadows",
            shadowed_cards(1_000, true),
            NUDGE,
        ),
        ("500 curves, nothing instanced", curves(500), NUDGE),
        ("10k letters", text(10_000, GlyphMethod::Vector), NUDGE),
        (
            "10k letters, atlas",
            text(10_000, GlyphMethod::Atlas),
            NUDGE,
        ),
        (
            "10k letters, scrolled",
            text(10_000, GlyphMethod::Vector),
            SCROLL,
        ),
        (
            "10k letters, atlas, scrolled",
            text(10_000, GlyphMethod::Atlas),
            SCROLL,
        ),
        ("50 layers of shapes and dashes", alternating(50), NUDGE),
        ("axis strip, open", axis_strip(StripEdge::Open), NUDGE),
        ("axis strip, clipped", axis_strip(StripEdge::Clip), NUDGE),
        (
            "axis strip, feathered mask",
            axis_strip(StripEdge::Mask),
            NUDGE,
        ),
        (
            "axis strip, gradient overlay",
            axis_strip(StripEdge::Overlay),
            NUDGE,
        ),
    ];
    let costs: Vec<(&str, [Cost; 5])> = scenes
        .iter()
        .filter(|(name, ..)| {
            filter
                .as_ref()
                .is_none_or(|filter| name.contains(filter.as_str()))
        })
        .map(|(name, list, by)| {
            eprintln!("{name}");
            let costs = Backend::ALL
                .map(|backend| measure(&mut gpu, list, *by, backend));
            (*name, costs)
        })
        .collect();
    table("CPU per frame, ms", &costs, |cost| cost.cpu);
    table("Frames back to back, ms", &costs, |cost| cost.frame);
}

/// Prints one cost of every scene, a column per backend.
fn table(
    title: &str,
    costs: &[(&str, [Cost; 5])],
    cost: impl Fn(&Cost) -> Duration,
) {
    print!("\n{title:<34}");
    for backend in Backend::ALL {
        print!(" {:>10}", backend.name());
    }
    println!();
    for (name, costs) in costs {
        print!("{name:<34}");
        for backend in costs {
            let ms = cost(backend).as_secs_f64() * 1e3;
            print!(" {ms:>10.3}");
        }
        println!();
    }
}
