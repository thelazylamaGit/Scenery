//! NVDA history with fixed-size text and animated scale domains.

use std::sync::Arc;

use motiongfx::prelude::{ease, ms};
use scenery::Window;
use scenery_chart::{NumberFormat, TimeFormat};
use scenery_motiongfx::canvas::{
    ChartAxis, LineChart, LineSeries, Side, Ticks, dates, prelude::*,
};
use scenery_motiongfx::{all, computed, marker, wait};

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

fn build_animation() -> CompiledScene {
    let mut scene = Scene::new();
    scene.set_background(BACKGROUND);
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
            LineSeries::new(nvda::prices())
                .name("NVDA")
                .stroke(GREEN, 1.0)
                .gradient(gradient)
                .baseline(0.0),
        )
        .size((WIDTH, HEIGHT))
        .position((-45.0, -81.0))
        .opacity(0.0)
        .grid(GRID)
        .labels(&labels)
        .x(ChartAxis::time()
            .ticks(Ticks::spacing(190.0))
            .label_gap(22.0))
        .y(ChartAxis::linear()
            .include(0.0)
            .padding(0.13)
            .side(Side::Right)
            .ticks(Ticks::spacing(110.0))
            .label_gap(22.0)
            .format(NumberFormat::fixed().currency("$").trim())),
    );
    let full = chart.full_range();
    let focus = dates("2007-01-01", "2007-12-30");
    let area =
        chart.series[0].area.expect("NVDA has a gradient area");

    let date_label = TimeFormat::new("%d %b %Y")
        .expect("authored format is valid");

    scene.add((
        Rectangle::new(8.0, 36.0)
            .fill(GREEN)
            .position((-824.0, 425.0)),
        Text::new("MARKET HISTORY / 01")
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
        Text::new("A quarter century of acceleration.")
            .font_size(25.0)
            .fill(SECONDARY)
            .align(TextAlign::Right)
            .position((826.0, 368.0)),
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
        .fill(SECONDARY)
        .position((-830.0, 241.0)),
        Text::new("PRICE HISTORY")
            .style(&labels)
            .font_size(17.0)
            .align(TextAlign::Right)
            .letter_spacing(2.0)
            .position((826.0, 238.0)),
        Text::new("SOURCE / Supplied NVDA historical CSV")
            .style(&footer)
            .position((-830.0, -478.0)),
        Text::new("1,441 observations / 1999—2026")
            .style(&footer)
            .align(TextAlign::Right)
            .position((830.0, -478.0)),
    ));

    scene.compile([
        chart.reveal().set(full.start),
        chart
            .root
            .opacity()
            .to(1.0)
            .over(ms(1100))
            .ease(ease::cubic::ease_out),
        marker("reveal"),
        all([
            chart
                .reveal()
                .to(full.end)
                .over(ms(2000))
                .ease(ease::cubic::ease_in_out),
            area.opacity()
                .from(0.0)
                .over(ms(2000))
                .ease(ease::linear),
        ]),
        marker("drawn"),
        wait(ms(700)),
        marker("zoom"),
        chart
            .zoom()
            .smooth()
            .fit_y()
            .to(focus)
            .over(ms(3750))
            .ease(ease::sine::ease_in_out),
        marker("focus"),
        wait(ms(2700)),
        marker("return"),
        chart
            .zoom()
            .smooth()
            .fit_y()
            .to(full)
            .over(ms(4500))
            .ease(ease::sine::ease_in_out),
        marker("returned"),
        wait(ms(1800)),
    ])
}

#[cfg(test)]
#[path = "support/headless.rs"]
mod headless;

#[test]
fn builds_and_samples_headlessly() {
    fonts::register(FIRA_SANS_BOLD);
    headless::check(build_animation());
}

fn main() -> Result<(), scenery::RunError> {
    fonts::register(FIRA_SANS_BOLD);
    Window::new("MotionGfx | NVIDIA stock history", (1920.0, 1080.0))
        .run(build_animation())
}
