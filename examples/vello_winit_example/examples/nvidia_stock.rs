//! NVDA history with fixed-size text and animated scale domains.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::jiff::Timestamp;
use scenery_chart::{
    Curve, Linear, NumberFormat, Series, Time, TimeFormat, ZoomPath,
    fit_price_ceiling,
};
use scenery_motiongfx::canvas::{
    Axis, Plot, Side, TickLook, prelude::*,
};
use scenery_motiongfx::{all, computed, marker, signal, wait};
use vello_winit_example::Window;

#[path = "data/nvda.rs"]
mod nvda;

const WIDTH: f64 = 1550.0;
const HEIGHT: f64 = 584.0;
const BACKGROUND: Color = Color::from_rgb8(11, 17, 16);
const GRID: Color = Color::from_rgb8(38, 52, 43);
const GREEN: Color = Color::from_rgb8(155, 229, 43);
const MUTED: Color = Color::from_rgb8(127, 145, 136);
const SECONDARY: Color = Color::from_rgb8(192, 204, 194);
const FOOTER: Color = Color::from_rgb8(99, 121, 107);

fn timestamp(date: &str) -> f64 {
    date.parse::<Timestamp>()
        .expect("authored timestamp is valid")
        .as_millisecond() as f64
}

fn build_animation() -> CompiledScene {
    let points = nvda::prices();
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
    let labels = TextStyle::new().font_size(21.0).fill(MUTED);
    let footer = TextStyle::new().font_size(17.0).fill(FOOTER);
    scene.add(
        Rectangle::new(8.0, 36.0)
            .fill(GREEN)
            .position((-824.0, 425.0)),
    );
    scene.add(
        Text::new("MARKET HISTORY / 01")
            .font_size(22.0)
            .fill(Color::from_rgb8(138, 154, 144))
            .letter_spacing(3.0)
            .position((-797.0, 440.0)),
    );
    scene.add(
        Text::new("NVIDIA")
            .font_size(82.0)
            .fill(Color::from_rgb8(238, 244, 235))
            .font_weight(FontWeight::BOLD)
            .letter_spacing(-3.0)
            .position((-830.0, 392.0)),
    );
    scene.add(
        Text::new("NVDA / NASDAQ")
            .font_size(23.0)
            .fill(GREEN)
            .position((-475.0, 335.0)),
    );
    scene.add(
        Text::new("A quarter century of acceleration.")
            .font_size(25.0)
            .fill(SECONDARY)
            .align(TextAlign::Right)
            .position((826.0, 368.0)),
    );
    scene.add(
        Text::new("Weekly price · USD")
            .style(&labels)
            .align(TextAlign::Right)
            .position((826.0, 324.0)),
    );
    for y in [266.0, -452.0] {
        scene.add(
            Path::new([(-830.0, y), (830.0, y)]).stroke(GRID, 1.0),
        );
    }
    let date_label = TimeFormat::new("%d %b %Y")
        .expect("authored format is valid");
    scene.add(
        Text::new(dates.map(move |(start, end)| {
            Arc::<str>::from(format!(
                "{} — {}",
                date_label.format(start),
                date_label.format(end)
            ))
        }))
        .style(&labels)
        .fill(SECONDARY)
        .position((-830.0, 241.0)),
    );
    scene.add(
        Text::new("PRICE HISTORY")
            .style(&labels)
            .font_size(17.0)
            .align(TextAlign::Right)
            .letter_spacing(2.0)
            .position((826.0, 238.0)),
    );
    scene.add(
        Text::new("SOURCE / Supplied NVDA historical CSV")
            .style(&footer)
            .position((-830.0, -478.0)),
    );
    scene.add(
        Text::new("1,441 observations / 1999—2026")
            .style(&footer)
            .align(TextAlign::Right)
            .position((830.0, -478.0)),
    );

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
            .ticks(WIDTH / 190.0)
            .across((-HEIGHT / 2.0, HEIGHT / 2.0))
            .tick_size(0.0)
            .padding(21.35)
            .label_size(21.0)
            .follow(&x)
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
        .ticks(HEIGHT / 110.0)
        .across((-WIDTH / 2.0, WIDTH / 2.0))
        .tick_size(0.0)
        .padding(22.0)
        .label_size(21.0)
        .format(NumberFormat::fixed().currency("$").trim())
        .follow(&y)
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
        Text::new("$0")
            .style(&labels)
            .position((WIDTH / 2.0 + 22.0, -HEIGHT / 2.0 + 14.0)),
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
