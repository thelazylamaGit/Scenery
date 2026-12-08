//! Follow NVDA through time, then combine an overview with contextual zooms.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery_chart::{NumberFormat, TimeFormat};
use scenery_motiongfx::canvas::{
    LineChart, LineSeries, Side, date, dates, prelude::*, scale,
};
use scenery_motiongfx::{all, computed, marker, wait};
use vello_winit_example::Window;

#[path = "data/nvda.rs"]
mod nvda;

const WIDTH: f64 = 1550.0;
const HEIGHT: f64 = 584.0;
const HEADROOM: f64 = 0.13;
const BACKGROUND: Color = Color::from_rgb8(11, 17, 16);
const GRID: Color = Color::from_rgb8(38, 52, 43);
const GREEN: Color = Color::from_rgb8(155, 229, 43);
const MUTED: Color = Color::from_rgb8(127, 145, 136);
const SECONDARY: Color = Color::from_rgb8(192, 204, 194);
const FOOTER: Color = Color::from_rgb8(99, 121, 107);

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
    let points = nvda::prices();
    let first = points[0];
    let head = signal(first);
    let window = date("2003-01-01") - date("1999-01-01");
    let labels = TextStyle::new().font_size(21.0).fill(MUTED);
    let footer = TextStyle::new().font_size(17.0).fill(FOOTER);
    let gradient = Gradient::new_linear(
        (0.0, HEIGHT / 2.0),
        (0.0, -HEIGHT / 2.0),
    )
    .with_stops([
        Color::from_rgba8(118, 185, 0, 56),
        Color::from_rgba8(118, 185, 0, 0),
    ]);
    let chart = scene.add(
        LineChart::new(
            LineSeries::new(points.clone())
                .name("NVDA")
                .stroke(GREEN, 1.0)
                .gradient(gradient)
                .baseline(0.0),
        )
        .size((WIDTH, HEIGHT))
        .position((-45.0, -81.0))
        .opacity(0.0)
        .x_scale(scale::time())
        .y_scale(scale::linear())
        .x_domain(first.x..(first.x + window))
        .reveal(head.map(|point| point.x))
        .fit_y_from(0.0, HEADROOM)
        .grid(GRID)
        .labels(&labels)
        .x_axis(|axis| axis.spacing(190.0).label_gap(22.0))
        .y_axis(|axis| {
            axis.side(Side::Right)
                .spacing(110.0)
                .label_gap(22.0)
                .format(NumberFormat::fixed().currency("$").trim())
        }),
    );
    let full = chart.full_range();
    let focus = dates("2007-01-01", "2007-12-30");
    let date_label = TimeFormat::new("%d %b %Y")
        .expect("authored format is valid");

    let tip = scene.add_to(
        chart.root,
        Circle::new(4.0)
            .fill(GREEN)
            .stroke(BACKGROUND, 2.0)
            .position(computed(
                (&head, chart.plot()),
                |(point, plot)| plot.point(point.x, point.y),
            )),
    );
    let quote_date = date_label.clone();
    let quote = scene.add(
        Text::new(head.map(move |point| {
            Arc::<str>::from(format!(
                "${:.2} / {}",
                point.y,
                quote_date.format(point.x),
            ))
        }))
        .font_size(25.0)
        .tabular_numbers(true)
        .fill(SECONDARY)
        .align(TextAlign::Right)
        .position((826.0, 368.0)),
    );
    let chapter = scene.add(
        Text::new("FOLLOWING THE PRICE")
            .style(&labels)
            .font_size(17.0)
            .align(TextAlign::Right)
            .letter_spacing(2.0)
            .position((826.0, 238.0)),
    );

    scene.add((
        Rectangle::new(8.0, 36.0)
            .fill(GREEN)
            .position((-824.0, 425.0)),
        Text::new("MARKET HISTORY / 02")
            .font_size(22.0)
            .fill(Color::from_rgb8(138, 154, 144))
            .letter_spacing(3.0)
            .position((-797.0, 440.0)),
        Text::new("NVIDIA")
            .font_size(82.0)
            .fill(Color::from_rgb8(238, 244, 235))
            .font_weight(FontWeight::BOLD)
            .letter_spacing(-3.0)
            .position((-830.0, 392.0)),
        Text::new("NVDA / NASDAQ")
            .font_size(23.0)
            .fill(GREEN)
            .position((-475.0, 335.0)),
        Text::new("Weekly price · USD")
            .style(&labels)
            .align(TextAlign::Right)
            .position((826.0, 324.0)),
        [266.0, -452.0].map(|y| {
            Path::new([(-830.0, y), (830.0, y)]).stroke(GRID, 1.0)
        }),
        Text::new(computed(chart.view().x_domain(), move |range| {
            Arc::<str>::from(format!(
                "{} — {}",
                date_label.format(range.start),
                date_label.format(range.end)
            ))
        }))
        .style(&labels)
        .tabular_numbers(true)
        .fill(SECONDARY)
        .position((-830.0, 241.0)),
        Text::new("SOURCE / Supplied NVDA historical CSV")
            .style(&footer)
            .position((-830.0, -478.0)),
        Text::new("1,441 observations / 1999—2026")
            .style(&footer)
            .align(TextAlign::Right)
            .position((830.0, -478.0)),
    ));

    // Keep the initial window still until the tip reaches its right edge.
    let mut peak = first.y;
    let follow = chain(points.windows(2).map(|pair| {
        let previous = pair[0];
        let current = pair[1];
        peak = peak.max(current.y);
        let start = (current.x - window).max(full.start);
        let duration = ms(32_000).mul_f64(
            (current.x - previous.x) / (full.end - full.start),
        );
        all([
            head.to(current),
            chart.view().x_domain().to(start..(start + window)),
            chart
                .view()
                .y_domain()
                .to(0.0..(peak * (1.0 + HEADROOM))),
        ])
        .over(duration)
        .ease(ease::linear)
    }));

    let ceiling = peak * (1.0 + HEADROOM);

    scene.compile([
        chart
            .view()
            .y_domain()
            .set(0.0..(first.y * (1.0 + HEADROOM))),
        chart.root.opacity().to(1.0).over(ms(900)),
        wait(ms(300)),
        marker("follow"),
        follow,
        marker("history-complete"),
        wait(ms(1200)),
        chapter.content().set("FULL HISTORY"),
        all([
            chart
                .view()
                .x_domain()
                .to(full.clone())
                .over(ms(3200))
                .ease(ease::sine::ease_in_out),
            tip.opacity().to(0.0).over(ms(300)),
            quote.opacity().to(0.0).over(ms(300)),
        ]),
        marker("overview"),
        wait(ms(1500)),
        chapter.content().set("CONTEXTUAL ZOOM / 2007"),
        chart
            .zoom_to(focus)
            .over(ms(3750))
            .ease(ease::sine::ease_in_out),
        marker("focus"),
        wait(ms(2700)),
        chapter.content().set("FULL HISTORY"),
        all([
            chart.view().x_domain().to(full),
            chart.view().y_domain().to(0.0..ceiling),
        ])
        .over(ms(4500))
        .ease(ease::sine::ease_in_out),
        marker("returned"),
        wait(ms(1800)),
    ])
}

fn main() -> Result<(), vello_winit_example::RunError> {
    Window::new("MotionGfx | Following NVIDIA", (1920.0, 1080.0))
        .run(build_animation())
}
