//! The supplied Canvas Commons NVDA scene, with fixed-size text and animated scale domains.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::jiff::{Timestamp, civil::Date, tz::Offset};
use scenery_chart::{
    Curve, Linear, NumberFormat, Series, Time, TimeFormat, ZoomPath,
    fit_price_ceiling,
};
use scenery_motiongfx::canvas::{
    Axis, Object, Plot, Side, TickLook, prelude::*,
};
use scenery_motiongfx::{all, computed, marker, signal, wait};
use vello_winit_example::Window;

const WIDTH: f64 = 1550.0;
const HEIGHT: f64 = 584.0;
const BACKGROUND: Color = Color::from_rgb8(11, 17, 16);
const GRID: Color = Color::from_rgb8(38, 52, 43);
const GREEN: Color = Color::from_rgb8(155, 229, 43);
const MUTED: Color = Color::from_rgb8(127, 145, 136);
const SECONDARY: Color = Color::from_rgb8(192, 204, 194);
const FOOTER: Color = Color::from_rgb8(99, 121, 107);

fn samples() -> Arc<[Point]> {
    let mut points: Vec<_> = include_str!("data/nvda.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let mut columns = line.trim_matches('"').split("\",\"");
            let date = Date::strptime(
                "%d/%m/%Y",
                columns.next().expect("bundled date column"),
            )
            .expect("bundled date is valid");
            let time = Offset::UTC
                .to_timestamp(date.at(0, 0, 0, 0))
                .expect("bundled date is in range");
            let price = columns
                .next()
                .expect("bundled price column")
                .replace(',', "")
                .parse()
                .expect("bundled price is numeric");
            Point::new(time.as_millisecond() as f64, price)
        })
        .collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    points.into()
}

fn timestamp(date: &str) -> f64 {
    date.parse::<Timestamp>()
        .expect("authored timestamp is valid")
        .as_millisecond() as f64
}

fn text(
    content: impl Into<Arc<str>>,
    x: f64,
    y: f64,
    size: f64,
    fill: Color,
    align: TextAlign,
) -> Object<Text> {
    // Canvas Commons centres text blocks vertically; Scenery positions their top.
    Text::new(content.into())
        .font_family("Arial")
        .font_size(size)
        .fill(fill)
        .align(align)
        .position((x, -y + 0.65 * size))
}

fn build_animation() -> CompiledScene {
    let points = samples();
    let data = Series::new(&points);
    let full = data.span().expect("the supplied series is not empty");
    let focus = (
        timestamp("2007-01-01T00:00:00Z"),
        timestamp("2007-12-30T00:00:00Z"),
    );
    let inward = ZoomPath::new(full, focus);
    let outward = ZoomPath::new(focus, full);
    let high_in = fit_price_ceiling(&data, &inward, 0.13)
        .expect("the path stays over positive data");
    let high_out = fit_price_ceiling(&data, &outward, 0.13)
        .expect("the path stays over positive data");
    let progress = signal(0.0_f64);
    let reveal = signal(0.0);
    let ink = signal(0.0);
    let appearance = signal(0.0);
    let dates = progress.map(move |progress| {
        if progress <= 1.0 {
            inward.at(progress.clamp(0.0, 1.0))
        } else {
            outward.at((progress - 1.0).clamp(0.0, 1.0))
        }
    });
    let ceiling = progress.map(move |progress| {
        if progress <= 1.0 {
            high_in.at(progress)
        } else {
            high_out.at(progress - 1.0)
        }
    });
    let x = dates
        .map(|domain| Time::new(domain, (-WIDTH / 2.0, WIDTH / 2.0)));
    let y = ceiling.map(|high| {
        Linear::new((0.0, high), (-HEIGHT / 2.0, HEIGHT / 2.0))
    });
    let plot = computed((&x, &y), |(x, y)| Plot::new(x, y));
    let plot = Plot::follow(&plot);
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    #[cfg(windows)]
    for name in ["arial.ttf", "arialbd.ttf"] {
        let directory = std::env::var_os("WINDIR")
            .unwrap_or_else(|| "C:/Windows".into());
        if let Ok(bytes) = std::fs::read(
            std::path::PathBuf::from(directory)
                .join("Fonts")
                .join(name),
        ) {
            scene.model_mut().fonts_mut().register_font(&bytes);
        }
    }
    scene.add(
        Rectangle::new(8.0, 36.0)
            .fill(GREEN)
            .position((-824.0, 425.0)),
    );
    scene.add(
        text(
            "MARKET HISTORY / 01",
            -797.0,
            -426.0,
            22.0,
            Color::from_rgb8(138, 154, 144),
            TextAlign::Left,
        )
        .letter_spacing(3.0),
    );
    scene.add(
        text(
            "NVIDIA",
            -830.0,
            -339.0,
            82.0,
            Color::from_rgb8(238, 244, 235),
            TextAlign::Left,
        )
        .font_weight(FontWeight::BOLD)
        .letter_spacing(-3.0),
    );
    scene.add(text(
        "NVDA / NASDAQ",
        -475.0,
        -320.0,
        23.0,
        GREEN,
        TextAlign::Left,
    ));
    scene.add(text(
        "A quarter century of acceleration.",
        826.0,
        -352.0,
        25.0,
        SECONDARY,
        TextAlign::Right,
    ));
    scene.add(text(
        "Weekly price · USD",
        826.0,
        -310.0,
        21.0,
        MUTED,
        TextAlign::Right,
    ));
    for y in [266.0, -452.0] {
        scene.add(
            Path::new([(-830.0, y), (830.0, y)]).stroke(GRID, 1.0),
        );
    }
    let date_label = TimeFormat::new("%d %b %Y")
        .expect("authored format is valid");
    scene.add(
        text("", -830.0, -227.0, 21.0, SECONDARY, TextAlign::Left)
            .content(dates.map(move |(start, end)| {
                Arc::<str>::from(format!(
                    "{} — {}",
                    date_label.format(start),
                    date_label.format(end)
                ))
            })),
    );
    scene.add(
        text(
            "PRICE HISTORY",
            826.0,
            -227.0,
            17.0,
            MUTED,
            TextAlign::Right,
        )
        .letter_spacing(2.0),
    );
    scene.add(text(
        "SOURCE / Supplied NVDA historical CSV",
        -830.0,
        489.0,
        17.0,
        FOOTER,
        TextAlign::Left,
    ));
    scene.add(text(
        "1,441 observations / 1999—2026",
        830.0,
        489.0,
        17.0,
        FOOTER,
        TextAlign::Right,
    ));

    let chart = scene.add(
        Group::new().position((-45.0, -81.0)).opacity(&appearance),
    );
    let bounds = Rect::new(
        -WIDTH / 2.0,
        -HEIGHT / 2.0,
        WIDTH / 2.0,
        HEIGHT / 2.0,
    );
    let initial_x = Time::new(full, (-WIDTH / 2.0, WIDTH / 2.0));
    let year = TimeFormat::new("%Y").expect("year format");
    let month = TimeFormat::new("%b %Y").expect("month format");
    let day = TimeFormat::new("%d %b").expect("day format");
    scene.add_to(
        chart,
        Axis::new(initial_x, Side::Bottom)
            .ticks((WIDTH / 190.0).max(2.0))
            .across((-HEIGHT / 2.0, HEIGHT / 2.0))
            .tick_size(0.0)
            .padding(21.35)
            .label_size(21.0)
            .follow(&x)
            .font_family("Arial")
            .margin(52.0)
            .grid_clip(bounds)
            .labels_clip(Rect::new(
                -WIDTH / 2.0,
                -353.0,
                WIDTH / 2.0,
                -301.0,
            ))
            .format_with(move |scale, ticks| {
                let interval = ticks.windows(2).next().map_or_else(
                    || {
                        let (a, b) = scale.domain();
                        b - a
                    },
                    |pair| pair[1] - pair[0],
                );
                if interval >= 300.0 * 86400000.0 {
                    year.clone()
                } else if interval >= 27.0 * 86400000.0 {
                    month.clone()
                } else {
                    day.clone()
                }
            })
            .look(|tick| {
                TickLook::new()
                    .grid(GRID)
                    .label(MUTED)
                    .opacity(tick.presence)
            }),
    );
    scene.add_to(
        chart,
        Axis::new(
            Linear::new(
                (0.0, high_in.at(0.0)),
                (-HEIGHT / 2.0, HEIGHT / 2.0),
            ),
            Side::Right,
        )
        .ticks((HEIGHT / 110.0).max(2.0))
        .across((-WIDTH / 2.0, WIDTH / 2.0))
        .tick_size(0.0)
        .padding(22.0)
        .label_size(21.0)
        .format(NumberFormat::fixed().currency("$").trim())
        .follow(&y)
        .font_family("Arial")
        .margin(18.0)
        .filter(|value| value > 0.0)
        .grid_clip(bounds)
        .labels_clip(Rect::new(
            WIDTH / 2.0,
            -316.0,
            WIDTH / 2.0 + 110.0,
            316.0,
        ))
        .look(|tick| {
            TickLook::new()
                .grid(GRID)
                .label(MUTED)
                .opacity(tick.presence)
        }),
    );
    let clip = scene.add_to(
        chart,
        Group::new().clip(reveal.map(|reveal| {
            Rect::new(
                -WIDTH / 2.0,
                -HEIGHT / 2.0,
                -WIDTH / 2.0 + WIDTH * reveal,
                HEIGHT / 2.0,
            )
        })),
    );
    let gradient = Gradient::new_linear(
        (0.0, HEIGHT / 2.0),
        (0.0, -HEIGHT / 2.0),
    )
    .with_stops([
        Color::from_rgba8(118, 185, 0, 56),
        Color::from_rgba8(118, 185, 0, 0),
    ]);
    scene.add_to(
        clip,
        plot.area(points.clone(), 0.0, Curve::Linear)
            .stroke(Color::TRANSPARENT, 0.0)
            .gradient(gradient)
            .opacity(&ink),
    );
    scene.add_to(
        clip,
        plot.line(points, Curve::Linear).stroke(GREEN, 3.0),
    );
    scene.add_to(
        chart,
        Path::new([
            (-WIDTH / 2.0, -HEIGHT / 2.0),
            (WIDTH / 2.0, -HEIGHT / 2.0),
        ])
        .stroke(GRID, 1.0),
    );
    scene.add_to(
        chart,
        text(
            "$0",
            WIDTH / 2.0 + 22.0,
            HEIGHT / 2.0,
            21.0,
            MUTED,
            TextAlign::Left,
        ),
    );
    scene.compile([
        appearance
            .to(1.0)
            .over(ms(1100))
            .ease(ease::cubic::ease_out),
        marker("reveal"),
        all([
            reveal
                .to(1.0)
                .over(ms(2000))
                .ease(ease::cubic::ease_in_out),
            ink.to(1.0).over(ms(2000)).ease(ease::linear),
        ]),
        marker("drawn"),
        wait(ms(700)),
        marker("zoom"),
        progress
            .to(1.0)
            .over(ms(3750))
            .ease(ease::sine::ease_in_out),
        marker("focus"),
        wait(ms(2700)),
        marker("return"),
        progress
            .to(2.0)
            .over(ms(4500))
            .ease(ease::sine::ease_in_out),
        marker("returned"),
        wait(ms(1800)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("MotionGfx | NVIDIA stock history", (1920.0, 1080.0))
        .run(build_animation())
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    headless::check(build_animation());
}

#[test]
fn fitted_prices_match_the_source_and_contain_visible_samples() {
    let points = samples();
    assert_eq!(points.len(), 1441);
    let series = Series::new(&points);
    let full = series.span().expect("supplied history");
    let focus = (
        timestamp("2007-01-01T00:00:00Z"),
        timestamp("2007-12-30T00:00:00Z"),
    );
    // nvidia-stock/src/charts/motion.ts: zoomPath(data, full, focus, 260.3068).
    let expected = [
        260.3068,
        42.01881905515363,
        10.35365883193056,
        3.329876472591144,
        1.6980322512077024,
        1.252964946932915,
        1.0509,
    ];
    for (from, to, reverse) in
        [(full, focus, false), (focus, full, true)]
    {
        let path = ZoomPath::new(from, to);
        let ceiling = fit_price_ceiling(&series, &path, 0.13)
            .expect("positive prices");
        for (progress, high) in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0]
            .into_iter()
            .zip(expected)
        {
            let progress =
                if reverse { 1.0 - progress } else { progress };
            assert!(
                (ceiling.at(progress) - high).abs() < 1e-7,
                "at {progress}: {} vs {high}",
                ceiling.at(progress)
            );
        }
        for index in 0..=1000 {
            let progress = f64::from(index) / 1000.0;
            assert!(
                series
                    .window(path.at(progress))
                    .all(|point| point.y <= ceiling.at(progress)),
                "price escaped at {progress}"
            );
        }
    }
}

#[test]
fn reference_frames_are_independent_of_seek_order() {
    use scenery_motiongfx::canvas::PaintedScene;
    use scenery_render::{Movie, View};
    use scenery_render_vello_cpu::Renderer;
    use std::time::Duration;
    let mut movie = PaintedScene::new(build_animation());
    let canvas = Size::new(1920.0, 1080.0);
    let view = View {
        canvas,
        viewport: canvas,
        scale_factor: 1.0,
    };
    let mut renderer = Renderer::new(1920, 1080);
    let mut pixels = vec![0; 1920 * 1080 * 4];
    let mut before = None;
    let output = std::env::var_os("NVDA_CAPTURE")
        .map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        std::fs::create_dir_all(dir).expect("capture directory");
    }
    // Same five checkpoints as the supplied preview.html, rounded to 30 fps.
    for (name, frame) in [
        ("reveal", 63),
        ("all-time", 104),
        ("zoom-mid", 170),
        ("focus", 267),
        ("return", 470),
        ("focus-again", 267),
    ] {
        renderer.reset();
        movie.paint(
            Duration::from_secs_f64(f64::from(frame) / 30.0),
            view,
            &mut renderer,
        );
        renderer.render(BACKGROUND, &mut pixels);
        if name == "focus" {
            before = Some(pixels.clone());
        }
        if name == "focus-again" {
            assert_eq!(
                before.as_deref(),
                Some(pixels.as_slice()),
                "backwards seeking must reproduce the same rendered frame"
            );
        }
        if let Some(dir) = &output {
            let file = std::fs::File::create(
                dir.join(format!("{name}.png")),
            )
            .expect("capture file");
            let mut encoder = png::Encoder::new(
                std::io::BufWriter::new(file),
                1920,
                1080,
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .expect("PNG header")
                .write_image_data(&pixels)
                .expect("PNG pixels");
        }
    }
}
