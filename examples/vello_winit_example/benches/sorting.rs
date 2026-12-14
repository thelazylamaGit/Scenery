//! Building, sampling and encoding the `sorting` example, so changes to
//! the timeline, authoring or renderer can be judged on a real scene.
//!
//! Measurements:
//!
//!   * `build`: author every animation and compile the scene.
//!   * `play`: ten windows of 60 frames at 60 fps, spread evenly over the
//!     scene so most land mid-sort. Each window starts with a jump that
//!     isn't timed. Throughput is per frame.
//!   * `seek`: 64 jumps to seeded random times. Throughput is per seek.
//!   * `encode`: the renderer recording one frame into a `vello::Scene`
//!     (CPU only; no GPU work), at a time mid-way through the scene.
//!   * `frame` and `frame_cpu`: drawing that frame at 1920×1080 on this
//!     machine's GPU, with Vello alone and with the wgpu backend. `frame`
//!     draws frames back to back and waits once, so it is the cost per
//!     frame of whichever of the CPU and GPU is slower; `frame_cpu` waits
//!     after each frame and times only the drawing call. `wgpu_shapes` and
//!     `wgpu_vector` draw only the frame's instanced shapes or only its
//!     Vello content, to show where the wgpu backend's time goes.
//!
//! `play` against `encode` shows how much of a frame's CPU time sampling
//! takes, which bounds what a faster sampler can save.
//!
//! Run pinned to the performance cores, saving or comparing a baseline:
//!   ./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --save-baseline before
//!   ./scripts/bench.ps1 -p vello_winit_example --bench sorting -- --baseline before

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{
    BenchmarkId, Criterion, Throughput, criterion_group,
    criterion_main,
};
use scenery_motiongfx::canvas::{CompiledScene, Painter, Size};
use scenery_render::DisplayList;
use scenery_render::View;
use scenery_render_vello::Recorder;
use scenery_render_wgpu::{
    Frame, Renderer, TARGET_FORMAT, Target, draws_instanced,
};
use vello::peniko::Color;
use vello::wgpu;

#[allow(dead_code, reason = "only `build_animation` is used here")]
#[path = "../examples/sorting.rs"]
mod sorting;

/// Windows per `play` run, and frames per window.
const WINDOWS: u32 = 10;
const FRAMES: u32 = 60;
/// Jumps per `seek` run.
const SEEKS: usize = 64;

type Build = fn() -> CompiledScene;

fn scenes() -> [(&'static str, Build); 1] {
    [("sorting", || {
        sorting::build_animation(&sorting::sine_instrument())
    })]
}

/// The first frame of each `play` window, spread evenly over `duration`.
fn window_starts(
    duration: Duration,
) -> impl Iterator<Item = Duration> {
    (0..WINDOWS).map(move |window| {
        duration * (2 * window + 1) / (2 * WINDOWS)
    })
}

fn seek_times(duration: Duration) -> Vec<Duration> {
    let mut state = 0x5EEC_u64;
    (0..SEEKS)
        .map(|_| {
            // SplitMix64, so the times are the same on every run.
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            Duration::from_nanos(z % duration.as_nanos() as u64)
        })
        .collect()
}

fn bench_build(c: &mut Criterion) {
    let mut group = c.benchmark_group("build");
    group.sample_size(10);
    for (name, build) in scenes() {
        group.bench_function(name, |b| b.iter(|| black_box(build())));
    }
    group.finish();
}

fn bench_sample(c: &mut Criterion) {
    let frame = Duration::from_secs(1) / 60;
    for (name, build) in scenes() {
        let mut animation = build();
        let duration = animation.duration();
        eprintln!("{name}: {:.1} s long", duration.as_secs_f64());

        let mut group = c.benchmark_group("play");
        group.throughput(Throughput::Elements(u64::from(
            WINDOWS * FRAMES,
        )));
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        for start in window_starts(duration) {
                            animation.sample(start);
                            let begin = Instant::now();
                            for index in 1..=FRAMES {
                                animation.sample(black_box(
                                    start + frame * index,
                                ));
                            }
                            timed += begin.elapsed();
                        }
                    }
                    timed
                })
            },
        );
        group.finish();

        let mut group = c.benchmark_group("seek");
        group.throughput(Throughput::Elements(SEEKS as u64));
        let times = seek_times(duration);
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter_custom(|iterations| {
                    let mut timed = Duration::ZERO;
                    for _ in 0..iterations {
                        animation.sample(Duration::ZERO);
                        let begin = Instant::now();
                        for &time in &times {
                            animation.sample(black_box(time));
                        }
                        timed += begin.elapsed();
                    }
                    timed
                })
            },
        );
        group.finish();

        let mut group = c.benchmark_group("encode");
        let size = Size::new(1280.0, 720.0);
        let mut painter = Painter::default();
        let view = View {
            viewport: size,
            canvas: size,
            scale_factor: 1.0,
        };
        let mut scene = vello::Scene::new();
        animation.sample(duration / 2);
        group.bench_function(
            BenchmarkId::from_parameter(name),
            |b| {
                b.iter(|| {
                    scene.reset();
                    painter.paint(
                        &mut animation,
                        view,
                        &mut Recorder::new(&mut scene),
                    );
                    black_box(&scene);
                })
            },
        );
        group.finish();
    }
}

/// The frame `frame` draws, in device pixels.
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vello: vello::Renderer,
    view: wgpu::TextureView,
}

impl Gpu {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_without_display_handle(),
        );
        let adapter =
            pollster::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions::default(),
            ))
            .ok()?;
        let (device, queue) = pollster::block_on(
            adapter
                .request_device(&wgpu::DeviceDescriptor::default()),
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
        let texture =
            device.create_texture(&wgpu::TextureDescriptor {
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
                    | wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            });
        let view = texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        Some(Self {
            device,
            queue,
            vello,
            view,
        })
    }

    fn wait(&self) {
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .expect("the GPU finishes");
    }
}

/// A way of drawing a display list, keeping what a host would keep
/// between frames.
#[allow(clippy::large_enum_variant, reason = "a few, made once")]
enum Drawer {
    Vello(vello::Scene),
    Wgpu(Renderer),
}

impl Drawer {
    fn draw(
        &mut self,
        gpu: &mut Gpu,
        list: &DisplayList,
        background: Color,
    ) {
        match self {
            Drawer::Vello(scene) => {
                scene.reset();
                list.replay(&mut Recorder::new(scene));
                gpu.vello
                    .render_to_texture(
                        &gpu.device,
                        &gpu.queue,
                        scene,
                        &gpu.view,
                        &vello::RenderParams {
                            base_color: background,
                            width: WIDTH,
                            height: HEIGHT,
                            antialiasing_method:
                                vello::AaConfig::Area,
                        },
                    )
                    .expect("vello draws");
            }
            Drawer::Wgpu(renderer) => renderer
                .render(
                    &gpu.device,
                    &gpu.queue,
                    &mut gpu.vello,
                    Frame {
                        list,
                        background,
                        overlay: None,
                    },
                    Target {
                        view: &gpu.view,
                        width: WIDTH,
                        height: HEIGHT,
                    },
                )
                .expect("the wgpu backend draws"),
        }
    }
}

/// The items of `list` the shape pipeline draws (`instanced`) or the rest.
fn split(list: &DisplayList, instanced: bool) -> DisplayList {
    let mut kept = DisplayList::new();
    for item in list.items() {
        if draws_instanced(&item) == instanced {
            item.replay(&mut kept);
        }
    }
    kept
}

fn bench_frame(c: &mut Criterion) {
    let Some(mut gpu) = Gpu::new() else {
        eprintln!("no GPU adapter; `frame` not measured");
        return;
    };
    for (name, build) in scenes() {
        let mut animation = build();
        animation.sample(animation.duration() / 2);
        let background = *animation.background();
        let size = Size::new(1280.0, 720.0);
        let view = View {
            viewport: size,
            canvas: size,
            scale_factor: f64::from(WIDTH) / size.width,
        };
        let mut list = DisplayList::new();
        Painter::default().paint(&mut animation, view, &mut list);
        let shapes = split(&list, true);
        let vector = split(&list, false);

        let mut wgpu = Drawer::Wgpu(Renderer::new(&gpu.device, None));
        wgpu.draw(&mut gpu, &list, background);
        if let Drawer::Wgpu(renderer) = &wgpu {
            eprintln!("{name}: {:?}", renderer.stats());
        }

        let mut drawers = [
            ("vello", Drawer::Vello(vello::Scene::new()), &list),
            ("wgpu", wgpu, &list),
            (
                "wgpu_shapes",
                Drawer::Wgpu(Renderer::new(&gpu.device, None)),
                &shapes,
            ),
            (
                "wgpu_vector",
                Drawer::Wgpu(Renderer::new(&gpu.device, None)),
                &vector,
            ),
        ];

        let mut group = c.benchmark_group("frame");
        for (backend, drawer, list) in &mut drawers {
            group.bench_function(
                BenchmarkId::new(name, *backend),
                |b| {
                    b.iter_custom(|iterations| {
                        let begin = Instant::now();
                        for _ in 0..iterations {
                            drawer.draw(&mut gpu, list, background);
                        }
                        gpu.wait();
                        begin.elapsed()
                    })
                },
            );
        }
        group.finish();

        let mut group = c.benchmark_group("frame_cpu");
        for (backend, drawer, list) in &mut drawers {
            group.bench_function(
                BenchmarkId::new(name, *backend),
                |b| {
                    b.iter_custom(|iterations| {
                        let mut timed = Duration::ZERO;
                        for _ in 0..iterations {
                            let begin = Instant::now();
                            drawer.draw(&mut gpu, list, background);
                            timed += begin.elapsed();
                            gpu.wait();
                        }
                        timed
                    })
                },
            );
        }
        group.finish();
    }
}

criterion_group!(benches, bench_build, bench_sample, bench_frame);
criterion_main!(benches);
