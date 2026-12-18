//! Frame cost of the wgpu backend against Vello alone, on this machine's
//! GPU, printed as a table:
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
//! The Vello side records the list into a `vello::Scene` and renders it,
//! which is what a host drawing with Vello does each frame; painting the
//! scene's objects (the same for both) is not included.

use std::sync::Arc;
use std::time::{Duration, Instant};

use kurbo::{
    Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Stroke,
};
use peniko::{Blob, Color, FontData, Gradient};
use scenery_render::{
    DisplayList, Feather, Fill, Glyph, GlyphRun, GlyphStyle, Mask,
    Paint, RoundedBox, Shadow, Sink, StrokePaint,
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

#[derive(Debug, Clone, Copy)]
enum Backend {
    Vello,
    Wgpu,
}

/// What drawing a scene one way costs.
struct Cost {
    /// The median CPU time of one frame's drawing call.
    cpu: Duration,
    /// The time per frame when frames are drawn back to back.
    frame: Duration,
    /// How the wgpu backend split the frame.
    stats: scenery_render_wgpu::Stats,
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

/// Draws `list` with one backend, reusing everything that a host would
/// keep between frames.
struct Drawer {
    backend: Backend,
    view: wgpu::TextureView,
    renderer: Renderer,
    scene: vello::Scene,
}

impl Drawer {
    fn new(gpu: &Gpu, backend: Backend) -> Self {
        // Vello writes the frame from a compute shader; the wgpu backend
        // only renders into it.
        let storage = match backend {
            Backend::Vello => wgpu::TextureUsages::STORAGE_BINDING,
            Backend::Wgpu => wgpu::TextureUsages::empty(),
        };
        let texture =
            gpu.device.create_texture(&wgpu::TextureDescriptor {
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | storage,
                view_formats: &[],
            });
        Self {
            backend,
            view: texture
                .create_view(&wgpu::TextureViewDescriptor::default()),
            renderer: Renderer::new(&gpu.device, None),
            scene: vello::Scene::new(),
        }
    }

    fn draw(&mut self, gpu: &mut Gpu, list: &DisplayList) {
        match self.backend {
            Backend::Vello => {
                self.scene.reset();
                list.replay(
                    &mut scenery_render_vello::Recorder::new(
                        &mut self.scene,
                    ),
                );
                gpu.vello
                    .render_to_texture(
                        &gpu.device,
                        &gpu.queue,
                        &self.scene,
                        &self.view,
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
            Backend::Wgpu => {
                self.renderer
                    .render(
                        &gpu.device,
                        &gpu.queue,
                        Frame {
                            list,
                            background: BACKGROUND,
                            overlay: None,
                        },
                        Target {
                            view: &self.view,
                            width: WIDTH,
                            height: HEIGHT,
                        },
                    )
                    .expect("the wgpu backend draws");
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
    backend: Backend,
) -> Cost {
    let mut drawer = Drawer::new(gpu, backend);
    let mut cpu = Vec::with_capacity(FRAMES);
    for frame in 0..WARMUP + FRAMES {
        let start = Instant::now();
        drawer.draw(gpu, list);
        let elapsed = start.elapsed();
        wait(gpu);
        if frame >= WARMUP {
            cpu.push(elapsed);
        }
    }
    let start = Instant::now();
    for _ in 0..FRAMES {
        drawer.draw(gpu, list);
    }
    wait(gpu);
    Cost {
        cpu: median(cpu),
        frame: start.elapsed() / FRAMES as u32,
        stats: drawer.renderer.stats(),
    }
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
    let font = FontData::new(
        Blob::new(Arc::new(
            include_bytes!(
                "../../scenery_text/fonts/FiraSans-Regular.ttf"
            )
            .to_vec(),
        )),
        0,
    );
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

fn main() {
    let filter =
        std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter; nothing measured");
        return;
    };
    let scenes = [
        ("2k bars, curves under and over", bars(2_000)),
        ("the same, in a plot clip", clipped_bars(2_000)),
        ("the same, in a turned clip", turned_clip_bars(2_000, 0.0)),
        (
            "the same, turned and rounded",
            turned_clip_bars(2_000, 24.0),
        ),
        ("10k simple shapes", shapes(10_000)),
        (
            "10k + 101 gradients, instanced",
            gradient_cards(10_000, true),
        ),
        (
            "10k + 101 gradients, by Vello",
            gradient_cards(10_000, false),
        ),
        ("50k simple shapes", shapes(50_000)),
        ("1k cards, outer shadows", shadowed_cards(1_000, false)),
        ("1k cards, inset shadows", shadowed_cards(1_000, true)),
        ("500 curves, nothing instanced", curves(500)),
        ("50 layers of shapes and dashes", alternating(50)),
        ("axis strip, open", axis_strip(StripEdge::Open)),
        ("axis strip, clipped", axis_strip(StripEdge::Clip)),
        ("axis strip, feathered mask", axis_strip(StripEdge::Mask)),
        (
            "axis strip, gradient overlay",
            axis_strip(StripEdge::Overlay),
        ),
    ];
    println!(
        "{:<34} {:>11} {:>11} {:>11} {:>11}",
        "scene (1920x1080)",
        "Vello CPU",
        "wgpu CPU",
        "Vello frame",
        "wgpu frame"
    );
    for (name, list) in &scenes {
        if filter
            .as_ref()
            .is_some_and(|filter| !name.contains(filter.as_str()))
        {
            continue;
        }
        let vello = measure(&mut gpu, list, Backend::Vello);
        let wgpu = measure(&mut gpu, list, Backend::Wgpu);
        let ms =
            |d: Duration| format!("{:.3} ms", d.as_secs_f64() * 1e3);
        println!(
            "{name:<34} {:>11} {:>11} {:>11} {:>11}",
            ms(vello.cpu),
            ms(wgpu.cpu),
            ms(vello.frame),
            ms(wgpu.frame)
        );
        eprintln!("  {:?}", wgpu.stats);
    }
}
